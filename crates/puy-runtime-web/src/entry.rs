//! The exports the glue calls (`docs/spec/web.md` 3.1): the start of a run and one step of the
//! loop the glue drives (`docs/design/host-interface.md` 3.6, `docs/design/wasm.md` 4.2).
//!
//! The glue must not call an export from inside an import (the runtime is in the middle of a
//! step then): it completes operations and runs the isolate again from its own tasks.

use std::cell::RefCell;
use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_core::diagnostics::fatal::{panic_message, write_fatal};
use puy_core::vm::{ExitStatus, Isolate, IsolateConfig, RunOutcome, StdoutBuffering, end_reports};

use crate::imports;

/// `puy_run`: the budget ran out; call again (the glue yields to the page after about 8ms).
pub const RUN_MORE: i32 = -1;
/// `puy_run`: the isolate waits with no timer; call again when `puy_schedule` asks.
pub const RUN_IDLE: i32 = -2;
/// `puy_run` / `puy_start`: the run ended, and `puy_exit` was called.
pub const RUN_DONE: i32 = -3;

/// The exit code of a program that [`puy_interrupt`] ended: 128 + 2, as a shell sees a process
/// that SIGINT ended (`docs/spec/web.md` 4.3).
const INTERRUPTED_EXIT_CODE: u32 = 130;

struct Run {
    iso: Isolate,
    /// The first `Finished`: how the program ended, before its finishing stage.
    program: Option<ExitStatus>,
    budget: u32,
}

thread_local! {
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
    /// The `HostSet` of the embedder for the next [`puy_start`] ([`use_host_set`]).
    static NEXT_HOST: RefCell<Option<puy_host::HostSet>> = const { RefCell::new(None) };
}

/// Makes the next [`puy_start`] of this instance run with `host` instead of
/// [`crate::host_set`]: for an embedder's export that the glue calls before it (such as
/// `puy_files` of the Playground, which hands a file system in memory; `docs/spec/web.md` 6.1).
pub fn use_host_set(host: puy_host::HostSet) {
    NEXT_HOST.set(Some(host));
}

/// `len` bytes the glue fills (the payload, the options, the result of an operation), handed
/// back to the export that takes them.
#[unsafe(no_mangle)]
pub extern "C" fn puy_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// Frees bytes of [`puy_alloc`] the glue did not hand to an export.
///
/// # Safety
///
/// `ptr` and `len` are those of one [`puy_alloc`], not handed to an export.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_free(ptr: *mut u8, len: usize) {
    drop(unsafe { take(ptr, len) });
}

/// Takes back the bytes of [`puy_alloc`].
///
/// # Safety
///
/// `ptr` and `len` are those of one [`puy_alloc`].
unsafe fn take(ptr: *mut u8, len: usize) -> Box<[u8]> {
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) }
}

/// The version of the runtime, ended by a NUL: the glue refuses a runtime of another version.
#[unsafe(no_mangle)]
pub extern "C" fn puy_version() -> *const u8 {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr()
}

/// The description of the runtime (`docs/spec/build.md` 1.3) as JSON, ended by a NUL: the
/// releases put it next to the runtime (`describe.json`), with which `puy build --target web`
/// checks the runtime it cannot run (`docs/spec/web.md` 3.1).
#[unsafe(no_mangle)]
pub extern "C" fn puy_describe() -> *const u8 {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        let mut text = puy_core::vm::runtime_description(
            &puy_host::runtime_target(),
            puy_host::runtime_build(),
            &crate::extensions(),
            crate::extension_crate,
        );
        text.push('\0');
        text
    })
    .as_ptr()
}

/// Starts a run: decodes the payload (`.puyc`), reads the options (`crate::config`), makes the
/// root isolate and starts the program. Takes both buffers. Returns [`RUN_MORE`], or
/// [`RUN_DONE`] when the program cannot start (the fatal error is reported).
///
/// # Safety
///
/// Each pointer and length is that of one [`puy_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_start(
    payload: *mut u8,
    payload_len: usize,
    options: *mut u8,
    options_len: usize,
) -> i32 {
    set_panic_hook();
    let payload = unsafe { take(payload, payload_len) };
    let options = unsafe { take(options, options_len) };
    // The extension crates of a custom runtime that cannot be registered: one line, as the
    // custom runtimes of the other targets report it (`docs/spec/build.md` 6.3)
    if let Some(message) = crate::install_error() {
        return exit(101, &format!("error: {message}\n"));
    }
    let options = match crate::config::parse(&options) {
        Ok(o) => o,
        Err(e) => return fatal("F0001", &format!("internal error: {e}")),
    };
    crate::alloc::set_limit(options.memory_limit);
    crate::host::set_input(options.stdin, options.env);
    let module = match Module::decode(&payload, puy_core::VERSION) {
        Ok(m) => m,
        Err(e) => return fatal("F0004", &e.to_string()),
    };
    drop(payload);
    let config = IsolateConfig {
        // The glue hands the output on line by line (`docs/spec/web.md` 4.1)
        stdout_buffering: StdoutBuffering::Line,
        extensions: crate::extensions(),
        ..Default::default()
    };
    let budget = config.budget_default;
    let host = NEXT_HOST.take().unwrap_or_else(crate::host_set);
    let mut iso = match Isolate::new(Arc::new(module), host, config) {
        Ok(iso) => iso,
        Err(e) => return fatal(e.fatal_code(), &e.to_string()),
    };
    iso.wake_queue().set_notifier(Box::new(|| {
        // SAFETY: an import without pointers
        unsafe { imports::puy_schedule() }
    }));
    // `ParamStr(0)` is empty: the browser has no path of the program (`Os::executable_path`)
    let mut args = vec![String::new()];
    args.extend(options.args);
    if let Err(e) = iso.start_main(args) {
        return fatal(e.fatal_code(), &e.to_string());
    }
    RUN.set(Some(Run {
        iso,
        program: None,
        budget,
    }));
    RUN_MORE
}

/// Reports a panic as the fatal error F0001 (`docs/spec/diagnostics.md` 4.9): from `puy_start`,
/// from `puy_init` of a custom runtime, which calls the extension crates before it, and from the
/// exports of the Playground (`docs/spec/playground.md` 2).
pub fn set_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let mut text = String::new();
        let _ = write_fatal(&mut text, "F0001", &panic_message(info), false);
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe { imports::puy_fatal(text.as_ptr(), text.len()) };
    }));
}

/// What one step of the loop came to.
enum Step {
    /// Run again: [`RUN_MORE`], [`RUN_IDLE`] or the milliseconds until the next timer.
    Again(i32),
    /// The program ended, its finishing stage done.
    Ended(Box<(ExitStatus, ExitStatus)>),
    /// A fatal error of the VM.
    Fatal(String),
}

/// Runs the isolate for one budget: [`RUN_MORE`], [`RUN_IDLE`], [`RUN_DONE`], or the
/// milliseconds after which to run again for the next timer (the isolate waits).
#[unsafe(no_mangle)]
pub extern "C" fn puy_run() -> i32 {
    let step = RUN.with_borrow_mut(|slot| {
        let Some(run) = slot.as_mut() else {
            return Step::Fatal("internal error: no program runs".to_string());
        };
        match run.iso.run(run.budget) {
            RunOutcome::Finished(st) if run.program.is_none() => {
                run.program = Some(st);
                run.iso.finish();
                Step::Again(RUN_MORE)
            }
            RunOutcome::Finished(last) => {
                let program = run.program.take().expect("checked by the arm above");
                Step::Ended(Box::new((program, last)))
            }
            RunOutcome::BudgetExhausted => Step::Again(RUN_MORE),
            RunOutcome::Waiting => Step::Again(match crate::next_run_delay(&mut run.iso) {
                Some(ms) => i32::try_from(ms).unwrap_or(i32::MAX),
                None => RUN_IDLE,
            }),
            RunOutcome::Fatal(e) => Step::Fatal(e.text()),
        }
    });
    match step {
        Step::Again(code) => code,
        Step::Ended(st) => {
            RUN.set(None);
            let (program, last) = *st;
            // Order of `docs/spec/units.md` 5.4, the same as the other runtimes
            let mut report = String::new();
            for r in end_reports(&program, &last) {
                report.push_str(&r.render());
            }
            let code = if last.signal.or(program.signal).is_some() {
                INTERRUPTED_EXIT_CODE
            } else {
                u32::from(last.exit_code())
            };
            exit(code, &report)
        }
        Step::Fatal(message) => {
            RUN.set(None);
            fatal("F0001", &message)
        }
    }
}

/// Interrupts the program that runs, as an unwatched SIGINT does on the other targets
/// (`docs/spec/tasks.md` 8.4, `docs/spec/web.md` 4.3): the first call makes its tasks raise
/// `EInterrupted` where they wait and the program end, `finally` and `finalization` run, within
/// the grace period; a later call ends it at once. The isolate takes it at its next run, which
/// this schedules. Returns 1 when a program runs and this was the first call, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn puy_interrupt() -> i32 {
    RUN.with_borrow(|slot| match slot {
        Some(run) => i32::from(run.iso.handle().interrupt(puy_host::Signal::Int)),
        None => 0,
    })
}

/// The glue completed the operation `op` with `status` and the `len` bytes at `ptr`
/// (`crate::wait`), which it got from [`puy_alloc`] (or 0 and a null pointer for none).
///
/// # Safety
///
/// `ptr` and `len` are those of one [`puy_alloc`], or `len` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_complete(op: u32, status: i32, ptr: *mut u8, len: usize) {
    let bytes = if len == 0 {
        Vec::new()
    } else {
        unsafe { take(ptr, len) }.into_vec()
    };
    crate::wait::complete(op, crate::wait::Completion { status, bytes });
}

/// Reports a fatal error that ends the run (exit code 101, `docs/spec/diagnostics.md` 4.9).
fn fatal(code: &str, message: &str) -> i32 {
    let mut text = String::new();
    let _ = write_fatal(&mut text, code, message, false);
    exit(101, &text)
}

/// Writes the reports of the end to standard error and tells the glue the exit code.
fn exit(code: u32, report: &str) -> i32 {
    if !report.is_empty() {
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe { imports::puy_write(2, report.as_ptr(), report.len()) };
    }
    // SAFETY: the glue reads `len` bytes at the pointer during the call
    unsafe { imports::puy_exit(code, report.as_ptr(), report.len()) };
    RUN_DONE
}
