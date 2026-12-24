//! `puy-runtime`: the runtime without the compiler (`docs/spec/build.md` 1). It reads, verifies
//! and runs a `.puyc`; the start of the program and the reports of its end are those of
//! `puy run` (`puy_runtime_native::launch`). The executable is [`main_with`] with no extension
//! crates; a custom runtime calls it with the application's (`docs/spec/build.md` 6).
//!
//! With a program attached (`docs/spec/build.md` 2.5) it runs it, and every argument is the
//! program's. Without a program attached, it answers the internal interface `puy` uses
//! (`docs/spec/build.md` 1.3): `--describe` and `run <file.puyc> [-- <arguments>...]`, unless
//! `puy-stub` unpacked it from a compressed executable and named that file in `PUY_PAYLOAD_FROM`
//! (`docs/spec/build.md` 7.3): then it runs the program attached to that file.

use std::borrow::Cow;
use std::ffi::OsString;
use std::process::ExitCode;
use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_runtime_native as runtime;
use runtime::launch::Reporter;

/// The allocator the executable installs (`#[global_allocator]`): it counts the bytes in use.
pub use runtime::CountingAlloc;
/// An extension crate of a custom runtime.
pub use runtime::NativeCrate;

const USAGE: &str =
    "usage: puy-runtime run <file.puyc> [-- <arguments>...]\n       puy-runtime --describe\n";

/// The runtime with the extensions of `crates` after the standard library's: what its `main`
/// does.
pub fn main_with(crates: Vec<NativeCrate>) -> ExitCode {
    if let Err(message) = runtime::install_extensions(crates) {
        eprintln!("error: {message}");
        return ExitCode::from(101);
    }
    runtime::launch::install_panic_hook();
    let mut args: Vec<OsString> = std::env::args_os().collect();
    let argv0 = if args.is_empty() {
        OsString::new()
    } else {
        args.remove(0)
    };
    let attached = match attached() {
        Ok(None) => from_outer(),
        other => other,
    };
    let code = runtime::launch::run_on_big_stack(move || match attached {
        Ok(Some(puyc)) => {
            // The executable alone starts the same program again
            runtime::set_self_arguments(Vec::new());
            // Every argument is the program's (`docs/spec/build.md` 1.5)
            let argv = std::iter::once(argv0)
                .chain(args)
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            run_module(&puyc, argv, &Reporter::default())
        }
        Ok(None) => dispatch(args),
        Err(message) => {
            Reporter::default().fatal("F0004", &message);
            101
        }
    });
    ExitCode::from(code)
}

/// The program attached to this executable (`docs/spec/build.md` 2.5, 3.2, 4.4), or the F0004
/// message of why it cannot be read: on Windows the section `.puy` and on macOS the section
/// `__PUY,__payload` the loader mapped with the image, elsewhere the `.puyc` before the footer at
/// the end of the file.
fn attached() -> Result<Option<Cow<'static, [u8]>>, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot read the program attached to this executable: {e}"));
    let cannot = |why: &str| match &exe {
        Ok(exe) => format!(
            "cannot read the program attached to `{}`: {why}",
            exe.display()
        ),
        Err(message) => message.clone(),
    };
    #[cfg(windows)]
    {
        runtime::payload::pe::attached_in_this_image()
            .map(|p| p.map(Cow::Borrowed))
            .map_err(cannot)
    }
    #[cfg(target_os = "macos")]
    {
        runtime::payload::macho::attached_in_this_image()
            .map(|p| p.map(Cow::Borrowed))
            .map_err(cannot)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let exe = exe.clone()?;
        // `/proc/self/exe` opens the running file even when its path is gone (a runtime that
        // `puy-stub` runs from memory, an executable renamed while it runs)
        let mut file = std::fs::File::open("/proc/self/exe")
            .or_else(|_| std::fs::File::open(&exe))
            .map_err(|e| cannot(puy_host::HostError::from_io(&e).fixed_text()))?;
        runtime::payload::read_attached(&mut file)
            .map(|p| p.map(Cow::Owned))
            .map_err(|why| cannot(&why))
    }
}

/// The program of the compressed executable that unpacked this runtime, when `PUY_PAYLOAD_FROM`
/// names it (`docs/spec/build.md` 7.3), or the F0004 message of why it cannot be read. The
/// variable is removed from the environment, so that neither the program nor its children see it,
/// and the compressed executable becomes the one `GetExecutablePath` reports. `Ok(None)` without
/// the variable.
fn from_outer() -> Result<Option<Cow<'static, [u8]>>, String> {
    use runtime::payload::{self, bundle};
    let Some(value) = std::env::var_os(bundle::PAYLOAD_FROM) else {
        return Ok(None);
    };
    // SAFETY: the runtime has started no other thread yet (the program runs on the thread
    // `run_on_big_stack` starts after this), so nothing reads the environment meanwhile.
    unsafe { std::env::remove_var(bundle::PAYLOAD_FROM) };
    let value = value.to_string_lossy();
    let Some((fd, outer)) = bundle::parse_payload_from(&value) else {
        return Err(format!(
            "invalid value of `{}`: `{value}`",
            bundle::PAYLOAD_FROM
        ));
    };
    let cannot = |why: &str| format!("cannot read the program attached to `{outer}`: {why}");
    let mut file = match fd {
        Some(fd) => outer_descriptor(fd).map_err(|why| cannot(&why))?,
        None => std::fs::File::open(outer)
            .map_err(|e| cannot(puy_host::HostError::from_io(&e).fixed_text()))?,
    };
    let (start, len) = payload::locate_attached(&mut file)
        .map_err(|why| cannot(&why))?
        .ok_or_else(|| cannot("it has no program attached"))?;
    let head = payload::read_range(&mut file, start, len.min(bundle::HEADER_LEN as u64))
        .map_err(|why| cannot(&why))?;
    let header = bundle::parse(&head, len).map_err(cannot)?;
    let puyc = payload::read_range(&mut file, start + header.puyc.0, header.puyc.1)
        .map_err(|why| cannot(&why))?;
    runtime::set_outer_executable(outer.into());
    Ok(Some(Cow::Owned(puyc)))
}

/// The compressed executable open as the file descriptor `fd`, which `puy-stub` left open for
/// this runtime on Linux; it is closed when the file is dropped.
#[cfg(unix)]
fn outer_descriptor(fd: i32) -> Result<std::fs::File, String> {
    use std::os::fd::FromRawFd;
    // SAFETY: `fcntl` with `F_GETFD` only asks whether `fd` is an open descriptor; once it is,
    // the descriptor is owned by nothing else in this process (`puy-stub` opened it for the
    // runtime and the runtime has not used it), so the file takes it over and closes it.
    unsafe {
        if libc::fcntl(fd, libc::F_GETFD) == -1 {
            return Err("its file descriptor is not open".to_string());
        }
        Ok(std::fs::File::from_raw_fd(fd))
    }
}

/// Windows passes the path, not a descriptor.
#[cfg(not(unix))]
fn outer_descriptor(_fd: i32) -> Result<std::fs::File, String> {
    Err("its file descriptor is not open".to_string())
}

/// The interface of the runtime without a program attached (`docs/spec/build.md` 1.3).
fn dispatch(args: Vec<OsString>) -> u8 {
    match args.first().map(|a| a.to_str()) {
        None => {
            eprint!("{USAGE}");
            eprintln!("note: this is the runtime `puy build` makes executables from");
            2
        }
        Some(Some("--describe")) if args.len() == 1 => {
            println!("{}", runtime::launch::describe());
            0
        }
        Some(Some("run")) => match program_args(&args[1..]) {
            Some((file, program)) => {
                // `run`, the module made absolute and `--` start the same program again
                runtime::set_self_arguments(runtime::run_self_arguments(&[], &file));
                run(file, program)
            }
            None => usage_error(),
        },
        _ => usage_error(),
    }
}

fn usage_error() -> u8 {
    eprint!("{USAGE}");
    2
}

/// The file and the program's arguments of `run <file.puyc> [-- <arguments>...]`.
fn program_args(args: &[OsString]) -> Option<(String, Vec<String>)> {
    let (file, rest) = args.split_first()?;
    let file = file.to_str()?.to_string();
    let program = match rest.split_first() {
        None => Vec::new(),
        Some((dash, program)) if dash == "--" => program
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect(),
        Some(_) => return None,
    };
    Some((file, program))
}

/// Runs the `.puyc` at `path` with the program's arguments (`ParamStr(0)` is `path`).
fn run(path: String, args: Vec<String>) -> u8 {
    let reporter = Reporter::default();
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            // Like `puy run` of a file it cannot read: an error with exit code 2
            // (`docs/spec/diagnostics.md` 4.9)
            let message = format!(
                "cannot read `{path}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            );
            let d = Diagnostic::new(Code::F(2), Severity::Error, message, Stage::Driver);
            reporter.standalone(&d, false);
            return 2;
        }
    };
    let argv = std::iter::once(path).chain(args).collect();
    run_module(&bytes, argv, &reporter)
}

/// Runs the `.puyc` `bytes` with `argv` (`ParamStr(0)` first): the runtime settings it carries
/// stand where `[runtime]` stands, below the environment variables (`docs/spec/build.md` 1.4).
fn run_module(bytes: &[u8], argv: Vec<String>, reporter: &Reporter) -> u8 {
    let module = match Module::decode(bytes, puy_core::VERSION) {
        Ok(module) => module,
        Err(e) => {
            reporter.fatal("F0004", &e.to_string());
            return 101;
        }
    };
    let config = match module
        .build
        .as_ref()
        .map(|b| runtime::config_of_module(&b.settings))
    {
        None => runtime::RuntimeConfig::new(),
        Some(Ok(config)) => config,
        Some(Err(message)) => {
            reporter.fatal("F0006", &message);
            return 101;
        }
    };
    let program = runtime::SettingsFor::Program {
        stdout_buffering: None,
        line_by_default: false,
        log: runtime::LogArgs::default(),
        runtime_info: runtime::RuntimeInfoArg::Read(None),
        variable_dump: runtime::VariableDumpArg::Read(false),
        profile: Some(runtime::ProfileArgs::default()),
    };
    let settings = match runtime::launch::startup_settings(&config, &program, reporter) {
        Ok(settings) => settings,
        Err(code) => return code,
    };
    runtime::launch::run_program(Arc::new(module), argv, reporter, settings)
}
