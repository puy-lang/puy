//! The default end of the program on SIGINT / SIGTERM nobody watches
//! (`docs/design/process.md` 7): the first signal interrupts the program, which ends by the
//! same signal once it cleaned up; past the grace period, or on a second signal, the process
//! ends at once.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use puy_core::vm::IsolateHandle;
use puy_host::{HostError, Signal};

use super::platform;

/// What the first signal does: interrupts the program and gives the grace period it has.
pub type ShutdownHook = dyn Fn(Signal) -> Duration + Send + Sync;

/// How long after the grace period the process ends if the program did not end itself: the
/// program reports the tasks left first when it can (`docs/design/process.md` 7.2).
const BACKSTOP_DELAY: Duration = Duration::from_millis(500);

/// The signals the default end takes, by [`Signal::index`]. Read by the OS handlers.
static TAKEN: [AtomicBool; Signal::ALL.len()] = [const { AtomicBool::new(false) }; 8];

#[derive(Default)]
struct State {
    hook: Option<Arc<ShutdownHook>>,
    /// The process ends past the grace period and on a second signal (the `puy` commands);
    /// otherwise a second signal goes to the hook too (an embedder).
    ends_process: bool,
    /// The first signal, once it came.
    first: Option<Signal>,
    /// Wakes the backstop early: the second signal.
    backstop: Option<Sender<()>>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|error| error.into_inner())
}

/// Whether the default end takes `signal` while nobody watches it.
pub(super) fn takes(signal: Signal) -> bool {
    TAKEN[signal.index()].load(Ordering::Acquire)
}

/// Installs the default end of the program for an embedder (`docs/design/process.md` 6.3,
/// 7.2): SIGINT and SIGTERM (on Windows, Ctrl+C and the events read as SIGTERM) that no
/// `TSignals.Watch` watches interrupt the program of `handle`, whose tasks raise
/// `EInterrupted`; a second one ends it past its grace period. The process never ends here: the
/// final [`puy_core::vm::ExitStatus::signal`] tells the embedder, which decides what to do. A
/// signal ignored when this is called stays ignored. Installing again replaces the program.
pub fn install_default_shutdown(handle: &IsolateHandle) -> Result<(), HostError> {
    let handle = handle.clone();
    install(
        Arc::new(move |signal| {
            handle.interrupt(signal);
            handle.shutdown_grace()
        }),
        false,
    )
}

/// Installs the default end of the program for the `puy` commands (`docs/design/process.md`
/// 7.2): the first SIGINT / SIGTERM nobody watches calls `hook`, which interrupts the program
/// and returns its grace period; if the process has not ended by the end of the grace period
/// (and a little after, for the program to report its tasks), or on a second signal, it writes
/// one line to the standard error and ends by the first signal ([`exit_by_signal`]).
pub fn install_process_shutdown(
    hook: impl Fn(Signal) -> Duration + Send + Sync + 'static,
) -> Result<(), HostError> {
    install(Arc::new(hook), true)
}

/// The signal that started the default end, if one came.
pub fn shutdown_signal() -> Option<Signal> {
    state().as_ref().and_then(|state| state.first)
}

fn install(hook: Arc<ShutdownHook>, ends_process: bool) -> Result<(), HostError> {
    {
        let mut state = state();
        let state = state.get_or_insert_with(State::default);
        state.hook = Some(hook);
        state.ends_process = ends_process;
    }
    let _list = super::watchers();
    for signal in [Signal::Int, Signal::Term] {
        if TAKEN[signal.index()].load(Ordering::Acquire) || platform::ignored(signal)? {
            continue;
        }
        platform::install(signal)?;
        TAKEN[signal.index()].store(true, Ordering::Release);
    }
    Ok(())
}

/// A SIGINT / SIGTERM nobody watches came (on the dispatcher, or on Windows the console's
/// handler thread).
pub(super) fn signaled(signal: Signal) {
    let mut guard = state();
    let Some(state) = guard.as_mut() else {
        return;
    };
    let Some(hook) = state.hook.clone() else {
        return;
    };
    let ends_process = state.ends_process;
    match state.first {
        None => {
            state.first = Some(signal);
            let (wake, woken) = mpsc::channel();
            if ends_process {
                state.backstop = Some(wake);
            }
            drop(guard);
            let grace = hook(signal);
            if ends_process && let Some(limit) = grace.checked_add(BACKSTOP_DELAY) {
                let started = std::thread::Builder::new()
                    .name("puy-shutdown".into())
                    .spawn(move || match woken.recv_timeout(limit) {
                        Ok(()) => terminate(signal, "second signal"),
                        Err(RecvTimeoutError::Timeout) => terminate(
                            signal,
                            &format!("grace period of {} ms exceeded", grace.as_millis()),
                        ),
                        // The process ends some other way
                        Err(RecvTimeoutError::Disconnected) => {}
                    });
                if started.is_err() {
                    terminate(signal, "cannot wait for the grace period");
                }
            }
        }
        Some(first) => {
            if ends_process {
                let wake = state.backstop.take();
                drop(guard);
                match wake.map(|wake| wake.send(())) {
                    Some(Ok(())) => {}
                    // No backstop (a grace period without a limit): end here
                    _ => terminate(first, "second signal"),
                }
            } else {
                drop(guard);
                hook(signal);
            }
        }
    }
}

/// Ends the process at once, past the clean-up (`docs/design/process.md` 7.2).
fn terminate(signal: Signal, why: &str) -> ! {
    // Before the line is written, which may wait for a reader of the standard error
    crate::terminal::restore_at_exit();
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "puy: terminated by {} ({why})", signal.name());
    let _ = err.flush();
    drop(err);
    exit_by_signal(signal)
}

/// Ends the process by `signal` (`docs/design/process.md` 7.2): on Unix, puts back the default
/// action of the signal and sends it to the process, so that the parent sees it end by the
/// signal (exit status 128 + its number in a shell); on Windows, exits with
/// `STATUS_CONTROL_C_EXIT` (`0xC000013A`), the code of a console program stopped by Ctrl+C.
pub fn exit_by_signal(signal: Signal) -> ! {
    crate::terminal::restore_at_exit();
    let _ = std::io::stdout().flush();
    platform::exit_by_signal(signal)
}
