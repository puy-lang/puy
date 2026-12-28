//! `puy bench` (`docs/spec/test.md` 15): runs the benchmarks of the test units, compiled with the
//! tests in a release build, and reports the time each takes for one run of its code.
//!
//! A measurement runs the benchmark once in an isolate of its own with a number `N`
//! (`TBenchmark.N`), which the benchmark runs its code that many times; the timer of the runner
//! measures it (`TestRunner::bench_timer`). `N` grows from 1 until a measurement takes the time
//! asked (`--bench-time`), as Go's `testing.B` does; the benchmark is then measured that many
//! more times (`--count`) with that `N`.

#[cfg(not(target_os = "wasi"))]
mod native;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use puy_core::diagnostics::json::JsonWriter;
use puy_core::source::SourceProvider;
use puy_core::vm::{
    ExitStatus, HashSeed, Isolate, IsolateConfig, RunOutcome, VerifiedModule, hash,
};
use puy_host::{BenchTimer, HostError, HostErrorKind, TestRunner};

use super::{
    CaptureConsole, Fatal, Interrupted, MakeTestHost, Outcome, TestLocation, judge,
    skip_test_class, test_seed,
};
use crate::args::{BenchArgs, Format, Options};
use crate::runtime;

/// The largest `N` (Go's limit): a benchmark that does not run its code `N` times stops growing
/// it there.
const MAX_ITERATIONS: i64 = 1_000_000_000;

/// What the runs of the benchmarks share.
pub(super) struct Context<'a> {
    pub config: IsolateConfig,
    pub make_host: Arc<MakeTestHost>,
    /// The results of `--compare`, read before compiling.
    pub base: Option<Baseline>,
    /// `--profile`: measures the isolates of `config`.
    pub profile: Option<(runtime::Profiler, &'a runtime::ProfileOutput)>,
    /// `--trace`: traces them.
    pub tracer: Option<runtime::Tracer>,
}

/// The timer of a measurement, which `TBenchmark` starts and stops through the runner.
#[derive(Default)]
struct Timer {
    n: i64,
    /// Running: when it started, and the isolate's heap then.
    running: Option<(Instant, usize)>,
    elapsed: Duration,
    /// The most the heap held above what it held when the timer started.
    peak: usize,
}

/// The [`TestRunner`] of a benchmark's isolate.
struct BenchRunner(Arc<Mutex<Timer>>);

impl TestRunner for BenchRunner {
    fn snapshot(
        &mut self,
        _name: Option<&str>,
        _actual: &str,
        _file: &str,
        _line: u32,
    ) -> Result<Option<String>, HostError> {
        Err(HostError::new(
            HostErrorKind::Unsupported,
            "AssertSnapshot is available only in a test that `puy test` runs",
        ))
    }

    fn bench_iterations(&mut self) -> Option<i64> {
        Some(self.0.lock().unwrap_or_else(|e| e.into_inner()).n)
    }

    fn bench_timer_running(&mut self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
            .is_some()
    }

    fn bench_timer(&mut self, op: BenchTimer, used: usize, peak: usize) {
        let now = Instant::now();
        let mut t = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match op {
            BenchTimer::Start => {
                if t.running.is_none() {
                    t.running = Some((now, used));
                }
            }
            BenchTimer::Stop => {
                if let Some((start, base)) = t.running.take() {
                    t.elapsed += now - start;
                    t.peak = t.peak.max(peak.saturating_sub(base));
                }
            }
            BenchTimer::Reset => {
                t.elapsed = Duration::ZERO;
                t.peak = 0;
                if t.running.is_some() {
                    t.running = Some((now, used));
                }
            }
        }
    }
}

/// The result of a benchmark.
struct BenchReport {
    name: String,
    location: TestLocation,
    outcome: Outcome,
    /// SKIP: the reason; FAIL / ERROR: the lines that explain it.
    details: String,
    measured: Option<Measured>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// The measurements of a benchmark that ran.
struct Measured {
    n: i64,
    /// The time of one run of the code (nanoseconds), of each measurement.
    samples: Vec<f64>,
    /// The most the heap held over a measurement, in bytes.
    peak: usize,
}

impl Measured {
    fn sorted(&self) -> Vec<f64> {
        let mut s = self.samples.clone();
        s.sort_by(f64::total_cmp);
        s
    }

    fn median(&self) -> f64 {
        let s = self.sorted();
        let k = s.len() / 2;
        if s.len() % 2 == 1 {
            s[k]
        } else {
            (s[k - 1] + s[k]) / 2.0
        }
    }

    fn min(&self) -> f64 {
        self.sorted()[0]
    }

    fn max(&self) -> f64 {
        *self
            .sorted()
            .last()
            .expect("a benchmark is measured once at least")
    }
}

/// A measurement that ended other than by returning: the benchmark failed.
struct Failed {
    outcome: Outcome,
    details: String,
}

/// How one measurement ended.
enum Run {
    Done { elapsed: Duration, peak: usize },
    Failed(Failed),
}

/// The name of the build of the run (`docs/spec/test.md` 15.3).
fn build_name(b: &BenchArgs) -> &'static str {
    if b.debug { "debug" } else { "release" }
}

/// Runs the chosen benchmarks (positions in the test table) and reports them. Returns the exit
/// code.
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    module: &VerifiedModule,
    chosen: &[usize],
    filtered_out: usize,
    args: &BenchArgs,
    seed: i64,
    diagnostics: Option<&str>,
    cx: Context<'_>,
    opts: &Options,
) -> u8 {
    let base = cx.base;
    let text = opts.format == Format::Text;
    let start = Instant::now();
    let mut config = cx.config;
    // The leaks of a benchmark are not judged: the tests do that
    config.leak_check = false;
    let benchmarks = Benchmarks {
        module: module.clone(),
        seed,
        config,
        make_host: cx.make_host,
        skip_class: skip_test_class(module.module()),
        format: opts.format,
    };
    let mut reports = Vec::new();
    let interrupted = measure_benchmarks(benchmarks, chosen, args, |report| {
        if text {
            print_line(&report);
        }
        reports.push(report);
    })
    .unwrap_or_else(|fatal| fatal.exit(opts));
    let duration = start.elapsed();
    let comparison = base.as_ref().map(|b| b.compare(&reports, args));
    // Times of different builds compared (requirements §9.5): JSON has it in `compare`
    if text && let Some(w) = comparison.as_ref().and_then(|c| c.warning.as_ref()) {
        eprintln!("warning: {w}");
    }
    match opts.format {
        Format::Text => {
            print_details(&reports);
            print_summary(&reports, filtered_out);
            if let Some(info) = &interrupted {
                info.print_text("benchmark");
            }
            if let Some(c) = &comparison {
                print_comparison(c);
            }
        }
        Format::Json => print_json(
            &reports,
            filtered_out,
            args,
            duration,
            comparison.as_ref(),
            diagnostics,
            interrupted.as_ref(),
        ),
    }
    if let Some((profiler, output)) = cx.profile {
        profiler.finish(output, &crate::output::reporter(opts));
    }
    if let Some(tracer) = cx.tracer {
        tracer.finish(&crate::output::reporter(opts));
    }
    #[cfg(not(target_os = "wasi"))]
    if let Some(info) = &interrupted {
        runtime::exit_by_signal(info.signal);
    }
    u8::from(reports.iter().any(|r| r.outcome.failed()))
}

#[cfg(not(target_os = "wasi"))]
use native::measure_benchmarks;

#[cfg(target_os = "wasi")]
fn measure_benchmarks(
    benchmarks: Benchmarks,
    chosen: &[usize],
    args: &BenchArgs,
    mut record: impl FnMut(BenchReport),
) -> Result<Option<Interrupted>, Fatal> {
    benchmarks.print_running(chosen.len(), args);
    for &index in chosen {
        let report = benchmarks
            .measure_one(index, args, |_| true)?
            .expect("WASI benchmarks are not interrupted");
        record(report);
    }
    Ok(None)
}

/// The report when there is nothing to run: no test unit (`json` the compilation's diagnostics
/// in JSON, when it failed). Returns the exit code.
pub(super) fn report_none(args: &BenchArgs, json: Option<&str>, opts: &Options) -> u8 {
    match opts.format {
        Format::Text => {
            print_running(0, args);
            print_summary(&[], 0);
        }
        Format::Json => print_json(&[], 0, args, Duration::ZERO, None, json, None),
    }
    0
}

struct Benchmarks {
    module: VerifiedModule,
    seed: i64,
    config: IsolateConfig,
    make_host: Arc<MakeTestHost>,
    skip_class: Option<u32>,
    format: Format,
}

impl Benchmarks {
    fn print_running(&self, count: usize, args: &BenchArgs) {
        if self.format == Format::Text {
            print_running(count, args);
        }
    }

    fn measure_one(
        &self,
        index: usize,
        args: &BenchArgs,
        begin: impl Fn(&Isolate) -> bool,
    ) -> Result<Option<BenchReport>, Fatal> {
        let module = self.module.module();
        let entry = &module.tests[index];
        let mut report = BenchReport {
            name: entry.name.clone(),
            location: TestLocation::new(module, entry),
            outcome: Outcome::Skip,
            details: String::new(),
            measured: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        if let Some(reason) = &entry.skip {
            report.details = reason.clone();
            return Ok(Some(report));
        }
        let bench = Bench {
            module: &self.module,
            index,
            seed: test_seed(self.seed, &entry.name),
            config: &self.config,
            make_host: &self.make_host,
            skip_class: self.skip_class,
            format: self.format,
        };
        let Some((result, console)) = bench.measure(args, &begin)? else {
            return Ok(None);
        };
        let mut stdout = console.stdout.lock().unwrap_or_else(|e| e.into_inner());
        report.stdout = std::mem::take(&mut *stdout);
        let mut stderr = console.stderr.lock().unwrap_or_else(|e| e.into_inner());
        report.stderr = std::mem::take(&mut stderr.full);
        match result {
            Ok(m) => {
                report.outcome = Outcome::Ok;
                report.measured = Some(m);
            }
            Err(f) => {
                report.outcome = f.outcome;
                report.details = f.details;
            }
        }
        Ok(Some(report))
    }
}

/// One benchmark to measure.
struct Bench<'a> {
    module: &'a VerifiedModule,
    index: usize,
    seed: u64,
    config: &'a IsolateConfig,
    make_host: &'a Arc<MakeTestHost>,
    skip_class: Option<u32>,
    format: Format,
}

impl Bench<'_> {
    /// Grows `N` until a measurement takes `--bench-time`, then measures `--count` times with it
    /// (`docs/spec/test.md` 15.2). Gives the console of the last measurement.
    #[allow(clippy::type_complexity)]
    fn measure(
        &self,
        args: &BenchArgs,
        begin: &impl Fn(&Isolate) -> bool,
    ) -> Result<Option<(Result<Measured, Failed>, CaptureConsole)>, Fatal> {
        let goal = args.time.as_nanos().max(1);
        let mut n: i64 = 1;
        loop {
            let Some((run, console)) = self.run_once(n, begin)? else {
                return Ok(None);
            };
            let elapsed = match run {
                Run::Done { elapsed, .. } => elapsed,
                Run::Failed(f) => return Ok(Some((Err(f), console))),
            };
            let ns = elapsed.as_nanos();
            if ns >= goal || n >= MAX_ITERATIONS {
                break;
            }
            n = next_iterations(n, ns, goal);
        }
        let mut samples = Vec::new();
        let mut peak = 0;
        let mut last = CaptureConsole::new(self.format);
        for _ in 0..args.count {
            let Some((run, console)) = self.run_once(n, begin)? else {
                return Ok(None);
            };
            last = console;
            match run {
                Run::Done { elapsed, peak: p } => {
                    samples.push(elapsed.as_nanos() as f64 / n as f64);
                    peak = peak.max(p);
                }
                Run::Failed(f) => return Ok(Some((Err(f), last))),
            }
        }
        Ok(Some((Ok(Measured { n, samples, peak }), last)))
    }

    /// Runs the benchmark once in an isolate of its own with `N` = `n`.
    fn run_once(
        &self,
        n: i64,
        begin: &impl Fn(&Isolate) -> bool,
    ) -> Result<Option<(Run, CaptureConsole)>, Fatal> {
        let console = CaptureConsole::new(self.format);
        let reactor = runtime::Reactor::new().map_err(|e| {
            Fatal::Vm(puy_core::vm::VmError::internal(format!(
                "cannot create I/O reactor: {e}"
            )))
        })?;
        let mut host = (self.make_host)(&reactor, console.clone());
        let timer = Arc::new(Mutex::new(Timer {
            n,
            ..Timer::default()
        }));
        host.test = Some(Box::new(BenchRunner(Arc::clone(&timer))));
        let config = IsolateConfig {
            hash_seed: HashSeed::Fixed(hash::seed_from_fixed_random_seed(self.seed)),
            random_seed: Some(self.seed),
            ..self.config.clone()
        };
        let budget = config.budget_default;
        let mut iso = Isolate::from_verified(self.module, host, config).map_err(Fatal::Isolate)?;
        iso.start_test(self.index, vec![String::new()])
            .map_err(Fatal::Isolate)?;
        let waiter = runtime::Waiter::new(&iso, reactor);
        if !begin(&iso) {
            return Ok(None);
        }
        let mut program: Option<ExitStatus> = None;
        let last = loop {
            match iso.run(budget) {
                RunOutcome::Finished(st) if program.is_none() => {
                    program = Some(st);
                    iso.finish();
                }
                RunOutcome::Finished(st) => break st,
                RunOutcome::BudgetExhausted => {}
                RunOutcome::Waiting => waiter.wait(&mut iso, None).map_err(Fatal::Vm)?,
                RunOutcome::Fatal(e) => return Err(Fatal::Vm(e)),
            }
        };
        drop(iso);
        let (outcome, details) = judge(program.as_ref(), Some(&last), 0, self.skip_class);
        if outcome != Outcome::Ok {
            return Ok(Some((Run::Failed(Failed { outcome, details }), console)));
        }
        let t = timer.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Some((
            Run::Done {
                elapsed: t.elapsed,
                peak: t.peak,
            },
            console,
        )))
    }
}

/// The `N` after a measurement of `n` that took `ns` nanoseconds short of `goal`: what would take
/// `goal` at the same speed, and a fifth more, but no more than 100 times `n` and at least one
/// more than `n` (`docs/spec/test.md` 15.2; the rule of Go's `testing.B`).
fn next_iterations(n: i64, ns: u128, goal: u128) -> i64 {
    let predicted = goal.saturating_mul(n as u128) / ns.max(1);
    let predicted = predicted.saturating_add(predicted / 5);
    let capped = predicted.min(n as u128 * 100).max(n as u128 + 1);
    capped.min(MAX_ITERATIONS as u128) as i64
}

/// A time in nanoseconds in the unit that suits `scale` (a time of the same benchmark): the value
/// and the unit (`docs/spec/test.md` 15.3).
fn time_unit(scale: f64) -> (f64, &'static str) {
    if scale < 1e3 {
        (1.0, "ns")
    } else if scale < 1e6 {
        (1e3, "us")
    } else if scale < 1e9 {
        (1e6, "ms")
    } else {
        (1e9, "s")
    }
}

/// `1.50 KiB`: a number of bytes in the largest binary unit under it.
fn bytes_text(n: usize) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    format!("{v:.2} {}", UNITS[unit])
}

fn print_running(count: usize, args: &BenchArgs) {
    println!(
        "running {count} benchmark{} ({} build)",
        if count == 1 { "" } else { "s" },
        build_name(args)
    );
}

/// The measurement of a benchmark: `25.31 ns/op (min 24.90, max 26.02; 39612000 ops x 5; peak
/// 0 B)`.
fn measured_text(m: &Measured) -> String {
    let median = m.median();
    let (div, unit) = time_unit(median);
    format!(
        "{:.2} {unit}/op (min {:.2}, max {:.2}; {} ops x {}; peak {})",
        median / div,
        m.min() / div,
        m.max() / div,
        m.n,
        m.samples.len(),
        bytes_text(m.peak)
    )
}

fn print_line(r: &BenchReport) {
    match (&r.measured, r.outcome) {
        (Some(m), _) => println!("bench {}: {}", r.name, measured_text(m)),
        (None, Outcome::Skip) if r.details.is_empty() => println!("skip  {}", r.name),
        (None, Outcome::Skip) => println!("skip  {}: {}", r.name, r.details),
        (None, o) => println!("{} {}", o.word(), r.name),
    }
}

/// The details of the benchmarks that failed, in the order they ran.
fn print_details(reports: &[BenchReport]) {
    for r in reports.iter().filter(|r| r.outcome.failed()) {
        println!();
        println!("---- {} ----", r.name);
        print!("{}", r.details);
        for (label, bytes) in [("stdout", &r.stdout), ("stderr", &r.stderr)] {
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

#[derive(Default)]
struct Counts {
    measured: usize,
    failed: usize,
    errors: usize,
    skipped: usize,
}

impl Counts {
    fn of(reports: &[BenchReport]) -> Self {
        let mut c = Self::default();
        for r in reports {
            match r.outcome {
                Outcome::Ok => c.measured += 1,
                Outcome::Fail => c.failed += 1,
                Outcome::Error => c.errors += 1,
                Outcome::Skip => c.skipped += 1,
            }
        }
        c
    }
}

fn print_summary(reports: &[BenchReport], filtered_out: usize) {
    let c = Counts::of(reports);
    println!();
    println!(
        "bench result: {}. {} measured; {} failed; {} errors; {} skipped; {filtered_out} filtered out",
        if c.failed + c.errors > 0 {
            "FAILED"
        } else {
            "ok"
        },
        c.measured,
        c.failed,
        c.errors,
        c.skipped
    );
}

/// The results of a run of `puy bench --format json` read back (`--compare`).
pub(super) struct Baseline {
    path: String,
    build: String,
    /// The median time of one run of the code (ns) of each benchmark measured.
    medians: Vec<(String, f64)>,
}

/// A run compared with a [`Baseline`] (`docs/spec/test.md` 15.5).
struct Comparison {
    path: String,
    build: String,
    warning: Option<String>,
    /// Each benchmark measured now: its median, and the baseline's (`None`: not in it).
    rows: Vec<(String, f64, Option<f64>)>,
}

impl Baseline {
    /// Reads the file of `--compare`: F0002 when it cannot be read, a usage error when it is not
    /// a report of `puy bench` (exit code 2 for both).
    pub(super) fn read(path: &str, opts: &Options) -> Result<Self, u8> {
        let bytes = match runtime::FileSourceProvider.read(path) {
            Ok(b) => b,
            Err(e) => return Err(super::cannot_read(path, &e, opts)),
        };
        let parsed = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|t| crate::json::parse(t.trim()).ok())
            .and_then(|j| Self::from_json(path, &j));
        parsed.ok_or_else(|| {
            eprintln!(
                "{}",
                crate::args::usage_text(
                    Some("bench"),
                    &format!(
                        "`{path}` is not a report of `puy bench --format json` (`puy.bench/1`)"
                    )
                )
            );
            2
        })
    }

    fn from_json(path: &str, j: &crate::json::Json) -> Option<Self> {
        use crate::json::Json;
        if j.get("schema")?.as_str()? != "puy.bench/1" {
            return None;
        }
        let build = j.get("build")?.as_str()?.to_string();
        let Json::Array(items) = j.get("benchmarks")? else {
            return None;
        };
        let mut medians = Vec::new();
        for b in items {
            let name = b.get("name")?.as_str()?.to_string();
            if let Some(Json::Number(n)) = b.get("median_ns") {
                medians.push((name, n.parse().ok()?));
            }
        }
        Some(Self {
            path: path.to_string(),
            build,
            medians,
        })
    }

    fn compare(&self, reports: &[BenchReport], args: &BenchArgs) -> Comparison {
        let build = build_name(args);
        let warning = (self.build != build).then(|| {
            format!(
                "`{}` was measured with a {} build and this run with a {build} build; their times are not comparable",
                self.path, self.build
            )
        });
        let rows = reports
            .iter()
            .filter_map(|r| {
                let m = r.measured.as_ref()?;
                let base = self
                    .medians
                    .iter()
                    .find(|(n, _)| *n == r.name)
                    .map(|(_, v)| *v);
                Some((r.name.clone(), m.median(), base))
            })
            .collect();
        Comparison {
            path: self.path.clone(),
            build: self.build.clone(),
            warning,
            rows,
        }
    }
}

fn print_comparison(c: &Comparison) {
    println!();
    println!("compared with `{}` ({} build):", c.path, c.build);
    for (name, now, base) in &c.rows {
        match base {
            // A ratio to a baseline that measured nothing has no meaning
            Some(b) if *b <= 0.0 => {
                let (div, unit) = time_unit(*now);
                println!("  {name}: {:.2} {unit}/op, was 0 {unit}/op", now / div);
            }
            Some(b) => {
                let (div, unit) = time_unit(b.max(*now));
                println!(
                    "  {name}: {:.2} {unit}/op, was {:.2} {unit}/op ({:.2}x)",
                    now / div,
                    b / div,
                    now / b
                );
            }
            None => println!("  {name}: not in `{}`", c.path),
        }
    }
}

fn print_json(
    reports: &[BenchReport],
    filtered_out: usize,
    args: &BenchArgs,
    duration: Duration,
    comparison: Option<&Comparison>,
    diagnostics: Option<&str>,
    interrupted: Option<&Interrupted>,
) {
    let c = Counts::of(reports);
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.bench/1");
    w.field_string("build", build_name(args));
    w.field_number("bench_time_ms", args.time.as_millis());
    w.field_number("count", args.count);
    w.field_number("duration_ms", duration.as_millis());
    w.field_object("summary")
        .field_number("measured", c.measured)
        .field_number("failed", c.failed)
        .field_number("errors", c.errors)
        .field_number("skipped", c.skipped)
        .field_number("filtered_out", filtered_out)
        .end_object()
        .end_field();
    w.field_array("benchmarks");
    for r in reports {
        w.begin_object();
        w.field_string("name", &r.name);
        w.field_string("file", &r.location.file);
        w.field_number("line", r.location.line);
        w.field_string(
            "result",
            match r.outcome {
                Outcome::Ok => "ok",
                Outcome::Fail => "fail",
                Outcome::Error => "error",
                Outcome::Skip => "skip",
            },
        );
        if let Some(m) = &r.measured {
            w.field_number("n", m.n);
            w.field_raw("median_ns", &format!("{:.3}", m.median()));
            w.field_raw("min_ns", &format!("{:.3}", m.min()));
            w.field_raw("max_ns", &format!("{:.3}", m.max()));
            w.field_number("peak_bytes", m.peak);
        }
        let message = r.details.trim_end_matches('\n');
        if !message.is_empty() {
            w.field_string("message", message);
        }
        if r.outcome != Outcome::Skip {
            w.field_string("stdout", &String::from_utf8_lossy(&r.stdout));
            w.field_string("stderr", &String::from_utf8_lossy(&r.stderr));
        }
        w.end_object();
    }
    w.end_array().end_field();
    if let Some(info) = interrupted {
        info.write_json(&mut w);
    }
    if let Some(c) = comparison {
        w.field_object("compare");
        w.field_string("file", &c.path);
        w.field_string("build", &c.build);
        if let Some(warning) = &c.warning {
            w.field_string("warning", warning);
        }
        w.field_array("benchmarks");
        for (name, now, base) in &c.rows {
            w.begin_object();
            w.field_string("name", name);
            w.field_raw("median_ns", &format!("{now:.3}"));
            match base {
                Some(b) => {
                    w.field_raw("base_median_ns", &format!("{b:.3}"));
                    // A ratio to a baseline that measured nothing has no meaning
                    if *b > 0.0 {
                        w.field_raw("ratio", &format!("{:.4}", now / b));
                    } else {
                        w.field_null("ratio");
                    }
                }
                None => {
                    w.field_null("base_median_ns");
                    w.field_null("ratio");
                }
            }
            w.end_object();
        }
        w.end_array().end_field();
        w.end_object().end_field();
    }
    if let Some(d) = diagnostics {
        w.field_raw("diagnostics", d);
    }
    w.end_object();
    println!("{}", w.finish());
}

#[cfg(test)]
mod tests {
    use super::*;

    // `N` grows toward the goal by the measured speed and a fifth more, within 100 times and at
    // least one more (Go's rule), and stops at the limit.
    #[test]
    fn iterations_grow_toward_the_goal() {
        let goal = 1_000_000_000;
        for (idx, (n, ns, want)) in [
            (1, 1_000, 100),
            (100, 100_000, 10_000),
            (10_000, 100_000_000, 120_000),
            (5, 2_000_000_000, 6),
            (1, 0, 100),
            (100_000_000, 1, MAX_ITERATIONS),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(next_iterations(n, ns, goal), want, "{idx}");
        }
    }

    // A time is shown in the unit that keeps its whole part under 1000; bytes in binary units.
    #[test]
    fn units_of_times_and_bytes() {
        assert_eq!(time_unit(999.0), (1.0, "ns"));
        assert_eq!(time_unit(1_500.0), (1e3, "us"));
        assert_eq!(time_unit(2.5e6), (1e6, "ms"));
        assert_eq!(time_unit(3e9), (1e9, "s"));
        assert_eq!(bytes_text(0), "0 B");
        assert_eq!(bytes_text(1023), "1023 B");
        assert_eq!(bytes_text(1536), "1.50 KiB");
        assert_eq!(bytes_text(3 * 1024 * 1024), "3.00 MiB");
    }
}
