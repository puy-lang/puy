//! Starting a program and reporting its end, shared by `puy` (`puy run`, `puy serve`) and the
//! runtime without the compiler (`puy-runtime`; `docs/design/build.md` 3.1, `docs/spec/build.md`
//! 1.2): the panic hook, the thread the program runs on, and the reports of the end
//! (`docs/spec/diagnostics.md` 10.3), in the text or the JSON form.

use std::io::Write;
use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage, json, render};
use puy_core::source::SourceMap;
use puy_core::vm::{EndReport, HashSeed, IsolateConfig, IsolateError, VerifiedModule, end_reports};

use crate::{Profiler, RunResult, RuntimeInfoOutput, StartupSettings, Tracer};

/// When to color the text written to standard error (`--color`; `docs/spec/diagnostics.md`
/// 10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorChoice {
    /// On a terminal, unless `NO_COLOR` is set.
    #[default]
    Auto,
    Always,
    Never,
}

/// How the diagnostics and the reports of the end are written: the form, and the colors of the
/// text form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reporter {
    /// The JSON form (`--format json`), one line each.
    pub json: bool,
    pub color: ColorChoice,
}

impl Reporter {
    /// Whether the text form is colored.
    pub fn colored(&self) -> bool {
        match self.color {
            ColorChoice::Never => false,
            ColorChoice::Always => true,
            ColorChoice::Auto => {
                std::env::var_os("NO_COLOR").is_none() && crate::stderr_is_terminal() && enable_vt()
            }
        }
    }

    /// `text` colored when the text form is colored ([`colorize`]).
    pub fn paint(&self, text: String) -> String {
        if self.colored() {
            colorize(&text)
        } else {
            text
        }
    }

    /// Write one JSON line to stderr without letting a write error change the exit code.
    pub fn write_json_line(mut line: String) {
        line.push('\n');
        let _ = std::io::stderr().lock().write_all(line.as_bytes());
    }

    /// Writes text of the text form to standard error, colored as the diagnostics are.
    pub fn write_text(&self, text: String) {
        if text.is_empty() {
            return;
        }
        let text = self.paint(text);
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(text.as_bytes());
        let _ = err.flush();
    }

    /// A diagnostic without a location (F0002, the fatal errors) on one line; `to_stdout` for
    /// the JSON of `puy check`.
    pub fn standalone(&self, d: &Diagnostic, to_stdout: bool) {
        let sources = SourceMap::new();
        if self.json {
            let line = json::diagnostics_json(std::slice::from_ref(d), &sources);
            if to_stdout {
                println!("{line}");
            } else {
                Self::write_json_line(line);
            }
        } else {
            self.write_text(format!("{}\n", render::render_diagnostic(d, &sources)));
        }
    }

    /// A fatal error (exit code 101).
    pub fn fatal(&self, code: &str, message: &str) {
        let d = Diagnostic::new(
            Code::parse(code).unwrap_or(Code::F(1)),
            Severity::Fatal,
            message,
            Stage::Driver,
        );
        self.standalone(&d, false);
    }

    /// A report of the end of a run (an uncaught exception, the leaks, …).
    pub fn end_report(&self, report: &EndReport<'_>) {
        if self.json {
            Self::write_json_line(report.to_json());
        } else {
            self.write_text(report.render());
        }
    }
}

#[cfg(windows)]
fn enable_vt() -> bool {
    // Enable virtual terminal processing on legacy Windows consoles (10.1). On failure, no color
    use std::os::windows::io::AsRawHandle;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    unsafe extern "system" {
        fn GetConsoleMode(handle: *mut std::ffi::c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: *mut std::ffi::c_void, mode: u32) -> i32;
    }
    let handle = std::io::stderr().as_raw_handle();
    let mut mode = 0u32;
    unsafe {
        if GetConsoleMode(handle, &mut mode) == 0 {
            return true; // Not a console (e.g. a pseudo-terminal): leave as is
        }
        SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

#[cfg(not(windows))]
fn enable_vt() -> bool {
    true
}

/// Applies color (the severity on the first line, `= fix:`, and so on).
pub fn colorize(text: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let colored = if let Some(rest) = body.strip_prefix("error") {
            format!("\x1b[1;31merror\x1b[0m{}", bold_message(rest))
        } else if let Some(rest) = body.strip_prefix("warning") {
            format!("\x1b[1;33mwarning\x1b[0m{}", bold_message(rest))
        } else if let Some(rest) = body.strip_prefix("fatal") {
            format!("\x1b[1;31mfatal\x1b[0m{}", bold_message(rest))
        } else if let Some(rest) = body.strip_prefix("note") {
            format!("\x1b[1;36mnote\x1b[0m{}", bold_message(rest))
        } else if let Some(idx) = arrow_at(body) {
            format!(
                "{}\x1b[1;34m{}\x1b[0m{}",
                &body[..idx],
                &body[idx..idx + 3],
                &body[idx + 3..]
            )
        } else if let Some(rest) = body.strip_prefix("help:") {
            format!("\x1b[1;36mhelp:\x1b[0m{rest}")
        } else {
            body.to_string()
        };
        out.push_str(&colored);
        if line.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// Where the `-->` or `:::` of a location line is, if `body` is one.
fn arrow_at(body: &str) -> Option<usize> {
    let trimmed = body.trim_start();
    if !trimmed.starts_with("--> ") && !trimmed.starts_with("::: ") {
        return None;
    }
    body.find("-->").or_else(|| body.find(":::"))
}

fn bold_message(rest: &str) -> String {
    // Bold the message in `[E0001]: message`
    match rest.find(": ") {
        Some(i) => format!("{}\x1b[1m{}\x1b[0m", &rest[..i + 2], &rest[i + 2..]),
        None => rest.to_string(),
    }
}

/// Installs the panic hook: prints `fatal[F0001]: internal error: ...` and exits with 101
/// (requirements §9.3, `docs/spec/diagnostics.md` 4.9).
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        crate::terminal::restore_at_exit();
        let mut text = String::new();
        let _ = crate::write_fatal(
            &mut text,
            "F0001",
            &puy_core::diagnostics::fatal::panic_message(info),
        );
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(text.as_bytes());
        let _ = err.flush();
        std::process::exit(101);
    }));
}

/// The size of the stack of a thread that compiles or runs a program: the nesting limit of 256
/// against the Rust stack (`docs/design/compiler-pipeline.md` 3.11).
pub const BIG_STACK: usize = 16 * 1024 * 1024;

/// Runs `f` on a thread with a large stack ([`BIG_STACK`]), and returns its exit code (101 when
/// the thread cannot start or panics).
#[cfg(not(target_os = "wasi"))]
pub fn run_on_big_stack(f: impl FnOnce() -> u8 + Send + 'static) -> u8 {
    match std::thread::Builder::new().stack_size(BIG_STACK).spawn(f) {
        Ok(h) => {
            // This thread only waits from here: its share of the memory in use is not to be
            // missing from what the program reads (`TMemory.Used`)
            puy_host::alloc::settle();
            h.join().unwrap_or(101)
        }
        Err(_) => 101,
    }
}

/// WASI has no threads: `f` runs on the main thread.
#[cfg(target_os = "wasi")]
pub fn run_on_big_stack(f: impl FnOnce() -> u8 + Send + 'static) -> u8 {
    f()
}

/// The description of this runtime that the payload-less `puy-runtime --describe` writes
/// (`docs/spec/build.md` 1.3), as one line of JSON: its version, its target, its Cargo profile
/// (`debug` when built with debug assertions, as `cargo build` without `--release` builds) and the
/// extensions it registers (each unit with its fingerprint, its extension crate, the capabilities
/// it declares, and its Pascal declaration), with the fingerprint of the whole set.
pub fn describe() -> String {
    puy_core::vm::runtime_description(
        &puy_host::runtime_target(),
        puy_host::runtime_build(),
        &crate::extensions(),
        crate::extension_crate,
    )
}

/// Runs the encoded module `bytes` with the program arguments `argv` (`ParamStr(0)` first) and
/// reports its end (`docs/spec/diagnostics.md` 10.3), with the runtime settings read at the
/// start. Returns the exit code.
pub fn execute(
    bytes: &[u8],
    argv: Vec<String>,
    reporter: &Reporter,
    settings: StartupSettings,
) -> u8 {
    match Module::decode(bytes, puy_core::VERSION) {
        Ok(module) => run_program(Arc::new(module), argv, reporter, settings),
        Err(e) => {
            reporter.fatal("F0004", &e.to_string());
            if let Some(mut info) = settings.runtime_info {
                info.write_exit();
            }
            101
        }
    }
}

/// [`execute`] with a decoded module.
pub fn run_program(
    module: Arc<Module>,
    argv: Vec<String>,
    reporter: &Reporter,
    mut settings: StartupSettings,
) -> u8 {
    let mut info = settings.runtime_info.take();
    let code = execute_module(module, argv, reporter, settings, info.as_mut());
    // The runtime information of the end comes after every report of the end
    if let Some(info) = &mut info {
        info.write_exit();
    }
    code
}

/// Reads the runtime settings of a run (`config` stands for `[runtime]`; `docs/spec/packages.md`
/// 2.2) from the environment, makes them the process's, and starts what they ask for (the
/// reaping of orphans). A setting that cannot be used is reported as F0006 and the runtime does
/// not start: `Err` with the exit code.
pub fn startup_settings(
    config: &crate::RuntimeConfig,
    run: &crate::SettingsFor,
    reporter: &Reporter,
) -> Result<StartupSettings, u8> {
    let mut settings = match crate::read_settings(
        |name| std::env::var_os(name),
        config,
        run,
        crate::stdout_is_terminal(),
    ) {
        Ok(settings) => settings,
        Err(message) => {
            reporter.fatal("F0006", &message);
            return Err(101);
        }
    };
    settings.install();
    // `PUY_REAP_ORPHANS=1` (`docs/design/process.md` 5.4). WASI has no child processes: the
    // value is only checked.
    #[cfg(not(target_os = "wasi"))]
    if settings.reap_orphans
        && let Err(e) = crate::set_reap_orphans(true)
    {
        let message = format!("internal error: cannot reap orphans: {}", e.message);
        reporter.fatal("F0001", &message);
        return Err(101);
    }
    Ok(settings)
}

/// The line after the report of an exception that has no values although they were asked for
/// (`docs/spec/exceptions.md` 7.3).
const NO_VARIABLES: &str = "note: the values of the variables are not available: \
     the program was not built with `puy build --debug --variable-dump`";

/// Runs a decoded module and reports its end; the caller writes the line of the end of the
/// runtime information.
fn execute_module(
    module: Arc<Module>,
    argv: Vec<String>,
    reporter: &Reporter,
    settings: StartupSettings,
    mut info: Option<&mut RuntimeInfoOutput>,
) -> u8 {
    // The values were asked for, but the module has nothing to find them with
    let missing_variables = settings.variable_dump && module.vars.is_none();
    let module = match VerifiedModule::new(module) {
        Ok(module) => module,
        Err(e) => {
            let e = IsolateError::InvalidModule(e);
            reporter.fatal(e.fatal_code(), &e.to_string());
            return 101;
        }
    };
    let profiler = match &settings.profile {
        None => None,
        Some(output) => match start_profiler(&module, reporter) {
            Ok(profiler) => Some((profiler, output)),
            Err(code) => return code,
        },
    };
    let tracer = settings
        .trace
        .as_ref()
        .map(|output| Tracer::start(&module, output, reporter));
    let config = IsolateConfig {
        probe: profiler
            .as_ref()
            .map(|(p, _)| p.probe())
            .or_else(|| tracer.as_ref().map(|t| t.probe())),
        shutdown_grace: settings.shutdown_grace,
        long_host_operation: settings.long_host_operation,
        stdout_buffering: settings.stdout_buffering,
        hash_seed: hash_seed_of(settings.random_seed),
        random_seed: settings.random_seed,
        settings: settings.table,
        extensions: crate::extensions(),
        // The runtime warnings are records of the log (`docs/spec/tasks.md` 10)
        log: settings.log,
        variable_dump: settings.variable_dump,
        resources: settings.resources,
        ..Default::default()
    };
    let reactor = match crate::Reactor::new() {
        Ok(reactor) => reactor,
        Err(e) => {
            reporter.fatal(
                "F0001",
                &format!("internal error: cannot create I/O reactor: {e}"),
            );
            return 101;
        }
    };
    let host = crate::host_set(Some(&reactor));
    // On WASI nothing in this function uses the information after the run.
    #[cfg(target_os = "wasi")]
    let run_info = info.take();
    #[cfg(not(target_os = "wasi"))]
    let run_info = info.as_deref_mut();
    match crate::run_verified(
        &module,
        host,
        reactor,
        config,
        argv,
        install_shutdown,
        run_info,
    ) {
        Ok(RunResult::Exit { program, last }) => {
            // Order of `docs/spec/units.md` 5.4
            let mut exceptions = false;
            for report in end_reports(&program, &last) {
                reporter.end_report(&report);
                exceptions |= matches!(
                    report,
                    EndReport::Exception(_) | EndReport::HaltException(_)
                );
            }
            // In the JSON form, the frames without `variables` tell it
            if missing_variables && exceptions && !reporter.json {
                reporter.write_text(format!("{NO_VARIABLES}\n"));
            }
            // The isolate of the program is gone, so that its probe is in the profile
            if let Some((profiler, output)) = profiler {
                profiler.finish(output, reporter);
            }
            if let Some(tracer) = tracer {
                tracer.finish(reporter);
            }
            // Interrupted by a signal: the process ends by it (`docs/design/process.md` 7.2)
            #[cfg(not(target_os = "wasi"))]
            if let Some(signal) = last
                .signal
                .or(program.signal)
                .or_else(crate::shutdown_signal)
            {
                // The process ends here: the runtime information of the end first
                if let Some(info) = info {
                    info.write_exit();
                }
                crate::exit_by_signal(signal);
            }
            last.exit_code()
        }
        Ok(RunResult::Fatal(e)) => {
            reporter.fatal("F0001", &e.text());
            101
        }
        Err(e) => {
            reporter.fatal(e.fatal_code(), &e.to_string());
            101
        }
    }
}

/// Starts the profiler of a run of `module`, or reports why it cannot be (`Err` with the exit
/// code).
pub fn start_profiler(module: &VerifiedModule, reporter: &Reporter) -> Result<Profiler, u8> {
    Profiler::start(module).map_err(|e| {
        let message = format!("internal error: cannot start the profiler: {e}");
        reporter.fatal("F0001", &message);
        101
    })
}

/// Installs the default end of the program (`docs/design/process.md` 7): an unwatched SIGINT /
/// SIGTERM interrupts the program of `iso`. Without it (the runtime could not start the
/// dispatcher of the signals), the signals keep the OS's default.
#[cfg(not(target_os = "wasi"))]
fn install_shutdown(iso: &puy_core::vm::Isolate) {
    let handle = iso.handle();
    let _ = crate::install_process_shutdown(move |signal| {
        handle.interrupt(signal);
        handle.shutdown_grace()
    });
}

/// WASI cannot take Ctrl+C (`docs/design/process.md` 11).
#[cfg(target_os = "wasi")]
fn install_shutdown(_iso: &puy_core::vm::Isolate) {}

/// The hash seed of the random seed `PUY_RANDOM_SEED` fixed (`docs/spec/equality.md` 7.1), or
/// the random source's.
fn hash_seed_of(random_seed: Option<u64>) -> HashSeed {
    match random_seed {
        Some(r) => HashSeed::Fixed(puy_core::vm::hash::seed_from_fixed_random_seed(r)),
        None => HashSeed::FromHost,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A fixed random seed `r` fixes the hash seed to `mix64(r xor $5BD1E9955BD1E995)` (values
    // worked out from the definition in `docs/spec/equality.md` 7.1 and 7.2), and its absence
    // leaves the seed to the random source.
    #[test]
    fn random_seed_fixes_the_hash_seed() {
        assert_eq!(hash_seed_of(None), HashSeed::FromHost);
        for (r, seed) in [
            (42i64, 0x4337_81C3_62D3_0A38),
            (0, 0x0982_60B4_E4EF_00EC),
            (-1, 0x75F8_F85D_5A26_6ABE),
        ] {
            assert_eq!(hash_seed_of(Some(r as u64)), HashSeed::Fixed(seed), "{r}");
        }
    }
}
