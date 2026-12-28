use std::io;

use puy_host::{RawMode, STDIN_NOT_TERMINAL, TerminalSize};

pub(super) type Saved = libc::termios;

pub(super) fn size() -> Option<TerminalSize> {
    [libc::STDOUT_FILENO, libc::STDERR_FILENO, libc::STDIN_FILENO]
        .into_iter()
        .find_map(|fd| {
            // SAFETY: the kernel fills in the record, which has no invalid values.
            let size = unsafe {
                let mut size = std::mem::zeroed::<libc::winsize>();
                if libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) == -1 {
                    return None;
                }
                size
            };
            Some(TerminalSize {
                columns: size.ws_col,
                rows: size.ws_row,
            })
        })
}

/// How the terminal of standard input is set, or the message of why it is none.
pub(super) fn save() -> Result<Saved, &'static str> {
    // SAFETY: the call fills in the record, which has no invalid values.
    unsafe {
        let mut current = std::mem::zeroed::<libc::termios>();
        if libc::tcgetattr(libc::STDIN_FILENO, &mut current) == -1 {
            return Err(STDIN_NOT_TERMINAL);
        }
        Ok(current)
    }
}

pub(super) fn set_raw(saved: &Saved, mode: RawMode) -> io::Result<()> {
    let mut raw = *saved;
    // Each byte comes as it is typed: no line editing, no echo, no conversion of Enter (CR), no
    // Ctrl+S / Ctrl+Q, no Ctrl+V
    raw.c_iflag &= !(libc::BRKINT
        | libc::ICRNL
        | libc::IGNCR
        | libc::INLCR
        | libc::INPCK
        | libc::ISTRIP
        | libc::PARMRK
        | libc::IXON);
    raw.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ECHONL | libc::IEXTEN);
    raw.c_cc[libc::VMIN] = 1;
    raw.c_cc[libc::VTIME] = 0;
    // The output is left alone: the line break of WriteLn still returns the cursor
    if mode.ctrl_c_as_byte {
        raw.c_lflag &= !libc::ISIG;
    } else {
        // Only Ctrl+C stays a signal, as on Windows: ended or stopped by the others, the program
        // could not put the terminal back
        raw.c_lflag |= libc::ISIG;
        raw.c_cc[libc::VQUIT] = libc::_POSIX_VDISABLE;
        raw.c_cc[libc::VSUSP] = libc::_POSIX_VDISABLE;
    }
    set(&raw)
}

/// Whether the terminal may be put back. In the background it is another job's: its settings are
/// not touched, and setting them would stop this process (SIGTTOU), which may be ending.
pub(super) fn may_change() -> bool {
    // SAFETY: plain calls.
    let (foreground, own) = unsafe { (libc::tcgetpgrp(libc::STDIN_FILENO), libc::getpgrp()) };
    // -1: not the controlling terminal, which has no jobs
    foreground == -1 || foreground == own
}

pub(super) fn restore(saved: &Saved) {
    let _ = set(saved);
}

fn set(to: &libc::termios) -> io::Result<()> {
    loop {
        // SAFETY: the record was filled in by `tcgetattr`.
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, to) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
