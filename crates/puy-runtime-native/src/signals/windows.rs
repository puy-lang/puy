use super::*;

use std::io;
use std::sync::OnceLock;
use std::time::Duration;

use windows_sys::Win32::Foundation::{FALSE, TRUE};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    SetConsoleCtrlHandler,
};
use windows_sys::core::BOOL;

/// How long the handler holds the process after a console close, a logoff or a shutdown, so
/// the program can finish first: the default grace period (`docs/design/process.md` 6.4, 7.3).
const SHUTDOWN_GRACE: Duration = Duration::from_millis(3000);

/// Only Ctrl+C and the events read as termination arrive on Windows (6.4): the other signals
/// can be watched, and never come.
pub(super) fn install(signal: Signal) -> Result<(), HostError> {
    static INSTALLED: OnceLock<Result<(), HostError>> = OnceLock::new();
    if !matches!(signal, Signal::Int | Signal::Term) {
        return Ok(());
    }
    INSTALLED
        .get_or_init(|| {
            // The flag that ignores Ctrl+C stays as inherited: a child started in a new process
            // group (as `TSupervisor` starts its children) gets no console Ctrl+C, and only its
            // parent stops it (`docs/design/process.md` 5.1, 6.4). Ctrl+Break comes regardless.
            // SAFETY: a plain call; the handler is a function that lives for the process.
            if unsafe { SetConsoleCtrlHandler(Some(handler), TRUE) } == 0 {
                return Err(HostError::from_io(&io::Error::last_os_error()));
            }
            Ok(())
        })
        .clone()
}

/// The handler stays: while nobody watches, it passes the events on.
pub(super) fn restore(_signal: Signal) {}

/// Windows has no ignored console events to keep.
pub(super) fn ignored(_signal: Signal) -> Result<bool, HostError> {
    Ok(false)
}

/// Windows cannot end a process by a signal: the exit code of a console program stopped by
/// Ctrl+C (`docs/design/process.md` 7.2).
pub(super) fn exit_by_signal(_signal: Signal) -> ! {
    const STATUS_CONTROL_C_EXIT: u32 = 0xC000_013A;
    std::process::exit(STATUS_CONTROL_C_EXIT as i32)
}

unsafe extern "system" fn handler(kind: u32) -> BOOL {
    let signal = match kind {
        CTRL_C_EVENT => Signal::Int,
        CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
            Signal::Term
        }
        _ => return FALSE,
    };
    if !watched(signal) && !shutdown::takes(signal) {
        return FALSE;
    }
    dispatch(signal);
    if !matches!(kind, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        // Returning from the handler ends the process for these events.
        std::thread::sleep(SHUTDOWN_GRACE);
    }
    TRUE
}
