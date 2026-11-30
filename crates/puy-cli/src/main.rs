//! The `puy` command (requirements §9; per-entry output and exit codes are in
//! `docs/spec/diagnostics.md` chapter 10).
//!
//! Uses `puy-runtime-native` natively and `puy-runtime-wasi` on `wasm32-wasip2`
//! (`docs/design/host-interface.md` 3.6). Argument parsing and the loop are shared.

mod args;
mod metadata;
mod output;
mod test;

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use args::{Command, Format, Options};
use puy_core::bytecode::Module;
use puy_core::diagnostics::{self, Code, Diagnostic, Severity, Stage};
use puy_core::driver::{CompileOptions, compile};
use puy_core::vm::{ExitKind, HashSeed, IsolateConfig, StdoutBuffering};

#[cfg(not(target_os = "wasi"))]
use puy_runtime_native as runtime;
#[cfg(target_os = "wasi")]
use puy_runtime_wasi as runtime;

#[global_allocator]
static ALLOC: runtime::CountingAlloc = runtime::CountingAlloc;

fn main() -> ExitCode {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let parsed = match args::parse(&argv) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    runtime::set_fatal_json(parsed.options.format == Format::Json);
    install_panic_hook();
    // Run compilation and execution on a thread with a large stack (nesting limit 256 vs. the
    // Rust stack; `docs/design/compiler-pipeline.md` 3.11)
    let code = run_on_big_stack(move || dispatch(parsed));
    ExitCode::from(code)
}

#[cfg(not(target_os = "wasi"))]
fn run_on_big_stack(f: impl FnOnce() -> u8 + Send + 'static) -> u8 {
    match std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(f)
    {
        Ok(h) => h.join().unwrap_or(101),
        Err(_) => f_fallback(),
    }
}

#[cfg(not(target_os = "wasi"))]
fn f_fallback() -> u8 {
    101
}

#[cfg(target_os = "wasi")]
fn run_on_big_stack(f: impl FnOnce() -> u8 + Send + 'static) -> u8 {
    f()
}

/// Panic hook: prints `fatal[F0001]: internal error: ...` and exits with 101
/// (§9.3, `diagnostics.md` 4.9).
fn install_panic_hook() {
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
        let _ = runtime::write_fatal(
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

/// Source input.
enum Source {
    File(String),
    Stdin,
    Eval(String),
}

/// Reads the native thread counts from `PUY_IO_THREADS` and `PUY_PARALLEL_THREADS`.
#[cfg(not(target_os = "wasi"))]
fn thread_settings(opts: &Options) -> bool {
    match runtime::io_threads_setting(std::env::var_os(runtime::IO_THREADS_VAR).as_deref()) {
        Ok(Some(n)) => runtime::set_io_threads(n),
        Ok(None) => {}
        Err(message) => {
            output::emit_fatal("F0006", &message, opts);
            return false;
        }
    }
    // The isolates that run at once (`docs/spec/isolates.md` 17.6)
    match runtime::parallel_threads_setting(
        std::env::var_os(runtime::PARALLEL_THREADS_VAR).as_deref(),
    ) {
        Ok(Some(n)) => runtime::set_parallel_threads(n),
        Ok(None) => {}
        Err(message) => {
            output::emit_fatal("F0006", &message, opts);
            return false;
        }
    }
    true
}

/// An invalid setting is reported as F0006 and prevents the runtime from starting.
fn runtime_settings(opts: &Options) -> bool {
    #[cfg(not(target_os = "wasi"))]
    if !thread_settings(opts) {
        return false;
    }
    let backend = std::env::var_os(runtime::IO_BACKEND_VAR);
    let backend = match runtime::io_backend_setting(backend.as_deref()) {
        Ok(Some(setting)) => runtime::set_io_backend(setting),
        Ok(None) => Ok(()),
        Err(message) => Err(message),
    };
    // TLS trust and blocklists (`docs/design/net.md` 12.5–12.7)
    let settings = backend
        .and_then(|()| runtime::configure_tls(|name| std::env::var_os(name)))
        .and_then(|()| {
            runtime::reap_orphans_setting(std::env::var_os(runtime::REAP_ORPHANS_VAR).as_deref())
        });
    match settings {
        Ok(reap_orphans) => start_reaping_orphans(reap_orphans == Some(true), opts),
        Err(message) => {
            output::emit_fatal("F0006", &message, opts);
            false
        }
    }
}

/// Turns on the reaping of orphans that `PUY_REAP_ORPHANS=1` asked for
/// (`docs/design/process.md` 5.4). WASI has no child processes: the value is only checked.
#[cfg(not(target_os = "wasi"))]
fn start_reaping_orphans(on: bool, opts: &Options) -> bool {
    if !on {
        return true;
    }
    match runtime::set_reap_orphans(true) {
        Ok(()) => true,
        Err(e) => {
            let message = format!("internal error: cannot reap orphans: {}", e.message);
            output::emit_fatal("F0001", &message, opts);
            false
        }
    }
}

#[cfg(target_os = "wasi")]
fn start_reaping_orphans(_on: bool, _opts: &Options) -> bool {
    true
}

fn dispatch(parsed: args::Parsed) -> u8 {
    let opts = parsed.options;
    if matches!(
        parsed.command,
        Command::Run { .. } | Command::Test(_) | Command::Serve(_)
    ) && !runtime_settings(&opts)
    {
        return 101;
    }
    match parsed.command {
        Command::Help => {
            print!("{}", args::USAGE);
            0
        }
        Command::Version => {
            println!("puy {}", puy_core::VERSION);
            0
        }
        Command::Run {
            source,
            args: prog_args,
        } => run(source, prog_args, &opts),
        Command::Check { source, dump } => check(source, dump, &opts),
        Command::Fix { file } => fix(&file, &opts),
        Command::Explain { code } => explain(&code),
        Command::Test(args) => test::test(&args, &opts),
        Command::Serve(args) => serve(&args, &opts),
        Command::Unavailable(name) => {
            eprintln!("puy: `{name}` is not available in this release");
            2
        }
    }
}

/// Reads the source. Failure is F0002 (10.5).
fn read_source(
    source: &Source,
    opts: &Options,
    to_stdout: bool,
) -> Result<(String, Vec<u8>, Option<String>), u8> {
    let (path, bytes, script_name) = match source {
        Source::File(p) => match runtime::read_source_file(p) {
            Ok(b) => (p.clone(), b, script_name_of(p)),
            Err(e) => {
                let d = Diagnostic::new(
                    Code::F(2),
                    Severity::Error,
                    format!("cannot read `{p}`: {}", e.fixed_text()),
                    Stage::Driver,
                );
                output::emit_standalone(&d, opts, to_stdout);
                return Err(2);
            }
        },
        Source::Stdin => match runtime::read_stdin_all() {
            Ok(b) => ("<stdin>".to_string(), b, None),
            Err(e) => {
                let d = Diagnostic::new(
                    Code::F(2),
                    Severity::Error,
                    format!("cannot read `<stdin>`: {}", e.fixed_text()),
                    Stage::Driver,
                );
                output::emit_standalone(&d, opts, to_stdout);
                return Err(2);
            }
        },
        Source::Eval(text) => ("<eval>".to_string(), text.as_bytes().to_vec(), None),
    };
    Ok((path, bytes, script_name))
}

/// Program name of a script: the file name (without extension) if it is a valid identifier
/// (`semantics.md` 1.1).
fn script_name_of(path: &str) -> Option<String> {
    let stem = std::path::Path::new(path).file_stem()?.to_str()?;
    let b = stem.as_bytes();
    let ident = !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && puy_core::syntax::SyntaxKind::reserved_word(&stem.to_ascii_lowercase()).is_none();
    ident.then(|| stem.to_string())
}

fn compile_options(
    path: &str,
    bytes: &[u8],
    script_name: Option<String>,
    opts: &Options,
) -> CompileOptions {
    let mut co = CompileOptions {
        build: puy_core::directives::BuildConfig {
            release: false,
            test: false,
            defines: opts.defines.clone(),
            ..Default::default()
        },
        extra_diagnostics: Vec::new(),
        script_name,
        extra_files: Vec::new(),
        package: metadata::find_package_root(path),
        run: false,
        extensions: runtime::extensions(),
    };
    // The driver checks inline metadata (E2507)
    let (diags, files) = metadata::check(path, bytes);
    co.extra_diagnostics = diags;
    co.extra_files = files;
    co
}

/// The options of a compilation of the test units of a package (`puy test`; `docs/spec/test.md`
/// 2): no inline metadata, and `Assert` always on (`docs/spec/directives.md` 2.5).
fn compile_options_for_package(
    package: Option<puy_core::driver::PackageRoot>,
    opts: &Options,
) -> CompileOptions {
    CompileOptions {
        build: puy_core::directives::BuildConfig {
            release: false,
            test: true,
            defines: opts.defines.clone(),
            ..Default::default()
        },
        extra_diagnostics: Vec::new(),
        script_name: None,
        extra_files: Vec::new(),
        package,
        run: false,
        extensions: runtime::extensions(),
    }
}

fn run(source: Source, prog_args: Vec<String>, opts: &Options) -> u8 {
    let (path, bytes, script_name) = match read_source(&source, opts, false) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let mut co = compile_options(&path, &bytes, script_name, opts);
    co.run = true;
    let mut provider = runtime::FileSourceProvider;
    let out = compile(&path, bytes, &mut provider, &co);
    let has_errors = out.diagnostics.iter().any(|d| d.is_error());
    if !out.diagnostics.is_empty() {
        output::emit_diagnostics(
            &out.diagnostics,
            &out.sources,
            opts,
            false,
            matches!(source, Source::File(_)).then_some(out.files.as_slice()),
        );
    }
    if has_errors {
        return 1;
    }
    let Some(bytes) = out.module else { return 1 };
    let mut argv = vec![match &source {
        Source::File(p) => p.clone(),
        _ => String::new(),
    }];
    argv.extend(prog_args);
    execute(&bytes, argv, opts, false)
}

/// The program of `puy serve` (`docs/spec/serve.md`), compiled at each run.
#[cfg(not(target_os = "wasi"))]
const SERVE_PROGRAM: &str = include_str!("serve.pas");

/// WASI has no sockets (`docs/spec/serve.md` 1): a command the target cannot run is a usage
/// error (`docs/spec/diagnostics.md` 10.1).
#[cfg(target_os = "wasi")]
fn serve(_args: &args::ServeArgs, _opts: &Options) -> u8 {
    eprintln!("error: `serve` is not available on this target");
    2
}

/// `puy serve`: runs the embedded program with the checked arguments (`docs/spec/serve.md` 2).
/// The program does not read `puy.toml` or inline metadata.
#[cfg(not(target_os = "wasi"))]
fn serve(args: &args::ServeArgs, opts: &Options) -> u8 {
    let co = CompileOptions {
        build: puy_core::directives::BuildConfig {
            release: false,
            test: false,
            defines: Vec::new(),
            ..Default::default()
        },
        extra_diagnostics: Vec::new(),
        script_name: None,
        extra_files: Vec::new(),
        package: None,
        run: true,
        extensions: runtime::extensions(),
    };
    let mut provider = runtime::FileSourceProvider;
    let out = compile(
        "<serve>",
        SERVE_PROGRAM.as_bytes().to_vec(),
        &mut provider,
        &co,
    );
    let Some(bytes) = out
        .module
        .filter(|_| !out.diagnostics.iter().any(|d| d.is_error()))
    else {
        // The embedded program always compiles; a failure is a bug of the toolchain
        output::emit_diagnostics(&out.diagnostics, &out.sources, opts, false, None);
        output::emit_fatal(
            "F0001",
            "internal error: the program of `puy serve` does not compile",
            opts,
        );
        return 101;
    };
    let mut argv = vec![
        String::new(),
        args.directory.clone(),
        args.bind.to_string(),
        args.port.to_string(),
        if args.listing {
            "listing"
        } else {
            "no-listing"
        }
        .to_string(),
    ];
    // The PEM files of HTTPS; none means HTTP
    if let Some((cert, key)) = &args.tls {
        argv.push(cert.clone());
        argv.push(key.clone());
    }
    execute(&bytes, argv, opts, true)
}

/// Runs a compiled module with the program arguments `argv` (`ParamStr(0)` first) and reports
/// its end (`docs/spec/diagnostics.md` 10.3). `line_by_default`: standard output is written
/// line by line unless `--stdout-buffering` or `PUY_STDOUT_BUFFERING` says otherwise (a server's
/// log, `puy serve`).
fn execute(bytes: &[u8], argv: Vec<String>, opts: &Options, line_by_default: bool) -> u8 {
    let module = match Module::decode(bytes, puy_core::VERSION) {
        Ok(m) => Arc::new(m),
        Err(e) => {
            output::emit_fatal("F0004", &e.to_string(), opts);
            return 101;
        }
    };
    // Runtime settings: command arguments, else env var `PUY_STDOUT_BUFFERING` (errors are F0006;
    // `diagnostics.md` 10.1)
    let buffering = match opts.stdout_buffering {
        Some(b) => b,
        None => match std::env::var_os("PUY_STDOUT_BUFFERING") {
            None => args::Buffering::Auto,
            Some(v) => match v.to_str().and_then(args::Buffering::parse) {
                Some(b) => b,
                None => {
                    output::emit_fatal(
                        "F0006",
                        &format!(
                            "invalid runtime setting `PUY_STDOUT_BUFFERING`: expected `auto`, `line`, `full` or `none`, found `{}`",
                            v.to_string_lossy()
                        ),
                        opts,
                    );
                    return 101;
                }
            },
        },
    };
    let buffering = match buffering {
        args::Buffering::Auto => {
            if line_by_default || runtime::stdout_is_terminal() {
                StdoutBuffering::Line
            } else {
                StdoutBuffering::Full
            }
        }
        args::Buffering::Line => StdoutBuffering::Line,
        args::Buffering::Full => StdoutBuffering::Full,
        args::Buffering::None => StdoutBuffering::None,
    };
    let random_seed = match random_seed_from(std::env::var_os("PUY_RANDOM_SEED").as_deref()) {
        Ok(seed) => seed,
        Err(message) => {
            output::emit_fatal("F0006", &message, opts);
            return 101;
        }
    };
    let shutdown_grace = match shutdown_grace_from(std::env::var_os(SHUTDOWN_GRACE_VAR).as_deref())
    {
        Ok(grace) => grace.unwrap_or(IsolateConfig::default().shutdown_grace),
        Err(message) => {
            output::emit_fatal("F0006", &message, opts);
            return 101;
        }
    };
    let config = IsolateConfig {
        shutdown_grace,
        stdout_buffering: buffering,
        hash_seed: hash_seed_of(random_seed),
        random_seed,
        extensions: runtime::extensions(),
        // The warnings the VM gives while it runs follow `--format` (`docs/spec/tasks.md` 10)
        runtime_warnings_json: opts.format == Format::Json,
        ..Default::default()
    };
    let reactor = match runtime::Reactor::new() {
        Ok(reactor) => reactor,
        Err(e) => {
            output::emit_fatal(
                "F0001",
                &format!("internal error: cannot create I/O reactor: {e}"),
                opts,
            );
            return 101;
        }
    };
    let host = runtime::host_set(Some(&reactor));
    match runtime::run_module(module, host, reactor, config, argv, install_shutdown) {
        Ok(runtime::RunResult::Exit { program, last }) => {
            // Order of `docs/spec/units.md` 5.4: the program's uncaught exception, the exceptions
            // dropped during `Halt`, those of `<fini>`, the leak report, then the flush failure.
            if let ExitKind::UncaughtException(report) = &program.kind {
                output::emit_exception(report, opts);
            }
            for report in &program.halt_exceptions {
                output::emit_halt_exception(report, opts);
            }
            if let Some(report) = &program.unfinished {
                output::emit_unfinished(report, opts);
            }
            for report in &last.fini_exceptions {
                output::emit_exception(report, opts);
            }
            for report in &last.halt_exceptions {
                output::emit_halt_exception(report, opts);
            }
            if !last.leaks.is_empty() {
                output::emit_leaks(&last.leaks, opts);
            }
            if let Some(e) = program.stdout_error.as_ref().or(last.stdout_error.as_ref()) {
                output::emit_stdout_error(e, opts);
            }
            // Interrupted by a signal: the process ends by it (`docs/design/process.md` 7.2)
            #[cfg(not(target_os = "wasi"))]
            if let Some(signal) = last
                .signal
                .or(program.signal)
                .or_else(runtime::shutdown_signal)
            {
                runtime::exit_by_signal(signal);
            }
            last.exit_code()
        }
        Ok(runtime::RunResult::Fatal(e)) => {
            output::emit_fatal("F0001", &format!("internal error: {}", e.message), opts);
            101
        }
        Err(e) => {
            let code = match e {
                puy_core::vm::IsolateError::HostFunction(_) => "F0005",
                puy_core::vm::IsolateError::InvalidModule(_) => "F0004",
                puy_core::vm::IsolateError::Extension(_) => "F0007",
                _ => "F0001",
            };
            output::emit_fatal(code, &e.to_string(), opts);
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
    let _ = runtime::install_process_shutdown(move |signal| {
        handle.interrupt(signal);
        handle.shutdown_grace()
    });
}

/// WASI cannot take Ctrl+C (`docs/design/process.md` 11).
#[cfg(target_os = "wasi")]
fn install_shutdown(_iso: &puy_core::vm::Isolate) {}

/// The environment variable of the grace period of the end of the program
/// (`docs/design/process.md` 7.3).
const SHUTDOWN_GRACE_VAR: &str = "PUY_SHUTDOWN_GRACE";

/// The grace period from the value of `PUY_SHUTDOWN_GRACE`: milliseconds from 0 (no waiting) to
/// `High(Integer)`, as `TSignals.ShutdownGrace` takes; `None` without the variable. A value that
/// cannot be read is F0006.
fn shutdown_grace_from(
    value: Option<&std::ffi::OsStr>,
) -> Result<Option<std::time::Duration>, String> {
    let Some(v) = value else {
        return Ok(None);
    };
    match v.to_str().and_then(|t| t.parse::<u32>().ok()) {
        Some(ms) if i32::try_from(ms).is_ok() => {
            Ok(Some(std::time::Duration::from_millis(u64::from(ms))))
        }
        _ => Err(format!(
            "invalid runtime setting `{SHUTDOWN_GRACE_VAR}`: expected milliseconds from 0 to {}, found `{}`",
            i32::MAX,
            v.to_string_lossy()
        )),
    }
}

/// The hash seed of the random seed `PUY_RANDOM_SEED` fixed (`docs/spec/equality.md` 7.1), or
/// the random source's.
fn hash_seed_of(random_seed: Option<u64>) -> HashSeed {
    match random_seed {
        Some(r) => HashSeed::Fixed(puy_core::vm::hash::seed_from_fixed_random_seed(r)),
        None => HashSeed::FromHost,
    }
}

/// The random seed from the value of the env var `PUY_RANDOM_SEED` (`docs/spec/equality.md` 7.1,
/// `docs/spec/isolates.md` 15.3): a decimal `Int64` `r`, as its 64 bits, which also fixes the
/// hash seed to `mix64(r xor $5BD1E9955BD1E995)`; without the variable, `None` (both are taken
/// from the random source). A value that cannot be read is F0006.
fn random_seed_from(value: Option<&std::ffi::OsStr>) -> Result<Option<u64>, String> {
    let Some(v) = value else {
        return Ok(None);
    };
    match v.to_str().and_then(|t| t.parse::<i64>().ok()) {
        Some(r) => Ok(Some(r as u64)),
        None => Err(format!(
            "invalid runtime setting `PUY_RANDOM_SEED`: expected an integer from {} to {}, found `{}`",
            i64::MIN,
            i64::MAX,
            v.to_string_lossy()
        )),
    }
}

fn check(source: Source, dump: Option<args::Dump>, opts: &Options) -> u8 {
    let (path, bytes, script_name) = match read_source(&source, opts, true) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let co = compile_options(&path, &bytes, script_name, opts);
    let mut provider = runtime::FileSourceProvider;
    let out = compile(&path, bytes, &mut provider, &co);
    let has_errors = out.diagnostics.iter().any(|d| d.is_error());
    // A unit has no entry, so no module to dump (`docs/spec/units.md` 8.3); a test unit has one
    // (`docs/spec/attributes.md` 5.2)
    if out.is_unit && !out.is_test && matches!(dump, Some(args::Dump::Ir | args::Dump::Bytecode)) {
        eprintln!("error: `--dump ir` and `--dump bytecode` need a program; `{path}` is a unit");
        return 2;
    }
    match dump {
        Some(args::Dump::Tokens) => {
            if let Some(tokens) = &out.stages.tokens {
                let bytes = &out.sources.get(puy_core::source::FileId(0)).bytes;
                print!("{}", puy_core::lexer::dump_tokens(tokens, bytes));
            }
        }
        Some(args::Dump::Cst) => {
            if let Some(cst) = &out.stages.cst {
                print!("{}", puy_core::parser::dump_cst(cst));
            }
        }
        Some(args::Dump::Hir) => {
            if let Some(p) = &out.stages.hir {
                let src = out.sources.get(puy_core::source::FileId(0));
                print!("{}", puy_core::sema::dump::dump_hir(p, src));
            }
        }
        Some(args::Dump::Ir) => {
            if !has_errors && let Some(m) = &out.stages.ir {
                print!("{}", puy_core::ir::dump_ir(m));
            }
        }
        Some(args::Dump::Bytecode) => {
            if !has_errors && let Some(m) = &out.stages.module {
                print!("{}", puy_core::bytecode::disassemble(m));
            }
        }
        None => {}
    }
    let _ = std::io::stdout().flush();
    output::emit_diagnostics(
        &out.diagnostics,
        &out.sources,
        opts,
        true,
        matches!(source, Source::File(_)).then_some(out.files.as_slice()),
    );
    if has_errors { 1 } else { 0 }
}

fn fix(file: &str, opts: &Options) -> u8 {
    let (path, bytes, script_name) = match read_source(&Source::File(file.to_string()), opts, true)
    {
        Ok(x) => x,
        Err(code) => return code,
    };
    let co = compile_options(&path, &bytes, script_name, opts);
    let mut provider = runtime::FileSourceProvider;
    let result = puy_core::fix::fix(
        &path,
        bytes.clone(),
        &mut provider,
        &co,
        opts.keep_line_endings,
    );
    // Write in file order; stop at the first failure and keep the files already written
    // (`docs/spec/units.md` 8.3)
    let mut written: Vec<String> = Vec::new();
    let mut failure = None;
    for f in &result.files {
        let to_write = if opts.keep_line_endings {
            f.bytes.clone()
        } else {
            puy_core::fix::normalize_newlines(&f.bytes)
        };
        if let Err(e) = std::fs::write(&f.path, &to_write) {
            let he = puy_host::HostError::from_io(&e);
            failure = Some(Diagnostic::new(
                Code::F(2),
                Severity::Error,
                format!("cannot write `{}`: {}", f.path, he.fixed_text()),
                Stage::Driver,
            ));
            break;
        }
        written.push(f.path.clone());
    }
    output::emit_fix_result(&result, &written, failure.as_ref(), opts);
    if failure.is_some() {
        return 2;
    }
    let has_errors = result.diagnostics.iter().any(|d| d.is_error());
    if has_errors { 1 } else { 0 }
}

fn explain(code: &str) -> u8 {
    // Codes not in the registry (including reserved numbers) are usage errors
    // (`diagnostics.md` 10.2)
    let Some(c) = Code::parse(code)
        .filter(|c| diagnostics::codes::lookup(*c).is_some_and(|i| i.milestone.is_some()))
    else {
        eprintln!("error: unknown error code `{code}`");
        return 2;
    };
    match diagnostics::explain::lookup(c) {
        Some(text) => print!("{text}"),
        None => println!("no explanation is available for {c} yet"),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    // `PUY_RANDOM_SEED` fixes the hash seed to `mix64(r xor $5BD1E9955BD1E995)` (values worked out
    // from the definition in `docs/spec/equality.md` 7.1 and 7.2), and its absence leaves the seed
    // to the random source.
    #[test]
    fn random_seed_env_fixes_the_hash_seed() {
        assert_eq!(
            random_seed_from(None).map(hash_seed_of),
            Ok(HashSeed::FromHost)
        );
        for (value, seed) in [
            ("42", 0x4337_81C3_62D3_0A38),
            ("0", 0x0982_60B4_E4EF_00EC),
            ("-1", 0x75F8_F85D_5A26_6ABE),
        ] {
            assert_eq!(
                random_seed_from(Some(OsStr::new(value))).map(hash_seed_of),
                Ok(HashSeed::Fixed(seed)),
                "{value}"
            );
        }
    }

    // A value that is not a decimal `Int64` is a runtime setting error (F0006).
    #[test]
    fn unreadable_random_seed_is_an_error() {
        for value in ["", "abc", "1.5", "9223372036854775808", " 1"] {
            let err = random_seed_from(Some(OsStr::new(value))).unwrap_err();
            assert_eq!(
                err,
                format!(
                    "invalid runtime setting `PUY_RANDOM_SEED`: expected an integer from -9223372036854775808 to 9223372036854775807, found `{value}`"
                ),
                "{value}"
            );
        }
    }
}
