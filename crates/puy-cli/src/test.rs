//! `puy test` (`docs/spec/test.md`): finds the test units, compiles them into one module, runs
//! each test in an isolate of its own and reports the results.

#[cfg(not(target_os = "wasi"))]
mod parallel;
mod report;
mod snapshot;

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use puy_core::bytecode::{FIRST_TYPE_INDEX, Module, TYPE_CLASS, exc};
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::driver::{PackageRoot, TestSource, compile_tests, root_prefix, test_unit_name_of};
use puy_core::source::SourceProvider;
use puy_core::vm::{
    ExceptionReport, ExitKind, ExitStatus, HashSeed, Isolate, IsolateConfig, IsolateError,
    RunOutcome, VerifiedModule, VmError, hash, render_leaks,
};
use puy_host::{HostError, HostFuture, HostSet, LogSink, OutStream, Random};

use crate::args::{Format, Options, TestArgs};
use crate::{metadata, output, runtime};
use snapshot::{SharedSnapshots, SnapshotCounts, Snapshots, TestSnapshots};

/// The result of a test (`docs/spec/test.md` 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Ok,
    Fail,
    Error,
    Skip,
}

impl Outcome {
    fn failed(self) -> bool {
        matches!(self, Self::Fail | Self::Error)
    }

    /// The word of the test's line, padded to one width.
    fn word(self) -> &'static str {
        match self {
            Outcome::Ok => "ok   ",
            Outcome::Fail => "FAIL ",
            Outcome::Error => "ERROR",
            Outcome::Skip => "skip ",
        }
    }
}

/// What a run test left to report.
struct TestReport {
    name: String,
    outcome: Outcome,
    elapsed: Duration,
    /// The lines that explain the result: the uncaught exceptions, `Halt`, the time limit and
    /// the leaks (`docs/spec/test.md` 5).
    details: String,
    stdout: Vec<u8>,
    stderr: CapturedStderr,
    location: TestLocation,
    program: Option<ExitStatus>,
    last: Option<ExitStatus>,
}

impl TestReport {
    fn new(module: &Module, index: usize, outcome: Outcome, details: String) -> Self {
        let entry = &module.tests[index];
        Self {
            name: entry.name.clone(),
            outcome,
            elapsed: Duration::ZERO,
            details,
            stdout: Vec::new(),
            stderr: CapturedStderr::default(),
            location: TestLocation::new(module, entry),
            program: None,
            last: None,
        }
    }
}

struct TestLocation {
    unit: String,
    file: String,
    line: u32,
}

impl TestLocation {
    fn new(module: &Module, entry: &puy_core::bytecode::TestEntry) -> Self {
        // The thunk is named `<unit>.<test:...>`, even when the declaration is in an include.
        let (unit, _) = module.funcs[entry.func as usize]
            .name
            .split_once(".<test:")
            .expect("the compiler names the test thunk after its unit");
        Self {
            unit: unit.to_owned(),
            file: module
                .file_path(entry.file)
                .expect("the verifier checks the test's source file")
                .to_owned(),
            line: entry.line,
        }
    }
}

#[derive(Default)]
struct CapturedStderr {
    /// Includes warnings in the selected log format, in the order they were written.
    full: Vec<u8>,
    json: Option<CapturedJson>,
}

#[derive(Default)]
struct CapturedJson {
    stderr: Vec<u8>,
    warnings: Vec<String>,
}

/// A console that keeps what the test writes and gives it an empty standard input
/// (`docs/spec/test.md` 3). The test and the isolates it starts share the capture.
#[derive(Clone, Default)]
struct CaptureConsole {
    stdout: Arc<Mutex<Vec<u8>>>,
    stderr: Arc<Mutex<CapturedStderr>>,
}

impl CaptureConsole {
    fn new(format: Format) -> Self {
        Self {
            stdout: Arc::default(),
            stderr: Arc::new(Mutex::new(CapturedStderr {
                full: Vec::new(),
                json: (format == Format::Json).then(CapturedJson::default),
            })),
        }
    }

    fn install(&self, host: &mut HostSet) {
        host.console = Some(Box::new(self.clone()));
        host.log = Some(Box::new(self.clone()));
    }

    fn record(&self, report: &mut TestReport) {
        report.stdout = std::mem::take(&mut *self.stdout.lock().unwrap_or_else(|e| e.into_inner()));
        report.stderr = std::mem::take(&mut *self.stderr.lock().unwrap_or_else(|e| e.into_inner()));
    }

    fn write_stderr(&self, bytes: &[u8]) {
        let mut capture = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        capture.full.extend_from_slice(bytes);
        if let Some(json) = &mut capture.json {
            json.stderr.extend_from_slice(bytes);
        }
    }
}

impl LogSink for CaptureConsole {
    fn write_record(&mut self, bytes: &[u8]) -> Result<(), HostError> {
        self.write_stderr(bytes);
        Ok(())
    }

    fn write_runtime_warning(
        &mut self,
        bytes: &[u8],
        render_json: &dyn Fn() -> String,
    ) -> Result<(), HostError> {
        let mut capture = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        capture.full.extend_from_slice(bytes);
        if let Some(json) = &mut capture.json {
            json.warnings.push(render_json());
        }
        Ok(())
    }
}

impl puy_host::Console for CaptureConsole {
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        match stream {
            OutStream::Stdout => self
                .stdout
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend_from_slice(bytes),
            OutStream::Stderr => self.write_stderr(bytes),
        }
        puy_host::ready(Ok(()))
    }

    fn read(&mut self, _max: usize) -> HostFuture<Vec<u8>> {
        puy_host::ready(Ok(Vec::new()))
    }
}

/// `puy test` with the runtime settings read at the start (the run's seed among them).
pub fn test(args: &TestArgs, opts: &Options, settings: runtime::StartupSettings) -> u8 {
    let shutdown_grace = settings.shutdown_grace;
    let root = metadata::find_package_root("<eval>");
    let prefix = root.as_ref().map(|r| root_prefix("", r.levels));
    let files = match collect(args, root.as_ref(), prefix.as_deref(), opts) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let mut provider = runtime::FileSourceProvider;
    let snapshots = Arc::new(Mutex::new(Snapshots::new(args.update, &files)));
    let mut sources = Vec::new();
    for (path, rel) in files {
        match provider.read(&path) {
            Ok(bytes) => sources.push(TestSource { path, rel, bytes }),
            Err(e) => return cannot_read(&path, &e, opts),
        }
    }
    let co = crate::compile_options_for_package(root.clone(), opts);
    let seed = settings
        .random_seed
        .expect("the settings of the tests have the run's seed") as i64;
    let mut summary = RunSummary {
        seed,
        jobs: 1,
        shuffle: args.shuffle,
        duration: Duration::ZERO,
        interrupted: None,
    };
    let Some(out) = compile_tests(sources, prefix, &mut provider, &co) else {
        // No test unit: the same report as when no test is chosen (`docs/spec/test.md` 1, 5)
        if opts.format == Format::Text {
            print_running(0, seed);
        }
        return emit_results(&[], 0, &summary, None, None, args, opts);
    };
    let has_errors = out.diagnostics.iter().any(|d| d.is_error());
    let diagnostics = (opts.format == Format::Json && !out.diagnostics.is_empty())
        .then(|| puy_core::diagnostics::json::diagnostics_json(&out.diagnostics, &out.sources));
    if opts.format == Format::Text && !out.diagnostics.is_empty() {
        output::emit_diagnostics(
            &out.diagnostics,
            &out.sources,
            opts,
            false,
            Some(out.files.as_slice()),
        );
    }
    let Some(bytes) = out.module.filter(|_| !has_errors) else {
        if opts.format == Format::Json {
            report::print_json(&[], 0, &summary, diagnostics.as_deref(), None);
        }
        if let Some(path) = &args.junit {
            let text = puy_core::diagnostics::render::render_all(&out.diagnostics, &out.sources);
            if !report::write_junit(path, &report::junit_compile_error(&text), opts) {
                return 2;
            }
        }
        return 1;
    };
    let module = match Module::decode(&bytes, puy_core::VERSION)
        .map_err(|e| e.to_string())
        .and_then(|m| VerifiedModule::new(Arc::new(m)).map_err(|e| e.to_string()))
    {
        Ok(m) => m,
        Err(e) => {
            output::emit_fatal("F0004", &e, opts);
            return 101;
        }
    };
    runtime::set_running();
    let tests = &module.module().tests;
    let chosen: Vec<usize> = (0..tests.len())
        .filter(|&i| selected(&tests[i].name, args))
        .collect();
    let filtered_out = tests.len() - chosen.len();
    if opts.format == Format::Text {
        print_running(chosen.len(), seed);
    }
    let mut reports = OrderedReports::new(chosen.len(), opts.format == Format::Text);
    let mut queue = Vec::new();
    for (position, index) in chosen.into_iter().enumerate() {
        if let Some(reason) = &tests[index].skip {
            reports.record(
                position,
                TestReport::new(module.module(), index, Outcome::Skip, reason.clone()),
            );
        } else {
            queue.push(TestWork {
                position,
                index,
                console: CaptureConsole::new(opts.format),
            });
        }
    }
    if args.shuffle {
        shuffle(&mut queue, seed);
    }
    summary.jobs = job_count(args, queue.len());
    let run = TestRun {
        skip_class: skip_test_class(module.module()),
        module,
        seed,
        timeout: args.timeout,
        snapshots: Arc::clone(&snapshots),
        config: IsolateConfig {
            shutdown_grace,
            parallel_tests: summary.jobs > 1,
            stdout_buffering: settings.stdout_buffering,
            leak_check: true,
            settings: Arc::clone(&settings.table),
            log: settings.log.clone(),
            extensions: runtime::extensions(),
            ..Default::default()
        },
        make_host: Arc::new(test_host),
    };
    let port = Arc::new(InterruptPort::default());
    // SIGINT / SIGTERM nobody watches interrupt the run (`docs/design/process.md` 7.4)
    #[cfg(not(target_os = "wasi"))]
    {
        let port = Arc::clone(&port);
        let _ = runtime::install_process_shutdown(move |signal| {
            port.interrupt(signal);
            shutdown_grace
        });
    }
    let end = match run_tests(run, queue, summary.jobs, &mut reports, &port) {
        Ok(result) => result,
        Err(fatal) => fatal.exit(opts),
    };
    summary.duration = end.duration;
    summary.interrupted = end.interrupted;
    let counts = snapshots.lock().unwrap_or_else(|e| e.into_inner()).counts();
    let code = emit_results(
        &reports.finished,
        filtered_out,
        &summary,
        diagnostics.as_deref(),
        counts.as_ref(),
        args,
        opts,
    );
    // Interrupted by a signal: the process ends by it (`docs/design/process.md` 7.4)
    #[cfg(not(target_os = "wasi"))]
    if let Some(info) = &summary.interrupted {
        runtime::exit_by_signal(info.signal);
    }
    if end.abandoned {
        std::process::exit(i32::from(code));
    }
    code
}

/// How the tests ran.
struct RunEnd {
    duration: Duration,
    /// A worker was given up (past the time limit of a test): the process exits without
    /// waiting for it.
    abandoned: bool,
    interrupted: Option<Interrupted>,
}

/// Where the default end of the program passes a signal to the run of the tests
/// (`docs/design/process.md` 7.4): [`test`] installs the handler, the runner connects to it.
#[derive(Default)]
struct InterruptPort(Mutex<Option<Box<InterruptSink>>>);

type InterruptSink = dyn Fn(puy_host::Signal) + Send + Sync;

impl InterruptPort {
    #[cfg_attr(target_os = "wasi", allow(dead_code))]
    fn connect(&self, sink: Box<InterruptSink>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink);
    }

    #[cfg_attr(target_os = "wasi", allow(dead_code))]
    fn interrupt(&self, signal: puy_host::Signal) {
        if let Some(sink) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            sink(signal);
        }
    }
}

/// A signal interrupted the run (`docs/design/process.md` 7.4).
struct Interrupted {
    signal: puy_host::Signal,
    /// The tests that were running then, by their position in the test table and their names:
    /// not results.
    running: Vec<(usize, String)>,
}

struct RunSummary {
    seed: i64,
    jobs: usize,
    shuffle: bool,
    duration: Duration,
    interrupted: Option<Interrupted>,
}

/// Buffers out-of-order results and prints each newly completed prefix of the test table.
struct OrderedReports {
    waiting: Vec<Option<TestReport>>,
    finished: Vec<TestReport>,
    text: bool,
}

impl OrderedReports {
    fn new(count: usize, text: bool) -> Self {
        Self {
            waiting: (0..count).map(|_| None).collect(),
            finished: Vec::with_capacity(count),
            text,
        }
    }

    fn record(&mut self, position: usize, report: TestReport) {
        self.waiting[position] = Some(report);
        while let Some(Some(report)) = self.waiting.get_mut(self.finished.len()).map(Option::take) {
            if self.text {
                print_line(&report);
            }
            self.finished.push(report);
        }
    }
}

#[cfg(not(target_os = "wasi"))]
fn job_count(args: &TestArgs, runnable: usize) -> usize {
    args.jobs
        .unwrap_or_else(runtime::parallel_threads)
        .min(runnable)
        .max(1)
}

#[cfg(target_os = "wasi")]
fn job_count(_args: &TestArgs, _runnable: usize) -> usize {
    1
}

fn shuffle(queue: &mut [TestWork], seed: i64) {
    let mut state = hash::mix64(seed as u64 ^ 0xD6E8_FEB8_6659_FD93);
    for i in (1..queue.len()).rev() {
        let j = hash::splitmix64_below(&mut state, (i + 1) as u64) as usize;
        queue.swap(i, j);
    }
}

#[cfg(not(target_os = "wasi"))]
use parallel::run_tests;

#[cfg(target_os = "wasi")]
fn run_tests(
    run: TestRun,
    queue: Vec<TestWork>,
    _jobs: usize,
    reports: &mut OrderedReports,
    _port: &InterruptPort,
) -> Result<RunEnd, Fatal> {
    let start = Instant::now();
    let mut duration = Duration::ZERO;
    for test in queue {
        let mut result = run
            .run_one(&test, Instant::now(), |_| true)?
            .expect("WASI does not abandon workers");
        test.console.record(&mut result);
        duration = start.elapsed();
        reports.record(test.position, result);
    }
    Ok(RunEnd {
        duration,
        abandoned: false,
        interrupted: None,
    })
}

fn emit_results(
    reports: &[TestReport],
    filtered_out: usize,
    summary: &RunSummary,
    diagnostics: Option<&str>,
    snapshots: Option<&SnapshotCounts>,
    args: &TestArgs,
    opts: &Options,
) -> u8 {
    match opts.format {
        Format::Text => {
            print_details(reports, args.show_output);
            print_summary(reports, filtered_out, summary, snapshots);
        }
        Format::Json => report::print_json(reports, filtered_out, summary, diagnostics, snapshots),
    }
    if let Some(path) = &args.junit
        && !report::write_junit(path, &report::junit_xml(reports), opts)
    {
        return 2;
    }
    u8::from(reports.iter().any(|r| r.outcome.failed()))
}

/// The test files to compile, as (path from the working directory, path from the package root)
/// (`docs/spec/test.md` 1). A usage error or a path that cannot be read ends the command.
fn collect(
    args: &TestArgs,
    root: Option<&PackageRoot>,
    prefix: Option<&str>,
    opts: &Options,
) -> Result<Vec<(String, Option<String>)>, u8> {
    let mut provider = runtime::FileSourceProvider;
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    if args.paths.is_empty() {
        let (Some(_), Some(prefix)) = (root, prefix) else {
            eprintln!(
                "error: no package (`puy.toml`) was found; pass the test files to run\n\n{}",
                crate::args::USAGE
            );
            return Err(2);
        };
        for base in ["src", "tests"] {
            let dir = format!("{prefix}{base}");
            let mut listed = provider.list(&dir).unwrap_or_default();
            listed.sort();
            for f in listed {
                let f = f.replace('\\', "/");
                if test_unit_name_of(&f).is_some() {
                    out.push((format!("{dir}/{f}"), Some(format!("{base}/{f}"))));
                }
            }
        }
        return Ok(out);
    }
    for p in &args.paths {
        if std::path::Path::new(p).is_dir() {
            let mut listed = match provider.list(p) {
                Ok(l) => l,
                Err(e) => return Err(cannot_read(p, &e, opts)),
            };
            listed.sort();
            let dir = p.trim_end_matches(['/', '\\']);
            for f in listed {
                let f = f.replace('\\', "/");
                // Every part of the path under the directory is an identifier, as for the files
                // found without paths
                if test_unit_name_of(&f).is_some() {
                    let path = format!("{dir}/{f}");
                    let rel = root.and_then(|r| rel_from_root(&path, r.levels));
                    out.push((path, rel));
                }
            }
            continue;
        }
        let file = p.rsplit(['/', '\\']).next().unwrap_or(p);
        if test_unit_name_of(file).is_none() {
            if let Err(e) = provider.read(p) {
                return Err(cannot_read(p, &e, opts));
            }
            eprintln!(
                "error: `{p}` is not a test file (`*_test.pas`)\n\n{}",
                crate::args::USAGE
            );
            return Err(2);
        }
        let rel = root.and_then(|r| rel_from_root(p, r.levels));
        out.push((p.clone(), rel));
    }
    // A file named twice (directly and through its directory) is compiled once
    let mut seen = std::collections::HashSet::new();
    out.retain(|(path, rel)| {
        let key = rel
            .clone()
            .unwrap_or_else(|| puy_core::driver::normalize_path(path));
        seen.insert(key)
    });
    Ok(out)
}

/// The path of `path` (from the working directory) from the package root found from the working
/// directory, `levels` up from it; `None` for a file outside that root, which is compiled as a
/// test unit without a package (`docs/spec/test.md` 1). Paths are folded as text, without
/// resolving links (`docs/spec/units.md` 2.1).
fn rel_from_root(path: &str, levels: u32) -> Option<String> {
    fn fold(p: &std::path::Path) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in p.components() {
            match c {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    out.pop();
                }
                c => out.push(c.as_os_str().to_string_lossy().into_owned()),
            }
        }
        out
    }
    let cwd = std::env::current_dir().ok()?;
    let mut root = fold(&cwd);
    for _ in 0..levels {
        root.pop()?;
    }
    let file = fold(&cwd.join(path));
    let rel = file.strip_prefix(root.as_slice())?;
    (!rel.is_empty()).then(|| rel.join("/"))
}

/// F0002 for a path that cannot be read (`docs/spec/diagnostics.md` 10.5).
fn cannot_read(path: &str, e: &puy_host::HostError, opts: &Options) -> u8 {
    let d = Diagnostic::new(
        Code::F(2),
        Severity::Error,
        format!("cannot read `{path}`: {}", e.fixed_text()),
        Stage::Driver,
    );
    output::emit_standalone(&d, opts, false);
    2
}

/// The seed of the run when `--seed` is not given: from the random source (§8.9).
pub(crate) fn run_seed() -> Result<i64, String> {
    runtime::OsRandom
        .hash_seed()
        .map(|s| s as i64)
        .map_err(|e| e.message.clone())
}

/// Whether `--filter` / `--exact` choose the test (`docs/spec/test.md` 6): a name containing one
/// of the texts, or equal to one with `--exact`, ignoring ASCII case.
fn selected(name: &str, args: &TestArgs) -> bool {
    if args.filters.is_empty() {
        return true;
    }
    let name = name.to_ascii_lowercase();
    args.filters.iter().any(|f| {
        let f = f.to_ascii_lowercase();
        if args.exact {
            name == f
        } else {
            name.contains(&f)
        }
    })
}

/// The seed of a test: `mix64(r xor fnv1a64(name))` (`docs/spec/test.md` 7), so that it does not
/// depend on which other tests run.
fn test_seed(run: i64, name: &str) -> u64 {
    // The 64-bit FNV-1a of the name, as the fingerprint of an extension's source is made
    hash::mix64(run as u64 ^ puy_core::ext::fingerprint(name))
}

#[derive(Debug)]
enum Fatal {
    Vm(VmError),
    Isolate(IsolateError),
}

impl Fatal {
    fn exit(self, opts: &Options) -> ! {
        match self {
            Self::Vm(error) => {
                output::emit_fatal("F0001", &error.text(), opts);
            }
            Self::Isolate(error) => {
                let code = match error {
                    IsolateError::HostFunction(_) => "F0005",
                    IsolateError::InvalidModule(_) => "F0004",
                    IsolateError::Extension(_) => "F0007",
                    _ => "F0001",
                };
                output::emit_fatal(code, &error.to_string(), opts);
            }
        }
        std::process::exit(101);
    }
}

#[derive(Clone)]
struct TestWork {
    position: usize,
    index: usize,
    console: CaptureConsole,
}

type MakeTestHost = dyn Fn(&Rc<runtime::Reactor>, CaptureConsole) -> HostSet + Send + Sync;

struct TestRun {
    module: VerifiedModule,
    seed: i64,
    timeout: u64,
    snapshots: SharedSnapshots,
    skip_class: Option<u32>,
    config: IsolateConfig,
    make_host: Arc<MakeTestHost>,
}

impl TestRun {
    fn limit(&self) -> Option<Duration> {
        (self.timeout != 0).then(|| Duration::from_secs(self.timeout))
    }

    /// Runs a test on the current thread. The watcher can refuse to start a VM that took
    /// too long to create.
    fn run_one(
        &self,
        test: &TestWork,
        start: Instant,
        begin: impl FnOnce(&Isolate) -> bool,
    ) -> Result<Option<TestReport>, Fatal> {
        let module = self.module.module();
        let entry = &module.tests[test.index];
        let location = TestLocation::new(module, entry);
        let reactor = runtime::Reactor::new()
            .map_err(|e| Fatal::Vm(VmError::internal(format!("cannot create I/O reactor: {e}"))))?;
        let mut host = (self.make_host)(&reactor, test.console.clone());
        let unit_path = module
            .units
            .iter()
            .find(|u| u.name == location.unit)
            .map_or(location.file.as_str(), |u| u.path.as_str());
        host.test = Some(Box::new(TestSnapshots::new(
            &self.snapshots,
            &location.unit,
            unit_path,
            &entry.name,
            entry.case,
        )));
        // The test's seed is its random seed too (docs/spec/isolates.md 15.3).
        let seed = test_seed(self.seed, &entry.name);
        let config = IsolateConfig {
            hash_seed: HashSeed::Fixed(hash::seed_from_fixed_random_seed(seed)),
            random_seed: Some(seed),
            ..self.config.clone()
        };
        let budget = config.budget_default;
        let deadline = self.limit().and_then(|limit| start.checked_add(limit));
        let mut iso = Isolate::from_verified(&self.module, host, config).map_err(Fatal::Isolate)?;
        if !begin(&iso) {
            return Ok(None);
        }
        iso.start_test(test.index, vec![String::new()])
            .map_err(Fatal::Isolate)?;
        // The time limit cuts a wait on the real clock short too (docs/spec/test.md 8).
        let waiter = runtime::Waiter::new(&iso, reactor);
        let timed_out = || deadline.is_some_and(|deadline| Instant::now() >= deadline);
        let mut program: Option<ExitStatus> = None;
        let last = loop {
            if timed_out() {
                break None;
            }
            match iso.run(budget) {
                RunOutcome::Finished(st) if program.is_none() => {
                    program = Some(st);
                    iso.finish();
                }
                RunOutcome::Finished(st) => break (!timed_out()).then_some(st),
                RunOutcome::BudgetExhausted => {}
                RunOutcome::Waiting => waiter.wait(&mut iso, deadline).map_err(Fatal::Vm)?,
                RunOutcome::Fatal(e) => return Err(Fatal::Vm(e)),
            }
        };
        let elapsed = start.elapsed();
        if last.is_none() {
            iso.handle().abort();
        }
        drop(iso);
        let (outcome, details) = judge(
            program.as_ref(),
            last.as_ref(),
            self.timeout,
            self.skip_class,
        );
        Ok(Some(TestReport {
            name: entry.name.clone(),
            outcome,
            elapsed,
            details,
            stdout: Vec::new(),
            stderr: CapturedStderr::default(),
            location,
            program,
            last,
        }))
    }
}

fn test_host(reactor: &Rc<runtime::Reactor>, console: CaptureConsole) -> HostSet {
    let mut host = runtime::host_set(Some(reactor));
    console.install(&mut host);
    // The isolates the test starts write where it does (docs/spec/isolates.md 12.8).
    if host.isolates.is_some() {
        host.isolates = Some(runtime::isolate_host(Box::new(move |reactor| {
            // The VM sets the child's `isolates`.
            let mut child = runtime::host_set(reactor);
            console.install(&mut child);
            child
        })));
    }
    host
}

/// The type index of `Puy.Testing.ESkipTest` in the module, if a test can raise it (the class
/// is in the type section only when it is used).
fn skip_test_class(module: &Module) -> Option<u32> {
    module
        .types
        .iter()
        .position(|t| t.kind == TYPE_CLASS && t.name == "Puy.Testing.ESkipTest")
        .map(|i| FIRST_TYPE_INDEX + i as u32)
}

/// The result of a test from how its routine ended (`program`) and how its finishing stage did
/// (`last`; `None` past the time limit), with the lines that explain it, or the reason of a SKIP
/// (`docs/spec/test.md` 4).
fn judge(
    program: Option<&ExitStatus>,
    last: Option<&ExitStatus>,
    timeout: u64,
    skip_class: Option<u32>,
) -> (Outcome, String) {
    let mut details = String::new();
    // The uncaught `ESkipTest` of a test skipped while it ran: its reason, and its report in case
    // the test ends as ERROR all the same
    let skipped = program.and_then(|p| match &p.kind {
        ExitKind::UncaughtException(r)
            if skip_class.is_some_and(|c| r.class_types.contains(&c)) =>
        {
            Some((r.message.clone(), r.render()))
        }
        _ => None,
    });
    let mut outcome = if skipped.is_some() {
        Outcome::Skip
    } else {
        Outcome::Ok
    };
    let mut worse = |o: Outcome| {
        if outcome == Outcome::Ok || o == Outcome::Error {
            outcome = o;
        }
    };
    if let Some(p) = program {
        match &p.kind {
            ExitKind::UncaughtException(report) if skipped.is_none() => {
                details.push_str(&report.render());
                worse(if is_assertion(report) {
                    Outcome::Fail
                } else {
                    Outcome::Error
                });
            }
            _ => {}
        }
        for r in &p.halt_exceptions {
            details.push_str(&r.render_halt());
        }
        if let Some(r) = &p.unfinished {
            details.push_str(&r.render());
            worse(Outcome::Error);
        }
        if p.halted {
            details.push_str(&format!(
                "error: the test called `Halt` (exit code {})\n",
                p.code
            ));
            worse(Outcome::Error);
        }
    }
    let Some(last) = last else {
        details.push_str(&format!(
            "error: the test did not finish within {timeout} second{}\n",
            if timeout == 1 { "" } else { "s" }
        ));
        worse(Outcome::Error);
        return skip_result(outcome, details, skipped);
    };
    for r in &last.fini_exceptions {
        details.push_str(&r.render());
        worse(Outcome::Error);
    }
    for r in &last.halt_exceptions {
        details.push_str(&r.render_halt());
    }
    let leaks = render_leaks(&last.leaks);
    if !leaks.is_empty() {
        details.push_str(&leaks);
        // A test that failed otherwise keeps its result; the leaks are reported all the same
        if outcome == Outcome::Ok {
            outcome = Outcome::Fail;
        }
    }
    skip_result(outcome, details, skipped)
}

/// The result of `judge` for a test skipped while it ran (`skipped`): SKIP with its reason in
/// place of the details (the leaks of a test that stopped there are not judged), or, when the
/// test ends as ERROR all the same, the details after the report of the `ESkipTest`.
fn skip_result(
    outcome: Outcome,
    details: String,
    skipped: Option<(String, String)>,
) -> (Outcome, String) {
    match skipped {
        Some((reason, _)) if outcome == Outcome::Skip => (outcome, reason),
        Some((_, report)) => (outcome, report + &details),
        None => (outcome, details),
    }
}

/// Whether an uncaught exception is an `EAssertionFailed` or a descendant: a failed assertion
/// rather than an error (`docs/spec/test.md` 4).
fn is_assertion(report: &ExceptionReport) -> bool {
    report.class_types.contains(&exc::ASSERTION_FAILED)
}

fn print_running(count: usize, seed: i64) {
    println!(
        "running {count} test{} (seed {seed})",
        if count == 1 { "" } else { "s" }
    );
}

fn print_line(r: &TestReport) {
    match r.outcome {
        Outcome::Skip if r.details.is_empty() => println!("{} {}", r.outcome.word(), r.name),
        Outcome::Skip => println!("{} {}: {}", r.outcome.word(), r.name, r.details),
        _ => println!(
            "{} {} ({}ms)",
            r.outcome.word(),
            r.name,
            r.elapsed.as_millis()
        ),
    }
}

/// The details of the failed tests (and of every run test with `--show-output`), in test
/// table order (`docs/spec/test.md` 5, 13).
fn print_details(reports: &[TestReport], show_output: bool) {
    for r in reports {
        let failed = r.outcome.failed();
        let shown = failed || (show_output && r.outcome == Outcome::Ok);
        if !shown {
            continue;
        }
        println!();
        println!("---- {} ----", r.name);
        if failed {
            print!("{}", r.details);
        }
        for (label, bytes) in [("stdout", &r.stdout), ("stderr", &r.stderr.full)] {
            if bytes.is_empty() {
                continue;
            }
            println!("{label}:");
            let text = String::from_utf8_lossy(bytes);
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
        }
    }
}

fn print_summary(
    reports: &[TestReport],
    filtered_out: usize,
    summary: &RunSummary,
    snapshots: Option<&SnapshotCounts>,
) {
    let counts = report::Counts::of(reports);
    let failed = counts.failed + counts.errors > 0;
    println!();
    println!(
        "test result: {}. {} ok; {} failed; {} errors; {} skipped; {} filtered out",
        if failed { "FAILED" } else { "ok" },
        counts.ok,
        counts.failed,
        counts.errors,
        counts.skipped,
        filtered_out
    );
    if let Some(c) = snapshots {
        println!(
            "snapshots: {} written; {} unused (kept)",
            c.written, c.unused
        );
    }
    if failed {
        println!();
        println!("to run a failed test again:");
        for r in reports.iter().filter(|r| r.outcome.failed()) {
            println!("  {}", repro_command(summary, &r.name));
        }
    }
    if let Some(info) = &summary.interrupted {
        println!();
        let count = info.running.len();
        println!(
            "interrupted by {}: {count} running test{} not reported",
            info.signal.name(),
            if count == 1 { "" } else { "s" }
        );
        for (_, name) in &info.running {
            println!("  {name}");
        }
    }
}

fn repro_command(summary: &RunSummary, name: &str) -> String {
    let shuffle = if summary.shuffle { " --shuffle" } else { "" };
    format!(
        "puy test --seed {}{shuffle} --filter {} --exact",
        summary.seed,
        shell_quote(name)
    )
}

/// `s` in single quotes for a POSIX shell (`'` written as `'\''`).
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs two tests with a replaceable console so host calls can block inside a VM turn.
    #[cfg(not(target_os = "wasi"))]
    fn run_console_tests(
        jobs: usize,
        timeout: u64,
        make_console: impl Fn(CaptureConsole) -> Box<dyn puy_host::Console> + Send + Sync + 'static,
    ) -> (Vec<TestReport>, bool) {
        let config = IsolateConfig {
            shutdown_grace: Duration::from_millis(100),
            stdout_buffering: puy_core::vm::StdoutBuffering::Full,
            extensions: runtime::extensions(),
            ..Default::default()
        };
        let source = TestSource {
            path: "Console_test.pas".into(),
            rel: None,
            bytes: br#"
unit Console_test;
interface
implementation
[Test]
procedure First;
begin
  WriteLn('first');
end;
[Test]
procedure Second;
begin
  WriteLn('second');
end;
end.
"#
            .to_vec(),
        };
        let mut provider = runtime::FileSourceProvider;
        let options = puy_core::driver::CompileOptions {
            extensions: config.extensions.clone(),
            ..Default::default()
        };
        let compiled = compile_tests(vec![source], None, &mut provider, &options).unwrap();
        let bytes = compiled.module.expect("the test unit compiles");
        let module = Module::decode(&bytes, puy_core::VERSION).unwrap();
        let run = TestRun {
            module: VerifiedModule::new(Arc::new(module)).unwrap(),
            seed: 1,
            timeout,
            snapshots: Arc::new(Mutex::new(Snapshots::new(false, &[]))),
            skip_class: None,
            config,
            make_host: Arc::new(move |reactor, capture| {
                let mut host = test_host(reactor, capture.clone());
                host.console = Some(make_console(capture));
                host
            }),
        };
        let queue = (0..2)
            .map(|index| TestWork {
                index,
                position: index,
                console: CaptureConsole::default(),
            })
            .collect();
        let mut reports = OrderedReports::new(2, false);
        let end = run_tests(run, queue, jobs, &mut reports, &InterruptPort::default()).unwrap();
        (reports.finished, end.abandoned)
    }

    // A blocked console write in a one-worker run times out, preserves captured output,
    // and leaves the next test for a replacement worker.
    #[cfg(not(target_os = "wasi"))]
    #[test]
    fn abandoned_worker_does_not_block_the_next_test() {
        use std::sync::mpsc;

        struct BlockedConsole {
            capture: CaptureConsole,
            release: Arc<Mutex<mpsc::Receiver<()>>>,
        }

        impl puy_host::Console for BlockedConsole {
            fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
                let written = self.capture.write(stream, bytes);
                if bytes == b"first\n" {
                    // The timeout here only bounds the test if the watchdog regresses.
                    let _ = self
                        .release
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(10));
                }
                written
            }

            fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
                self.capture.read(max)
            }
        }

        let (unblock, release) = mpsc::channel();
        let release = Arc::new(Mutex::new(release));
        let (reports, abandoned) = run_console_tests(1, 1, move |capture| {
            Box::new(BlockedConsole {
                capture,
                release: Arc::clone(&release),
            })
        });
        assert!(abandoned);
        let blocked = &reports[0];
        assert_eq!(blocked.outcome, Outcome::Error);
        assert!(blocked.elapsed >= Duration::from_millis(1100));
        assert_eq!(
            blocked.details,
            "error: the test did not finish within 1 second\n"
        );
        assert_eq!(blocked.stdout, b"first\n");
        let next = &reports[1];
        assert_eq!(next.outcome, Outcome::Ok);
        assert_eq!(next.stdout, b"second\n");
        // Let the detached worker return once the watchdog's result has been checked.
        let _ = unblock.send(());
    }

    // Both tests must reach their console write before either can finish, which requires
    // two workers executing at the same time.
    #[cfg(not(target_os = "wasi"))]
    #[test]
    fn two_workers_run_tests_concurrently() {
        use std::sync::Condvar;

        struct RendezvousConsole {
            capture: CaptureConsole,
            rendezvous: Arc<(Mutex<usize>, Condvar)>,
        }

        impl puy_host::Console for RendezvousConsole {
            fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
                let (arrived, both_arrived) = &*self.rendezvous;
                let mut arrived = arrived.lock().unwrap();
                *arrived += 1;
                both_arrived.notify_all();
                let (arrived, _) = both_arrived
                    .wait_timeout_while(arrived, Duration::from_secs(5), |count| *count < 2)
                    .unwrap();
                let output = if *arrived == 2 {
                    bytes
                } else {
                    b"rendezvous timed out\n"
                };
                self.capture.write(stream, output)
            }

            fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
                self.capture.read(max)
            }
        }

        let rendezvous = Arc::new((Mutex::new(0), Condvar::new()));
        let (reports, abandoned) = run_console_tests(2, 15, move |capture| {
            Box::new(RendezvousConsole {
                capture,
                rendezvous: Arc::clone(&rendezvous),
            })
        });
        assert!(!abandoned);
        assert_eq!(reports.len(), 2);
        for (report, output) in reports.iter().zip([b"first\n".as_slice(), b"second\n"]) {
            assert_eq!(report.outcome, Outcome::Ok, "{}", report.name);
            assert_eq!(report.stdout, output, "{}", report.name);
        }
    }

    // The seed of a test depends on the run's seed and the test's name only, so filtering does
    // not change it (values worked out apart from the implementation, from the definition in
    // `docs/spec/test.md` 7).
    #[test]
    fn test_seed_mixes_the_run_seed_and_the_name() {
        for (run, name, seed) in [
            (0, "", 0xF52A_15E9_A9B5_E89B),
            (42, "a", 0x2C98_7FE0_B5E2_7E11),
            (-1, "T_test.Alone", 0x613F_48E2_B8CA_898A),
        ] {
            assert_eq!(test_seed(run, name), seed, "{run} {name}");
        }
    }

    // A name with a quote is quoted so that the shell gives it back as is.
    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(
            shell_quote("T_test.Echo('a', 1)"),
            "'T_test.Echo('\\''a'\\'', 1)'"
        );
        assert_eq!(shell_quote("T_test.Alone"), "'T_test.Alone'");
    }
}
