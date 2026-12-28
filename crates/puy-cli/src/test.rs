//! `puy test` (`docs/spec/test.md`): finds the test units, compiles them into one module, runs
//! each test in an isolate of its own and reports the results.

mod bench;
mod coverage;
mod doc_examples;
mod examples;
mod markdown;
#[cfg(not(target_os = "wasi"))]
mod parallel;
mod report;
mod snapshot;

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use puy_core::bytecode::{FIRST_TYPE_INDEX, Module, TYPE_CLASS, exc};
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::driver::{
    PackageRoot, TestSource, compile_tests, is_unit_source, root_prefix, test_unit_name_of,
    unit_name_of,
};
use puy_core::source::SourceProvider;
use puy_core::vm::{
    ExceptionReport, ExitKind, ExitStatus, HashSeed, Isolate, IsolateConfig, IsolateError,
    ProbeCounts, ProbeTotals, RunOutcome, VerifiedModule, VmError, hash, render_leaks,
};
use puy_host::{HostError, HostFuture, HostSet, LogSink, OutStream, Random};

use crate::args::{Format, Options, TestArgs};
use crate::{manifest, output, runtime};
use coverage::{Coverage, Measured};
use examples::{Compiled, Example, ExamplesError, RunnableExample};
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
    /// With `--coverage`, what the probes of its isolates counted.
    counts: Option<ProbeCounts>,
    /// Something of the test was left running: `counts` does not have what it ran.
    lost: bool,
}

impl TestReport {
    fn new(name: String, location: TestLocation, outcome: Outcome, details: String) -> Self {
        Self {
            name,
            outcome,
            elapsed: Duration::ZERO,
            details,
            stdout: Vec::new(),
            stderr: CapturedStderr::default(),
            location,
            program: None,
            last: None,
            counts: None,
            lost: false,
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
        // The thunk is named `<unit>.<test:...>` (`<unit>.<bench:...>` for a benchmark), even
        // when the declaration is in an include.
        let name = &module.funcs[entry.func as usize].name;
        let (unit, _) = name
            .split_once(".<test:")
            .or_else(|| name.split_once(".<bench:"))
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

/// The end of a run whose compilation failed, after the text of the diagnostics: the report with
/// no test (`json`: the diagnostics in JSON) and the JUnit file. Returns the exit code.
fn compile_failed(
    diagnostics: &[Diagnostic],
    sources: &puy_core::source::SourceMap,
    json: Option<String>,
    summary: &RunSummary,
    args: &TestArgs,
    opts: &Options,
) -> u8 {
    if let Some(b) = &args.bench {
        if opts.format == Format::Json {
            bench::report_none(b, json.as_deref(), opts);
        }
        return 1;
    }
    if opts.format == Format::Json {
        report::print_json(&[], 0, summary, json.as_deref(), None, None);
    }
    if let Some(path) = &args.junit {
        let text = puy_core::diagnostics::render::render_all(diagnostics, sources);
        if !report::write_file(path, &report::junit_compile_error(&text), opts) {
            return 2;
        }
    }
    1
}

/// The inline metadata of the script next to the tests outside a package (`docs/spec/packages.md`
/// 12): the tests follow its dependencies, `toolchain` and `[runtime]`.
pub struct ScriptMetadata {
    /// The script, from the working directory
    path: String,
    bytes: Vec<u8>,
    /// What was read of it: the script is `FileId(0)` of its diagnostics
    pub loaded: manifest::Loaded,
}

/// The inline metadata the tests passed to `puy test` outside a package follow
/// (`docs/spec/packages.md` 12): that of the programs and scripts next to them which have one.
/// `None` when none has. Programs with different metadata are a usage error (exit code 2): the
/// tests are compiled into one module, with one set of dependencies.
pub fn script_metadata(args: &TestArgs, opts: &Options) -> Result<Option<ScriptMetadata>, u8> {
    let files = collect(args, None, None, None, opts)?;
    let mut found: Option<ScriptMetadata> = None;
    for (test, _) in files {
        let Some((_, program)) = puy_core::driver::adjacent_program(&test) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&program) else {
            continue;
        };
        let Some((_, text)) = manifest::inline_metadata(&bytes) else {
            continue;
        };
        match &found {
            Some(f) if manifest::inline_metadata(&f.bytes).map(|(_, t)| t) == Some(text) => {}
            Some(f) => {
                eprintln!(
                    "{}",
                    crate::args::usage_text(
                        Some(args.command()),
                        &format!(
                            "the inline metadata of `{}` and of `{program}` differ; run their tests with separate `puy test`",
                            f.path
                        )
                    )
                );
                return Err(2);
            }
            None => {
                let loaded = manifest::load_for_file(&program, &bytes);
                found = Some(ScriptMetadata {
                    path: program,
                    bytes,
                    loaded,
                });
            }
        }
    }
    Ok(found)
}

/// The first script with inline metadata next to the tests that `paths` name, outside a package:
/// the one whose version `puy test` takes (`docs/spec/build.md` 8.8). It says nothing about the
/// paths: [`script_metadata`] does.
#[cfg(not(target_os = "wasi"))]
pub fn script_beside(paths: &[String]) -> Option<String> {
    let mut tests = Vec::new();
    for p in paths {
        if std::path::Path::new(p).is_dir() {
            tests.extend(tests_in(p).unwrap_or_default());
        } else {
            tests.push(test_beside(p).unwrap_or_else(|| p.clone()));
        }
    }
    tests
        .iter()
        .filter_map(|test| puy_core::driver::adjacent_program(test))
        .map(|(_, program)| program)
        .find(|program| {
            std::fs::read(program).is_ok_and(|b| manifest::inline_metadata(&b).is_some())
        })
}

/// `puy test` with the `puy.toml` of the package (`None` without a package), or else the inline
/// metadata of the script next to the tests, and the runtime settings read at the start (the
/// run's seed among them).
pub fn test(
    args: &TestArgs,
    package: Option<manifest::Loaded>,
    script: Option<ScriptMetadata>,
    opts: &Options,
    settings: runtime::StartupSettings,
) -> u8 {
    // At the root of a workspace without paths: each member in turn, with a report of its own
    // (`docs/spec/packages.md` 8.3)
    if args.paths.is_empty()
        && let Some(ws) = package
            .as_ref()
            .filter(|p| !p.diagnostics.iter().any(Diagnostic::is_error))
            .and_then(|p| p.workspace.clone())
            .filter(|w| w.member.is_none())
    {
        if args.junit.is_some() {
            eprintln!(
                "{}",
                crate::args::usage_text(
                    Some("test"),
                    "`--junit` writes the report of one package; at the root of a workspace, run `puy test --junit` in each member"
                )
            );
            return 2;
        }
        if args.coverage_lcov.is_some() {
            eprintln!(
                "{}",
                crate::args::usage_text(
                    Some("test"),
                    "`--coverage-lcov` writes the report of one package; at the root of a workspace, run `puy test --coverage-lcov` in each member"
                )
            );
            return 2;
        }
        let file = if opts.profile.out.is_some() {
            Some("--profile-out")
        } else {
            opts.profile
                .waits_out
                .as_ref()
                .map(|_| "--profile-waits-out")
        };
        let file =
            file.map(|option| (option, "--profile", "profile"))
                .or(opts.trace.out.as_ref().map(|_| {
                    let with = if opts.trace.on {
                        "--trace"
                    } else {
                        "--trace-refs"
                    };
                    ("--trace-out", with, "trace")
                }));
        if let Some((option, with, what)) = file {
            let command = args.command();
            eprintln!(
                "{}",
                crate::args::usage_text(
                    Some(command),
                    &format!(
                        "`{option}` writes the {what} of one package; at the root of a workspace, run `puy {command} {with} {option}` in each member"
                    )
                )
            );
            return 2;
        }
        // The members before `first` were tested by the `puy` that handed this one the rest, which
        // also wrote the name of `first` (`docs/spec/build.md` 6.11)
        let left = crate::tests_left();
        let (first, mut worst) = left.unwrap_or((0, 0));
        for (i, member) in ws.members.iter().enumerate().skip(first) {
            let prefix = ws.member_root(i);
            if opts.format == Format::Text && left.is_none_or(|(first, _)| i > first) {
                if i > 0 {
                    println!();
                }
                println!("member `{}`", member.dir);
            }
            let loaded = manifest::load_package_at(&prefix);
            let root = PackageRoot {
                unit_prefix: loaded.as_ref().and_then(manifest::Loaded::unit_prefix),
                ..PackageRoot::default()
            };
            let progress = crate::Progress {
                stdin: None,
                member: Some((i, worst)),
            };
            let here = Some((root, prefix));
            let code = test_package(args, loaded, None, opts, &settings, here, progress);
            worst = worst.max(code);
        }
        return worst;
    }
    let here = manifest::find_package_root("<eval>").map(|mut root| {
        root.unit_prefix = package.as_ref().and_then(manifest::Loaded::unit_prefix);
        let prefix = root_prefix("", root.levels);
        (root, prefix)
    });
    let progress = crate::Progress::default();
    test_package(args, package, script, opts, &settings, here, progress)
}

/// [`test`] of one package: `here` is its root and the prefix of its paths from the working
/// directory, and `progress` what was done before it.
fn test_package(
    args: &TestArgs,
    package: Option<manifest::Loaded>,
    script: Option<ScriptMetadata>,
    opts: &Options,
    settings: &runtime::StartupSettings,
    here: Option<(PackageRoot, String)>,
    progress: crate::Progress,
) -> u8 {
    // The file of `--compare` is read before anything else (`docs/spec/test.md` 15.5)
    let base = match args.bench.as_ref().and_then(|b| b.compare.as_deref()) {
        Some(path) => match bench::Baseline::read(path, opts) {
            Ok(b) => Some(b),
            Err(code) => return code,
        },
        None => None,
    };
    let (root, prefix) = match here {
        Some((r, p)) => (Some(r), Some(p)),
        None => (None, None),
    };
    let mut package = package;
    // The Markdown files whose examples are checked (`docs/spec/doc-comments.md` 9.1)
    let mut documents = std::collections::BTreeSet::new();
    if let (None, Some(loaded), Some(prefix)) = (&args.bench, &mut package, prefix.as_deref())
        && let Some(manifest) = &loaded.manifest
    {
        let (files, errors) = markdown::files(&manifest.test_markdown, prefix);
        documents = files;
        loaded.diagnostics.extend(errors);
    }
    // The errors of `puy.toml` are reported below, rather than a file it would name
    let known = package
        .as_ref()
        .is_none_or(|p| !p.diagnostics.iter().any(Diagnostic::is_error))
        .then_some(&documents);
    let files = match collect(args, root.as_ref(), prefix.as_deref(), known, opts) {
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
    // The dependencies of the package (`docs/spec/packages.md` 9.1): what cannot be prepared
    // stops before compiling, with the errors of `puy.toml`
    let mut root = root;
    let mut deps_provider = crate::deps::PackageProvider::default();
    let mut all_packages = Vec::new();
    let mut prebuilt = Vec::new();
    if let (Some(loaded), Some(r), Some(prefix)) = (&mut package, &mut root, prefix.as_deref())
        && let Some(m) = loaded.manifest.as_ref()
        && (m.package.is_some() || loaded.workspace.is_some())
    {
        let ws = loaded.workspace.as_ref();
        let opts = crate::deps_options(opts);
        match crate::deps::prepare_for(prefix, m, ws, &mut loaded.files, 0, &opts) {
            Ok(p) => {
                r.packages = p.packages;
                r.dependencies = p.dependencies;
                r.script = m.package.is_none();
                deps_provider = p.provider;
                all_packages = p.all;
                prebuilt = p.prebuilt;
            }
            Err(f) => loaded.diagnostics.extend(f.diagnostics),
        }
    }
    // The files the tests read with `Puy.Resources`, from the disk (`docs/spec/build.md` 5.3):
    // the package's, or those of the script next to the tests
    let resources = match (&package, &script) {
        (Some(loaded), _) => loaded
            .manifest
            .as_ref()
            .zip(prefix.as_deref())
            .and_then(|(m, prefix)| crate::resources::Plan::new(prefix, m, None, false)),
        (None, Some(s)) => s
            .loaded
            .manifest
            .as_ref()
            .and_then(|m| crate::resources::Plan::new(&root_prefix(&s.path, 0), m, None, true)),
        (None, None) => None,
    };
    // The dependencies of the script next to the tests (`docs/spec/packages.md` 12): the script
    // is the first file of the diagnostics of its metadata
    let package = package.or_else(|| {
        let mut script = script?;
        let mut files = vec![(script.path.clone(), std::mem::take(&mut script.bytes))];
        let mut loaded = script.loaded;
        if let Some(m) = loaded.manifest.as_ref()
            && let Some((_, metadata)) = manifest::inline_metadata(&files[0].1)
        {
            match crate::deps::prepare_script(
                &script.path,
                m,
                metadata,
                &mut loaded.files,
                1,
                &crate::deps_options(opts),
            ) {
                Ok(p) => root = crate::script_root(p, &mut deps_provider),
                Err(f) => loaded.diagnostics.extend(f.diagnostics),
            }
        }
        files.append(&mut loaded.files);
        loaded.files = files;
        Some(loaded)
    });
    // The files of the dependency packages (`docs/spec/packages.md` 10.2)
    let member_of = package
        .as_ref()
        .and_then(|p| p.workspace.as_ref())
        .filter(|w| w.member.is_some())
        .map(|w| w.root.clone());
    let resources = resources.map(|p| {
        let p = match &root {
            Some(r) => p.with_dependencies(&r.packages, &deps_provider),
            None => p,
        };
        match &member_of {
            Some(ws_root) => p.with_workspace(ws_root, &all_packages, &deps_provider),
            None => p,
        }
    });
    let warnings = package
        .as_ref()
        .map(|p| p.warnings.clone())
        .unwrap_or_default();
    // The prebuilt extensions the tests use (`docs/spec/build.md` 6.11). Tests are no program of
    // `bin/`: `[executable.<name>]` is not theirs
    let fixed = package
        .as_ref()
        .and_then(|p| crate::fixed_libc("<eval>", p));
    let mut co = crate::compile_options_for_package(root.clone(), warnings, &prebuilt, opts);
    // `puy bench` compiles a release build unless `--debug` (`docs/spec/test.md` 15.1)
    if let Some(b) = &args.bench {
        co.build.release = !b.debug;
        co.build.test = false;
    }
    co.variable_dump = settings.needs_variables();
    co.coverage = args.coverage;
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
    // The errors of `puy.toml` stop before compiling (`docs/spec/packages.md` 1.1)
    if let Some(manifest::Loaded {
        diagnostics: diags,
        files: manifest_files,
        ..
    }) = package
        && diags.iter().any(Diagnostic::is_error)
    {
        let mut files = puy_core::source::SourceMap::new();
        for (shown, bytes) in manifest_files {
            files.add(puy_core::source::SourceFile::new(shown, bytes));
        }
        let json = (opts.format == Format::Json)
            .then(|| puy_core::diagnostics::json::diagnostics_json(&diags, &files));
        if opts.format == Format::Text {
            output::emit_diagnostics(&diags, &files, opts, false, None);
        }
        return compile_failed(&diags, &files, json, &summary, args, opts);
    }
    // The module compiled before from the same tests (`docs/spec/packages.md` 13). It does not
    // tell where the lines of the coverage are
    let entry = if opts.no_cache || args.coverage {
        None
    } else {
        crate::compiled::Key::new(args.command()).and_then(|mut key| {
            for t in &sources {
                key.input(&t.path, &t.bytes);
                key.text("rel", &format!("{:?}", t.rel));
            }
            key.text("prefix", &format!("{prefix:?}"));
            key.options(&co);
            key.entry()
        })
    };
    // The examples in the documentation of the package (`docs/spec/doc-comments.md` 8), which
    // are found and compiled once the tests are
    let documented = root
        .as_ref()
        .filter(|r| !r.script && args.bench.is_none())
        .zip(prefix.as_deref());
    let prepare = |provider: &crate::deps::PackageProvider| {
        documented.map_or_else(
            || Ok(Examples::default()),
            |(root, prefix)| Examples::prepare(args, &documents, root, prefix, provider, &co),
        )
    };
    let linked_all = |module: Option<&Module>, examples: &Examples| {
        let units: Vec<&str> = module
            .into_iter()
            .chain(examples.modules())
            .flat_map(|m| &m.ext_units)
            .map(|u| u.name.as_str())
            .collect();
        let target = crate::prebuilt::host_target();
        crate::prebuilt::link::linked_units(&prebuilt, &units, target, fixed.as_ref())
    };
    let mut examples = None;
    let mut diagnostics = None;
    let mut measured = None;
    let mut handed_over = None;
    let decoded = match entry.as_ref().and_then(|e| e.lookup(&mut deps_provider)) {
        Some(module) => Some(Ok(module)),
        None => 'compile: {
            let mut recorder = crate::compiled::Recorder::new(&mut deps_provider);
            let out = compile_tests(sources, prefix.clone(), &mut recorder, &co);
            let compiled = out.as_ref().is_none_or(|o| o.module.is_some());
            let mut unused_errors = None;
            if args.coverage && compiled {
                let map = out.as_ref().and_then(|o| o.coverage.clone());
                match Measured::new(
                    map.unwrap_or_default(),
                    prefix.as_deref(),
                    &mut recorder,
                    &co,
                ) {
                    Ok(m) => measured = Some(m),
                    Err(failed) => unused_errors = Some(failed),
                }
            }
            let Some(out) = out.filter(|_| unused_errors.is_none()) else {
                // A unit no test uses does not compile (`docs/spec/test.md` 16.1): its errors
                if let Some(mut failed) = unused_errors {
                    failed.diagnostics.retain(Diagnostic::is_error);
                    let json = (opts.format == Format::Json).then(|| {
                        puy_core::diagnostics::json::diagnostics_json(
                            &failed.diagnostics,
                            &failed.sources,
                        )
                    });
                    if opts.format == Format::Text {
                        output::emit_diagnostics(
                            &failed.diagnostics,
                            &failed.sources,
                            opts,
                            false,
                            Some(failed.files.as_slice()),
                        );
                    }
                    return compile_failed(
                        &failed.diagnostics,
                        &failed.sources,
                        json,
                        &summary,
                        args,
                        opts,
                    );
                }
                // No test unit: the same report as when no test is chosen (`docs/spec/test.md`
                // 1, 5), unless there are examples
                if let Some(b) = &args.bench {
                    return bench::report_none(b, None, opts);
                }
                break 'compile None;
            };
            let has_errors = out.diagnostics.iter().any(|d| d.is_error());
            // Only a compilation without diagnostics is kept (the same as `puy run`)
            if out.diagnostics.is_empty()
                && let Some(bytes) = &out.module
                && let Some(e) = &entry
                && e.store(recorder, bytes)
            {
                crate::cache::clean_automatically();
            }
            // Before the diagnostics, which the `puy` that is handed the tests reports too
            if !has_errors && let Some(module) = &out.stages.module {
                let found = prepare(&deps_provider);
                if let Ok(found) = &found {
                    let linked = linked_all(Some(module), found);
                    handed_over = crate::hand_over(&linked, progress, opts);
                }
                examples = Some(found);
            }
            diagnostics = (opts.format == Format::Json && !out.diagnostics.is_empty()).then(|| {
                puy_core::diagnostics::json::diagnostics_json(&out.diagnostics, &out.sources)
            });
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
                return compile_failed(
                    &out.diagnostics,
                    &out.sources,
                    diagnostics,
                    &summary,
                    args,
                    opts,
                );
            };
            Some(Module::decode(&bytes, puy_core::VERSION))
        }
    };
    let verified = decoded
        .map(|m| {
            let m = m.map_err(|e| e.to_string())?;
            VerifiedModule::new(Arc::new(m)).map_err(|e| e.to_string())
        })
        .transpose();
    // `None` without a test unit
    let module = match verified {
        Ok(m) => m,
        Err(e) => {
            output::emit_fatal("F0004", &e, opts);
            return 101;
        }
    };
    let examples = match examples.unwrap_or_else(|| prepare(&deps_provider)) {
        Ok(found) => found,
        // The errors of the units stop the run as those of the test units do
        Err(ExamplesError::Unit(errors, sources)) => {
            let json = (opts.format == Format::Json)
                .then(|| puy_core::diagnostics::json::diagnostics_json(&errors, &sources));
            if opts.format == Format::Text {
                output::emit_diagnostics(&errors, &sources, opts, false, None);
            }
            return compile_failed(&errors, &sources, json, &summary, args, opts);
        }
        Err(ExamplesError::Module(e)) => {
            output::emit_fatal("F0004", &e, opts);
            return 101;
        }
    };
    // A module from the cache was not handed over yet
    let linked = linked_all(module.as_ref().map(VerifiedModule::module), &examples);
    let failed = handed_over.or_else(|| crate::hand_over(&linked, progress, opts));
    if let Err((d, code)) = crate::prebuilt_loaded(linked, failed) {
        if code == 101 {
            output::emit_standalone(&d, opts, false);
            return code;
        }
        if opts.format == Format::Text {
            output::emit_standalone_with_notes(&d, opts);
        }
        let (diagnostics, sources) = ([*d], puy_core::source::SourceMap::new());
        let json = puy_core::diagnostics::json::diagnostics_json(&diagnostics, &sources);
        return compile_failed(&diagnostics, &sources, Some(json), &summary, args, opts);
    }
    runtime::set_running();
    let tests = module.as_ref().map_or(&[][..], |m| &m.module().tests);
    // The tests of `puy test`, or the benchmarks of `puy bench` (`docs/spec/test.md` 15)
    let of_kind: Vec<usize> = (0..tests.len())
        .filter(|&i| tests[i].bench == args.bench.is_some())
        .collect();
    let chosen: Vec<usize> = of_kind
        .iter()
        .copied()
        .filter(|&i| selected(&tests[i].name, args))
        .collect();
    let filtered_out = of_kind.len() - chosen.len() + examples.filtered_out;
    // The examples, in modules of their own, are neither traced nor profiled
    let tracer = settings
        .trace
        .as_ref()
        .zip(module.as_ref())
        .map(|(output, module)| runtime::Tracer::start(module, output, &output::reporter(opts)));
    let profile = match settings.profile.as_ref().zip(module.as_ref()) {
        None => None,
        Some((output, module)) => {
            match runtime::launch::start_profiler(module, &output::reporter(opts)) {
                Ok(profiler) => Some((profiler, output)),
                Err(code) => return code,
            }
        }
    };
    let probe = profile
        .as_ref()
        .map(|(p, _)| p.probe())
        .or_else(|| tracer.as_ref().map(|t| t.probe()));
    if let (Some(b), Some(module)) = (&args.bench, &module) {
        return bench::run(
            module,
            &chosen,
            filtered_out,
            b,
            seed,
            diagnostics.as_deref(),
            bench::Context {
                config: test_config(settings, resources, 1, probe),
                make_host: Arc::new(test_host),
                base,
                profile,
                tracer,
            },
            opts,
        );
    }
    let count = chosen.len() + examples.compiled.len();
    if opts.format == Format::Text {
        print_running(count, seed);
    }
    let mut reports = OrderedReports::new(count, opts.format == Format::Text);
    let mut queue = Vec::new();
    let first_example = chosen.len();
    if let Some(module) = &module {
        let skip_class = skip_test_class(module.module());
        for (position, index) in chosen.into_iter().enumerate() {
            let entry = &tests[index];
            if let Some(reason) = &entry.skip {
                let location = TestLocation::new(module.module(), entry);
                reports.record(
                    position,
                    TestReport::new(entry.name.clone(), location, Outcome::Skip, reason.clone()),
                );
            } else {
                queue.push(TestWork {
                    position,
                    what: Work::Test {
                        module: module.clone(),
                        index,
                        skip_class,
                    },
                    console: CaptureConsole::new(opts.format),
                });
            }
        }
    }
    for (i, example) in examples.compiled.into_iter().enumerate() {
        let position = first_example + i;
        match example {
            Compiled::Done(report) => reports.record(position, *report),
            Compiled::Run(example) => queue.push(TestWork {
                position,
                what: Work::Example(example),
                console: CaptureConsole::new(opts.format),
            }),
        }
    }
    if args.shuffle {
        shuffle(&mut queue, seed);
    }
    summary.jobs = job_count(args, queue.len());
    let run = TestRun {
        counted: measured.as_ref().zip(module.as_ref()).map(|(m, module)| {
            ProbeTotals::counting(module, m.functions(module.module().funcs.len()))
        }),
        seed,
        timeout: args.timeout,
        snapshots: Arc::clone(&snapshots),
        config: test_config(settings, resources, summary.jobs, probe),
        make_host: Arc::new(test_host),
    };
    let port = Arc::new(InterruptPort::default());
    // SIGINT / SIGTERM nobody watches interrupt the run (`docs/design/process.md` 7.4)
    #[cfg(not(target_os = "wasi"))]
    {
        let shutdown_grace = settings.shutdown_grace;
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
    if end.interrupted.is_some() {
        reports.flush_interrupted();
    }
    summary.duration = end.duration;
    summary.interrupted = end.interrupted;
    let counts = module.and_then(|_| snapshots.lock().unwrap_or_else(|e| e.into_inner()).counts());
    let coverage = measured.map(|m| m.report(&reports.counts, reports.lost));
    let code = emit_results(
        &reports.finished,
        filtered_out,
        &summary,
        diagnostics.as_deref(),
        counts.as_ref(),
        coverage.as_ref(),
        args,
        opts,
    );
    if let Some((profiler, output)) = profile {
        profiler.finish(output, &output::reporter(opts));
    }
    if let Some(tracer) = tracer {
        tracer.finish(&output::reporter(opts));
    }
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

/// The examples a run checks, compiled.
#[derive(Default)]
struct Examples {
    compiled: Vec<Compiled>,
    /// How many `--filter` left out.
    filtered_out: usize,
}

impl Examples {
    fn prepare(
        args: &TestArgs,
        documents: &std::collections::BTreeSet<String>,
        root: &PackageRoot,
        prefix: &str,
        mut provider: &crate::deps::PackageProvider,
        co: &puy_core::driver::CompileOptions,
    ) -> Result<Self, ExamplesError> {
        let (mut found, mut reader) =
            doc_examples::find(args, root, prefix, &co.build.defines, &mut provider);
        let more = markdown::find(documents, args, root, prefix, &mut reader, &mut provider);
        found.extend(more);
        if !reader.errors.is_empty() {
            return Err(ExamplesError::Unit(reader.errors, reader.sources));
        }
        let count = found.len();
        let chosen: Vec<Example> = found
            .into_iter()
            .filter(|e| selected(&e.name, args))
            .collect();
        let jobs = job_count(args, chosen.len());
        let compiled = examples::compile_all(&chosen, provider, co, jobs);
        Ok(Self {
            filtered_out: count - chosen.len(),
            compiled: compiled?,
        })
    }

    /// The modules of the examples that run.
    fn modules(&self) -> impl Iterator<Item = &Module> {
        self.compiled.iter().filter_map(|c| match c {
            Compiled::Done(_) => None,
            Compiled::Run(e) => Some(e.module.module()),
        })
    }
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
    /// The tests or benchmarks that were running then, by their position and name.
    running: Vec<(usize, String)>,
}

impl Interrupted {
    fn print_text(&self, noun: &str) {
        println!();
        let count = self.running.len();
        println!(
            "interrupted by {}: {count} running {noun}{} not reported",
            self.signal.name(),
            if count == 1 { "" } else { "s" }
        );
        for (_, name) in &self.running {
            println!("  {name}");
        }
    }

    fn write_json(&self, w: &mut puy_core::diagnostics::json::JsonWriter) {
        w.field_object("interrupted")
            .field_string("signal", self.signal.name())
            .field_array("running");
        for (_, name) in &self.running {
            w.string(name);
        }
        w.end_array().end_field().end_object().end_field();
    }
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
    /// The sum of the counts of the tests recorded (`TestReport::counts`, taken out of them).
    counts: ProbeCounts,
    /// How many of the tests recorded are not counted whole (`TestReport::lost`).
    lost: usize,
    text: bool,
}

impl OrderedReports {
    fn new(count: usize, text: bool) -> Self {
        Self {
            waiting: (0..count).map(|_| None).collect(),
            finished: Vec::with_capacity(count),
            counts: ProbeCounts::default(),
            lost: 0,
            text,
        }
    }

    fn record(&mut self, position: usize, mut report: TestReport) {
        if let Some(counts) = report.counts.take() {
            self.counts.add(&counts);
        }
        self.lost += usize::from(report.lost);
        self.waiting[position] = Some(report);
        while let Some(Some(report)) = self.waiting.get_mut(self.finished.len()).map(Option::take) {
            self.publish(report);
        }
    }

    // Once interrupted, no more reports will arrive to fill gaps in table order.
    fn flush_interrupted(&mut self) {
        for report in std::mem::take(&mut self.waiting).into_iter().flatten() {
            self.publish(report);
        }
    }

    fn publish(&mut self, report: TestReport) {
        if self.text {
            print_line(&report);
        }
        self.finished.push(report);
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
            .run_one(&test, None, Instant::now(), |_| true)?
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

#[allow(clippy::too_many_arguments)]
fn emit_results(
    reports: &[TestReport],
    filtered_out: usize,
    summary: &RunSummary,
    diagnostics: Option<&str>,
    snapshots: Option<&SnapshotCounts>,
    coverage: Option<&Coverage>,
    args: &TestArgs,
    opts: &Options,
) -> u8 {
    match opts.format {
        Format::Text => {
            print_details(reports, args.show_output);
            print_summary(reports, filtered_out, summary, snapshots);
            if let Some(c) = coverage {
                c.print_text();
            }
        }
        Format::Json => report::print_json(
            reports,
            filtered_out,
            summary,
            diagnostics,
            snapshots,
            coverage,
        ),
    }
    if let Some(path) = &args.junit
        && !report::write_file(path, &report::junit_xml(reports), opts)
    {
        return 2;
    }
    if let Some(path) = &args.coverage_lcov
        && let Some(c) = coverage
        && !report::write_file(path, &c.lcov(), opts)
    {
        return 2;
    }
    u8::from(reports.iter().any(|r| r.outcome.failed()))
}

/// The test files to compile, as (path from the working directory, path from the package root)
/// (`docs/spec/test.md` 1). A usage error or a path that cannot be read ends the command.
/// `documents`: the Markdown files with examples, from the root (`None` when they are not known).
fn collect(
    args: &TestArgs,
    root: Option<&PackageRoot>,
    prefix: Option<&str>,
    documents: Option<&std::collections::BTreeSet<String>>,
    opts: &Options,
) -> Result<Vec<(String, Option<String>)>, u8> {
    let mut provider = runtime::FileSourceProvider;
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    if args.paths.is_empty() {
        let (Some(_), Some(prefix)) = (root, prefix) else {
            eprintln!(
                "{}",
                crate::args::usage_text(
                    Some(args.command()),
                    "no package (`puy.toml`) was found; pass the test files to run"
                )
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
        // The tests of the programs and scripts elsewhere in the package (`docs/spec/test.md` 1)
        let mut adjacent = Vec::new();
        // The files of these are found another way, or are not sources
        let skip = |dir: &str| {
            matches!(dir, "src" | "tests" | "dist")
                || dir.rsplit('/').next().is_some_and(|n| n.starts_with('.'))
        };
        walk_package(prefix, "", &skip, &mut |path| {
            if let Some((_, program)) = puy_core::driver::adjacent_program(&path)
                && std::path::Path::new(&format!("{prefix}{program}")).is_file()
            {
                adjacent.push(path);
            }
        });
        adjacent.sort();
        for rel in adjacent {
            out.push((format!("{prefix}{rel}"), Some(rel)));
        }
        return Ok(out);
    }
    for p in &args.paths {
        if std::path::Path::new(p).is_dir() {
            let tests = tests_in(p).map_err(|e| cannot_read(p, &e, opts))?;
            out.extend(tests.into_iter().map(|path| {
                let rel = root.and_then(|r| rel_from_root(&path, r.levels));
                (path, rel)
            }));
            continue;
        }
        let file = p.rsplit(['/', '\\']).next().unwrap_or(p);
        if let Some(test) = test_beside(p) {
            let rel = root.and_then(|r| rel_from_root(&test, r.levels));
            out.push((test, rel));
            continue;
        }
        if test_unit_name_of(file).is_none() {
            let bytes = match provider.read(p) {
                Ok(bytes) => bytes,
                Err(e) => return Err(cannot_read(p, &e, opts)),
            };
            // A unit of the package: the examples in its documentation
            // (`docs/spec/doc-comments.md` 8.3)
            let rel = root.and_then(|r| rel_from_root(p, r.levels));
            if args.bench.is_none()
                && rel
                    .as_deref()
                    .and_then(|r| r.strip_prefix("src/"))
                    .is_some_and(|f| unit_name_of(f).is_some())
                && is_unit_source(&bytes)
            {
                continue;
            }
            if args.bench.is_none() && root.is_some() && markdown::is_markdown(p) {
                if documents.is_none_or(|d| rel.as_ref().is_some_and(|r| d.contains(r))) {
                    continue;
                }
                eprintln!(
                    "{}",
                    crate::args::usage_text(
                        Some(args.command()),
                        &format!(
                            "`{p}` is not one of the files that `markdown` of `[test]` in `puy.toml` names"
                        )
                    )
                );
                return Err(2);
            }
            eprintln!(
                "{}",
                crate::args::usage_text(
                    Some(args.command()),
                    &format!("`{p}` is not a test file (`*_test.pas`)")
                )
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

/// The tests in the folder `path`, in the order of their paths. Every part of a path under the
/// folder is an identifier, as for the files found without paths.
fn tests_in(path: &str) -> Result<Vec<String>, puy_host::HostError> {
    let mut listed = runtime::FileSourceProvider.list(path)?;
    listed.sort();
    let dir = path.trim_end_matches(['/', '\\']);
    Ok(listed
        .iter()
        .map(|f| f.replace('\\', "/"))
        .filter(|f| test_unit_name_of(f).is_some())
        .map(|f| format!("{dir}/{f}"))
        .collect())
}

/// The test next to the program or the script at `path`, which stands for it
/// (`docs/spec/test.md` 1). `None` when there is none, or when `path` is a test itself.
fn test_beside(path: &str) -> Option<String> {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if test_unit_name_of(file).is_some() {
        return None;
    }
    let stem = file.strip_suffix(".pas")?;
    let test = format!("{}{stem}_test.pas", &path[..path.len() - file.len()]);
    std::path::Path::new(&test).is_file().then_some(test)
}

/// Calls `f` with each file under the folder `rel` (empty, or ending with `/`) of the package at
/// `root` (the path to it from the working directory), as a path from the root, but for those in
/// the folders `skip` names and in those that hold a `puy.toml` of their own. Symbolic links are
/// not followed.
fn walk_package(root: &str, rel: &str, skip: &dyn Fn(&str) -> bool, f: &mut dyn FnMut(String)) {
    let dir = if root.is_empty() && rel.is_empty() {
        ".".to_string()
    } else {
        format!("{root}{rel}")
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in entries.flatten() {
        let Ok(name) = e.file_name().into_string() else {
            continue;
        };
        let Ok(kind) = e.file_type() else { continue };
        let path = format!("{rel}{name}");
        if kind.is_dir() {
            if !skip(&path) && !e.path().join("puy.toml").is_file() {
                walk_package(root, &format!("{path}/"), skip, f);
            }
        } else if kind.is_file() {
            f(path);
        }
    }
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
    output::emit_standalone(&cannot_read_diagnostic(path, e), opts, false);
    2
}

fn cannot_read_diagnostic(path: &str, e: &puy_host::HostError) -> Diagnostic {
    Diagnostic::new(
        Code::F(2),
        Severity::Error,
        format!("cannot read `{path}`: {}", e.fixed_text()),
        Stage::Driver,
    )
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
                output::emit_fatal(error.fatal_code(), &error.to_string(), opts);
            }
        }
        std::process::exit(101);
    }
}

#[derive(Clone)]
struct TestWork {
    position: usize,
    what: Work,
    console: CaptureConsole,
}

/// What a [`TestWork`] runs.
#[derive(Clone)]
enum Work {
    /// The test `index` of the test table of the module of the tests.
    Test {
        module: VerifiedModule,
        index: usize,
        /// See [`skip_test_class`].
        skip_class: Option<u32>,
    },
    /// An example in the documentation.
    Example(Arc<RunnableExample>),
}

impl TestWork {
    fn module(&self) -> &VerifiedModule {
        match &self.what {
            Work::Test { module, .. } => module,
            Work::Example(e) => &e.module,
        }
    }

    fn name(&self) -> &str {
        match &self.what {
            Work::Test { module, index, .. } => &module.module().tests[*index].name,
            Work::Example(e) => &e.name,
        }
    }

    fn location(&self) -> TestLocation {
        match &self.what {
            Work::Test { module, index, .. } => {
                let module = module.module();
                TestLocation::new(module, &module.tests[*index])
            }
            Work::Example(e) => e.location(),
        }
    }
}

type MakeTestHost = dyn Fn(&Rc<runtime::Reactor>, CaptureConsole) -> HostSet + Send + Sync;

struct TestRun {
    seed: i64,
    timeout: u64,
    snapshots: SharedSnapshots,
    config: IsolateConfig,
    make_host: Arc<MakeTestHost>,
    /// With `--coverage`, what is counted; each test has totals of its own like these.
    counted: Option<Arc<ProbeTotals>>,
}

impl TestRun {
    fn limit(&self) -> Option<Duration> {
        (self.timeout != 0).then(|| Duration::from_secs(self.timeout))
    }

    /// Runs a test on the current thread, that of the worker numbered `worker` if there is more
    /// than one (shown by the trace). The watcher can refuse to start a VM that took
    /// too long to create.
    fn run_one(
        &self,
        test: &TestWork,
        worker: Option<usize>,
        start: Instant,
        begin: impl FnOnce(&Isolate) -> bool,
    ) -> Result<Option<TestReport>, Fatal> {
        let module = test.module().module();
        let name = test.name();
        let location = test.location();
        let reactor = runtime::Reactor::new()
            .map_err(|e| Fatal::Vm(VmError::internal(format!("cannot create I/O reactor: {e}"))))?;
        let mut host = (self.make_host)(&reactor, test.console.clone());
        // An example has no snapshots, and is not measured: its module is not that of the tests
        let entry = match &test.what {
            Work::Test { index, .. } => Some(&module.tests[*index]),
            Work::Example(_) => None,
        };
        if let Some(entry) = entry {
            let unit_path = module
                .units
                .iter()
                .find(|u| u.name == location.unit)
                .map_or(location.file.as_str(), |u| u.path.as_str());
            host.test = Some(Box::new(TestSnapshots::new(
                &self.snapshots,
                &location.unit,
                unit_path,
                name,
                entry.case,
            )));
        }
        // The test's seed is its random seed too (docs/spec/isolates.md 15.3).
        let seed = test_seed(self.seed, name);
        // A probe of its own: only the tests with a result are counted
        let counted = self.counted.as_ref().filter(|_| entry.is_some());
        let probe = counted.map(|t| t.for_another_run());
        // The records of the trace (`--trace`) name the test
        let measuring = self.config.probe.as_ref().filter(|_| entry.is_some());
        let traced = measuring.and_then(|t| t.for_traced_test(name, worker));
        let config = IsolateConfig {
            hash_seed: HashSeed::Fixed(hash::seed_from_fixed_random_seed(seed)),
            random_seed: Some(seed),
            // The profile (`--profile`) is of all the tests together
            probe: probe.clone().or(traced).or_else(|| measuring.cloned()),
            ..self.config.clone()
        };
        let budget = config.budget_default;
        let deadline = self.limit().and_then(|limit| start.checked_add(limit));
        let mut iso =
            Isolate::from_verified(test.module(), host, config).map_err(Fatal::Isolate)?;
        if !begin(&iso) {
            return Ok(None);
        }
        let arguments = vec![String::new()];
        match &test.what {
            Work::Test { index, .. } => iso.start_test(*index, arguments),
            Work::Example(_) => iso.start_main(arguments),
        }
        .map_err(Fatal::Isolate)?;
        // The time limit cuts a wait on the real clock short too (docs/spec/test.md 8).
        let waiter = runtime::Waiter::new(&iso, reactor);
        let timed_out = || deadline.is_some_and(|deadline| Instant::now() >= deadline);
        let mut program: Option<ExitStatus> = None;
        let mut last = loop {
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
        let (outcome, details) = match &test.what {
            Work::Test { skip_class, .. } => {
                judge(program.as_ref(), last.as_ref(), self.timeout, *skip_class)
            }
            Work::Example(e) => {
                let stdout = test.console.stdout.lock();
                let stdout = stdout.unwrap_or_else(|e| e.into_inner());
                e.judge(&mut program, &mut last, self.timeout, &stdout)
            }
        };
        Ok(Some(TestReport {
            name: name.to_owned(),
            outcome,
            elapsed,
            details,
            stdout: Vec::new(),
            stderr: CapturedStderr::default(),
            location,
            program,
            last,
            lost: probe.as_ref().is_some_and(|p| !all_counted(p)),
            counts: probe.map(|p| p.counts()),
        }))
    }
}

/// Waits for the isolates a test started to notice that they were given up and to add what they
/// counted; `false` when one still runs a second later (in a call of the host that does not
/// return).
fn all_counted(probe: &ProbeTotals) -> bool {
    let end = Instant::now() + Duration::from_secs(1);
    while probe.running() > 0 {
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// The configuration of the isolates of the tests (and of the benchmarks), run `jobs` at a time,
/// and measured by `probe` if they are profiled.
fn test_config(
    settings: &runtime::StartupSettings,
    resources: Option<crate::resources::Plan>,
    jobs: usize,
    probe: Option<Arc<ProbeTotals>>,
) -> IsolateConfig {
    IsolateConfig {
        probe,
        shutdown_grace: settings.shutdown_grace,
        long_host_operation: settings.long_host_operation,
        parallel_tests: jobs > 1,
        stdout_buffering: settings.stdout_buffering,
        leak_check: true,
        settings: Arc::clone(&settings.table),
        log: settings.log.clone(),
        variable_dump: settings.variable_dump,
        extensions: runtime::extensions(),
        resources: resources.map(|p| Arc::new(p.disk()) as Arc<dyn puy_host::Resources>),
        ..Default::default()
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

/// The ending of the noun after the number `n`.
fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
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
        info.print_text("test");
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

    // An interruption leaves gaps before and after the only completed test.
    #[test]
    fn interruption_keeps_finished_reports_after_a_gap() {
        let mut reports = OrderedReports::new(3, false);
        let location = TestLocation {
            unit: "Interrupt_test".into(),
            file: "Interrupt_test.pas".into(),
            line: 1,
        };
        let report = TestReport::new(
            "Interrupt_test.Second".into(),
            location,
            Outcome::Ok,
            String::new(),
        );
        reports.record(1, report);
        assert!(reports.finished.is_empty());

        reports.flush_interrupted();
        assert_eq!(reports.finished.len(), 1);
        assert_eq!(reports.finished[0].name, "Interrupt_test.Second");
    }

    /// Runs two tests with a replaceable console so host calls can block inside a VM turn.
    #[cfg(not(target_os = "wasi"))]
    fn run_console_tests(
        jobs: usize,
        timeout: u64,
        make_console: impl Fn(CaptureConsole) -> Box<dyn puy_host::Console> + Send + Sync + 'static,
    ) -> (OrderedReports, RunEnd) {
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
        let module = VerifiedModule::new(Arc::new(module)).unwrap();
        let run = TestRun {
            seed: 1,
            timeout,
            snapshots: Arc::new(Mutex::new(Snapshots::new(false, &[]))),
            config,
            counted: None,
            make_host: Arc::new(move |reactor, capture| {
                let mut host = test_host(reactor, capture.clone());
                host.console = Some(make_console(capture));
                host
            }),
        };
        let queue = (0..2)
            .map(|index| TestWork {
                what: Work::Test {
                    module: module.clone(),
                    index,
                    skip_class: None,
                },
                position: index,
                console: CaptureConsole::default(),
            })
            .collect();
        let mut reports = OrderedReports::new(2, false);
        let end = run_tests(run, queue, jobs, &mut reports, &InterruptPort::default()).unwrap();
        (reports, end)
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
        let (reports, end) = run_console_tests(1, 1, move |capture| {
            Box::new(BlockedConsole {
                capture,
                release: Arc::clone(&release),
            })
        });
        assert!(end.abandoned);
        // What the first one ran is not in the coverage, which says so
        assert_eq!(reports.lost, 1);
        let blocked = &reports.finished[0];
        assert_eq!(blocked.outcome, Outcome::Error);
        assert!(blocked.elapsed >= Duration::from_millis(1100));
        assert_eq!(
            blocked.details,
            "error: the test did not finish within 1 second\n"
        );
        assert_eq!(blocked.stdout, b"first\n");
        let next = &reports.finished[1];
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
        let (reports, end) = run_console_tests(2, 15, move |capture| {
            Box::new(RendezvousConsole {
                capture,
                rendezvous: Arc::clone(&rendezvous),
            })
        });
        assert!(!end.abandoned);
        assert_eq!(reports.finished.len(), 2);
        for (report, output) in reports
            .finished
            .iter()
            .zip([b"first\n".as_slice(), b"second\n"])
        {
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
