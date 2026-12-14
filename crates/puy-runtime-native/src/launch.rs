//! Starting a program and reporting its end, shared by `puy` (`puy run`, `puy serve`) and the
//! runtime without the compiler (`puy-runtime`; `docs/design/build.md` 3.1, `docs/spec/build.md`
//! 1.2): the panic hook, the thread the program runs on, and the reports of the end
//! (`docs/spec/diagnostics.md` 10.3), in the text or the JSON form.

use std::io::Write;
use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage, json, render};
use puy_core::source::SourceMap;
use puy_core::vm::{
    ExceptionReport, ExitKind, HashSeed, IsolateConfig, ShutdownReport, leaks_json, render_leaks,
};

use crate::{RunResult, RuntimeInfoOutput, StartupSettings};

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
                eprintln!("{line}");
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

    /// An uncaught exception (`docs/spec/diagnostics.md` chapter 8).
    pub fn exception(&self, report: &ExceptionReport) {
        if self.json {
            eprintln!("{}", report.to_json());
        } else {
            self.write_text(report.render());
        }
    }

    /// An exception that left a `finally` block while `Halt` was unwinding
    /// (`docs/spec/exceptions.md` 7.1).
    pub fn halt_exception(&self, report: &ExceptionReport) {
        if self.json {
            eprintln!("{}", report.to_halt_json());
        } else {
            self.write_text(report.render_halt());
        }
    }

    /// The tasks that did not finish within the grace period (`docs/spec/tasks.md` 8.3).
    pub fn unfinished(&self, report: &ShutdownReport) {
        if self.json {
            eprintln!("{}", report.to_json());
        } else {
            self.write_text(report.render());
        }
    }

    /// The heap blocks left at the end (`docs/spec/diagnostics.md` 8.1).
    pub fn leaks(&self, leaks: &[(String, u64)]) {
        if self.json {
            eprintln!("{}", leaks_json(leaks));
        } else {
            self.write_text(render_leaks(leaks));
        }
    }

    /// The failure to flush the standard output at the end (`docs/spec/semantics.md` 7.2).
    pub fn stdout_error(&self, e: &puy_host::HostError) {
        let d = Diagnostic {
            code: None,
            severity: Severity::Error,
            message: format!("failed to write to stdout: {}", e.message),
            primary: None,
            secondary: Vec::new(),
            notes: Vec::new(),
            fixes: Vec::new(),
            stage: Stage::Driver,
        };
        self.standalone(&d, false);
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
        let msg = match info.payload().downcast_ref::<&str>() {
            Some(s) => (*s).to_string(),
            None => match info.payload().downcast_ref::<String>() {
                Some(s) => s.clone(),
                None => "panic".to_string(),
            },
        };
        let location = info
            .location()
            .map(|l| format!(" ({}:{})", l.file(), l.line()))
            .unwrap_or_default();
        let mut text = String::new();
        let _ = crate::write_fatal(
            &mut text,
            "F0001",
            &format!("internal error: {msg}{location}"),
        );
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(text.as_bytes());
        let _ = err.flush();
        std::process::exit(101);
    }));
}

/// Runs `f` on a thread with a large stack (the nesting limit of 256 against the Rust stack;
/// `docs/design/compiler-pipeline.md` 3.11), and returns its exit code (101 when the thread
/// cannot start or panics).
#[cfg(not(target_os = "wasi"))]
pub fn run_on_big_stack(f: impl FnOnce() -> u8 + Send + 'static) -> u8 {
    match std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(f)
    {
        Ok(h) => h.join().unwrap_or(101),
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
    let extensions = crate::extensions();
    // The set's fingerprint: FNV-1a 64 of the units' names and fingerprints, in the order of
    // registration
    let mut listed = String::new();
    for ext in extensions.iter() {
        listed.push_str(&format!("{}\n{:016x}\n", ext.unit, ext.fingerprint));
    }
    let mut w = json::JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.runtime-description/1");
    w.field_string("version", puy_core::VERSION);
    w.field_string("target", &puy_host::runtime_target());
    w.field_string("profile", puy_host::runtime_build());
    w.field_string(
        "fingerprint",
        &format!("{:016x}", puy_core::ext::fingerprint(&listed)),
    );
    w.field_array("extensions");
    for ext in extensions.iter() {
        w.begin_object();
        w.field_string("unit", ext.unit);
        w.field_string("fingerprint", &format!("{:016x}", ext.fingerprint));
        w.field_opt_string("crate", crate::extension_crate(ext.unit));
        w.field_bool("internal", extensions.is_internal(ext.unit));
        w.field_array("capabilities");
        for capability in ext.capabilities {
            w.string(capability);
        }
        w.end_array().end_field();
        w.field_string("declaration", ext.source);
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    w.finish()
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

/// Runs a decoded module and reports its end; the caller writes the line of the end of the
/// runtime information.
fn execute_module(
    module: Arc<Module>,
    argv: Vec<String>,
    reporter: &Reporter,
    settings: StartupSettings,
    mut info: Option<&mut RuntimeInfoOutput>,
) -> u8 {
    let config = IsolateConfig {
        shutdown_grace: settings.shutdown_grace,
        long_host_operation: settings.long_host_operation,
        stdout_buffering: settings.stdout_buffering,
        hash_seed: hash_seed_of(settings.random_seed),
        random_seed: settings.random_seed,
        settings: settings.table,
        extensions: crate::extensions(),
        // The runtime warnings are records of the log (`docs/spec/tasks.md` 10)
        log: settings.log,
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
    match crate::run_module(
        module,
        host,
        reactor,
        config,
        argv,
        install_shutdown,
        info.as_deref_mut(),
    ) {
        Ok(RunResult::Exit { program, last }) => {
            // Order of `docs/spec/units.md` 5.4: the program's uncaught exception, the exceptions
            // dropped during `Halt`, those of `<fini>`, the leak report, then the flush failure.
            if let ExitKind::UncaughtException(report) = &program.kind {
                reporter.exception(report);
            }
            for report in &program.halt_exceptions {
                reporter.halt_exception(report);
            }
            if let Some(report) = &program.unfinished {
                reporter.unfinished(report);
            }
            for report in &last.fini_exceptions {
                reporter.exception(report);
            }
            for report in &last.halt_exceptions {
                reporter.halt_exception(report);
            }
            if !last.leaks.is_empty() {
                reporter.leaks(&last.leaks);
            }
            if let Some(e) = program.stdout_error.as_ref().or(last.stdout_error.as_ref()) {
                reporter.stdout_error(e);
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
            let code = match e {
                puy_core::vm::IsolateError::HostFunction(_) => "F0005",
                puy_core::vm::IsolateError::InvalidModule(_) => "F0004",
                puy_core::vm::IsolateError::Extension(_) => "F0007",
                _ => "F0001",
            };
            reporter.fatal(code, &e.to_string());
            101
        }
    }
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
