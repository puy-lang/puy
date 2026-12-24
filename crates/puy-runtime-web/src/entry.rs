//! The exports the glue calls (`docs/spec/web.md` 3.1): the start of a run and one step of the
//! loop the glue drives (`docs/design/host-interface.md` 3.6, `docs/design/wasm.md` 4.2).
//!
//! The glue must not call an export from inside an import (the runtime is in the middle of a
//! step then): it completes operations and runs the isolate again from its own tasks.

use std::cell::RefCell;
use std::sync::Arc;
use std::task::Poll;

use puy_core::bytecode::Module;
use puy_core::diagnostics::fatal::{panic_message, write_fatal};
use puy_core::vm::{ExitStatus, Isolate, IsolateConfig, RunOutcome, end_reports};
use puy_host::Signal;

use crate::imports;

/// `puy_run`: the budget ran out; call again (the glue yields to the page after about 8ms).
pub const RUN_MORE: i32 = -1;
/// `puy_run`: the isolate waits with no timer; call again when `puy_schedule` asks.
pub const RUN_IDLE: i32 = -2;
/// `puy_run` / `puy_start`: the run ended, and `puy_exit` was called.
pub const RUN_DONE: i32 = -3;

/// The exit code of a program that a signal ended is this and the signal's number, as a shell
/// sees such a process (`docs/spec/web.md` 4.3).
const SIGNALED_EXIT_CODE: u32 = 128;

/// `puy_signal`: the program took the signal, is ending by it, or ignores it.
const SIGNAL_TAKEN: i32 = 0;
/// `puy_signal`: no program runs, or it is not a signal that can be sent.
const SIGNAL_REFUSED: i32 = 1;
/// `puy_signal`: the signal ends the program at once; the glue drops the instance.
const SIGNAL_ENDS: i32 = 2;

/// `puy_interrupt`: a watcher took it, or it started the end of the program.
const INTERRUPT_TAKEN: i32 = 1;

/// SIGKILL, which no program can watch.
const SIGKILL: u32 = 9;

struct Run {
    iso: Isolate,
    /// The first `Finished`: how the program ended, before its finishing stage.
    program: Option<ExitStatus>,
    budget: u32,
    /// The second `Finished` with the first: the run ends once the glue has written the output
    /// the VM did not wait for (`crate::process::poll_unwaited`).
    ended: Option<Box<(ExitStatus, ExitStatus)>>,
    /// [`puy_interrupt`] was called.
    interrupted: bool,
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
pub(crate) unsafe fn take(ptr: *mut u8, len: usize) -> Box<[u8]> {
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
        // By lines for the sinks of the glue, in blocks for a stream (`docs/spec/web.md` 4.1)
        stdout_buffering: crate::process::stdout_buffering(),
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
        ended: None,
        budget,
        interrupted: false,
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

/// The step of a program that has ended: it ends the run once its last output is written. A
/// failure of that is one of standard output at the end (`docs/spec/semantics.md` 7.2).
fn written_out(run: &mut Run) -> Step {
    let Poll::Ready(written) = crate::process::poll_unwaited() else {
        return Step::Again(RUN_IDLE);
    };
    let mut ended = run.ended.take().expect("the program has ended");
    if let Err(e) = written {
        ended.1.stdout_error.get_or_insert(e);
    }
    Step::Ended(ended)
}

/// Runs the isolate for one budget: [`RUN_MORE`], [`RUN_IDLE`], [`RUN_DONE`], or the
/// milliseconds after which to run again for the next timer (the isolate waits).
#[unsafe(no_mangle)]
pub extern "C" fn puy_run() -> i32 {
    let step = RUN.with_borrow_mut(|slot| {
        let Some(run) = slot.as_mut() else {
            return Step::Fatal("internal error: no program runs".to_string());
        };
        if run.ended.is_some() {
            return written_out(run);
        }
        match run.iso.run(run.budget) {
            RunOutcome::Finished(st) if run.program.is_none() => {
                run.program = Some(st);
                run.iso.finish();
                Step::Again(RUN_MORE)
            }
            RunOutcome::Finished(last) => {
                let program = run.program.take().expect("checked by the arm above");
                run.ended = Some(Box::new((program, last)));
                written_out(run)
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
            match last.signal.or(program.signal) {
                Some(signal) => {
                    let number = crate::signals::number(signal);
                    exit_by(SIGNALED_EXIT_CODE + number, number, &report)
                }
                None => exit(u32::from(last.exit_code()), &report),
            }
        }
        Step::Fatal(message) => {
            RUN.set(None);
            fatal("F0001", &message)
        }
    }
}

/// Interrupts the program that runs with SIGINT (`docs/spec/web.md` 4.8). The first call hands
/// it to the watchers of SIGINT (`TSignals.Watch`), if there are any and no signal ends the
/// program yet. Otherwise (no watcher, a signal already ends the program, or a later call) it is
/// the unwatched SIGINT of the other targets (`docs/spec/tasks.md` 8.4): the tasks raise
/// `EInterrupted` where they wait and the program ends, `finally` and `finalization` run, within
/// the grace period; when it is ending already, it ends at once. The isolate takes it at its next
/// run, which this schedules. Returns [`INTERRUPT_TAKEN`] when a watcher took it or it started the
/// end of the program, [`SIGNAL_ENDS`] when the program has ended and only its last output waits
/// to be written, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn puy_interrupt() -> i32 {
    RUN.with_borrow_mut(|slot| {
        let Some(run) = slot else {
            return 0;
        };
        if run.ended.is_some() {
            return SIGNAL_ENDS;
        }
        let handle = run.iso.handle();
        let first = !std::mem::replace(&mut run.interrupted, true);
        let taken = first && handle.signal().is_none() && crate::signals::deliver(Signal::Int);
        if taken || handle.interrupt(Signal::Int) {
            INTERRUPT_TAKEN
        } else {
            0
        }
    })
}

/// Sends the program that runs the signal `number` (Linux's; `docs/spec/web.md` 4.8): to its
/// watchers, or, without any, its default action. SIGINT and SIGTERM then end the program as
/// [`puy_interrupt`] does, SIGCHLD and SIGWINCH do nothing, and the others end it at once, as
/// SIGKILL always does. A program that has ended and only waits for its last output to be written
/// watches nothing any more: every signal but SIGCHLD and SIGWINCH ends it at once. Returns
/// [`SIGNAL_TAKEN`], [`SIGNAL_REFUSED`] or [`SIGNAL_ENDS`].
#[unsafe(no_mangle)]
pub extern "C" fn puy_signal(number: u32) -> i32 {
    RUN.with_borrow(|slot| {
        let Some(run) = slot else {
            return SIGNAL_REFUSED;
        };
        if number == SIGKILL {
            return SIGNAL_ENDS;
        }
        let Some(signal) = crate::signals::from_number(number) else {
            return SIGNAL_REFUSED;
        };
        let ended = run.ended.is_some();
        if !ended && crate::signals::deliver(signal) {
            return SIGNAL_TAKEN;
        }
        match signal {
            Signal::Int | Signal::Term if ended => SIGNAL_ENDS,
            Signal::Int | Signal::Term => {
                run.iso.handle().interrupt(signal);
                SIGNAL_TAKEN
            }
            // `SIGNALS_IGNORED` of js/puy.js has the same ones
            Signal::Chld | Signal::Winch => SIGNAL_TAKEN,
            Signal::Hup | Signal::Quit | Signal::Usr1 | Signal::Usr2 => SIGNAL_ENDS,
        }
    })
}

/// The first timer of the program that runs, on its monotonic clock in nanoseconds
/// (`Isolate::next_program_timer`): what `run.clock.nextTimer()` gives (the section `clock`).
/// `None` when no task waits on a clock moved by hand, or no program runs.
pub(crate) fn next_program_timer() -> Option<u64> {
    RUN.with_borrow_mut(|slot| slot.as_mut()?.iso.next_program_timer())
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

/// Ends the run with an exit code, by no signal.
fn exit(code: u32, report: &str) -> i32 {
    exit_by(code, 0, report)
}

/// Writes the reports of the end to standard error and tells the glue the exit code and the
/// signal that ended the program (0: none).
fn exit_by(code: u32, signal: u32, report: &str) -> i32 {
    if !report.is_empty() {
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe { imports::puy_write(2, report.as_ptr(), report.len()) };
    }
    // SAFETY: the glue reads `len` bytes at the pointer during the call
    unsafe { imports::puy_exit(code, signal, report.as_ptr(), report.len()) };
    RUN_DONE
}
