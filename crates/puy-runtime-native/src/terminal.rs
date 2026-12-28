//! The terminal of the standard streams: its size, and its raw mode
//! (`docs/spec/stdlib/Puy.Console/README.md` 5, 6).
//!
//! The terminal is the process's, and so is its mode: the raw modes entered and not left yet are
//! kept here, and the terminal follows the one entered last. How it was before the first is put
//! back when the last is left, or by [`restore_at_exit`] where the process ends without leaving
//! them.

use std::sync::{Mutex, MutexGuard};

use puy_host::{HostError, NO_TERMINAL_SIZE, RawMode, TerminalSize};

#[cfg(unix)]
#[path = "terminal/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "terminal/windows.rs"]
mod platform;
#[cfg(not(any(unix, windows)))]
#[path = "terminal/none.rs"]
mod platform;

#[cfg(windows)]
pub(crate) use platform::read_raw;

/// The raw modes entered and not left yet, in the order they were entered.
struct Modes {
    next_id: u64,
    entered: Vec<(u64, RawMode)>,
}

static MODES: Mutex<Modes> = Mutex::new(Modes {
    next_id: 1,
    entered: Vec::new(),
});

/// What the terminal of standard input is set to.
enum Setting {
    /// As the program found it.
    Original,
    /// Raw, with what to put back.
    Raw(platform::Saved),
    /// Put back for good: the process is ending.
    Ended,
}

/// Locked after [`MODES`]. Nothing allocates or panics while it is held: a failed allocation and
/// a panic end the process through [`restore_at_exit`], which locks it.
static SETTING: Mutex<Setting> = Mutex::new(Setting::Original);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// The size of the terminal of the standard streams.
pub(crate) fn size() -> Result<TerminalSize, HostError> {
    platform::size()
        .filter(|size| size.columns > 0 && size.rows > 0)
        .ok_or_else(|| HostError::unsupported(NO_TERMINAL_SIZE))
}

/// Enters a raw mode of the terminal of standard input and returns its number.
pub(crate) fn enter_raw(mode: RawMode) -> Result<u64, HostError> {
    let mut modes = lock(&MODES);
    set(mode)?;
    let id = modes.next_id;
    modes.next_id += 1;
    modes.entered.push((id, mode));
    Ok(id)
}

/// Leaves the raw mode `id`, if it was not left yet.
pub(crate) fn leave_raw(id: u64) {
    let mut modes = lock(&MODES);
    let Some(at) = modes.entered.iter().position(|&(entered, _)| entered == id) else {
        return;
    };
    modes.entered.remove(at);
    match modes.entered.last() {
        // The one in force changes only when it was the one left
        Some(&(_, mode)) if at == modes.entered.len() => {
            // The terminal took the mode before: it fails only when it is gone
            if platform::may_change() {
                let _ = set(mode);
            }
        }
        Some(_) => {}
        None => restore(Setting::Original),
    }
}

/// Puts the terminal back where the process ends without leaving its raw modes (a fatal error, a
/// signal); it stays so whatever the other threads do until then.
pub(crate) fn restore_at_exit() {
    restore(Setting::Ended);
}

/// Runs `replace`, which returns only if it cannot put another program in the place of this one:
/// for that program the terminal is put back, and it is raw again afterwards.
#[cfg(unix)]
pub(crate) fn hand_over<T>(replace: impl FnOnce() -> T) -> T {
    let modes = lock(&MODES);
    let Some(&(_, mode)) = modes.entered.last() else {
        return replace();
    };
    restore(Setting::Original);
    let result = replace();
    // In the background the mode was left as it is, and a change would stop the process
    if platform::may_change() {
        // The caller reports its own failure
        let _ = set(mode);
    }
    result
}

fn set(mode: RawMode) -> Result<(), HostError> {
    let mut setting = lock(&SETTING);
    let result = match &*setting {
        Setting::Original => match platform::save() {
            Ok(saved) => {
                let result = platform::set_raw(&saved, mode);
                if result.is_ok() {
                    *setting = Setting::Raw(saved);
                }
                result
            }
            Err(message) => {
                drop(setting);
                return Err(HostError::unsupported(message));
            }
        },
        Setting::Raw(saved) => platform::set_raw(saved, mode),
        Setting::Ended => Ok(()),
    };
    drop(setting);
    result.map_err(|error| HostError::from_io(&error))
}

fn restore(to: Setting) {
    let mut setting = lock(&SETTING);
    if matches!(*setting, Setting::Ended) {
        return;
    }
    if !platform::may_change() {
        // Left raw in the background: what to put back is kept for when the terminal is this
        // process's again (`settle`, or the next raw mode, which would take the raw one for it)
        if matches!(to, Setting::Ended) {
            *setting = to;
        }
        return;
    }
    if let Setting::Raw(saved) = std::mem::replace(&mut *setting, to) {
        platform::restore(&saved);
    }
}

/// Puts back at the end of an isolate what the last raw mode left in the background could not.
pub(crate) fn settle() {
    let modes = lock(&MODES);
    if modes.entered.is_empty() {
        restore(Setting::Original);
    }
}

/// Whether the terminal of standard input is in raw mode.
#[cfg(windows)]
fn is_raw() -> bool {
    matches!(*lock(&SETTING), Setting::Raw(_))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::process::{Command, Stdio};
    use std::ptr::null_mut;

    const END: &str = "PUY_TEST_TERMINAL_END";

    fn input_flags(terminal: &OwnedFd) -> (libc::tcflag_t, libc::tcflag_t) {
        // SAFETY: the call fills in the record, which has no invalid values.
        unsafe {
            let mut current = std::mem::zeroed::<libc::termios>();
            assert_eq!(libc::tcgetattr(terminal.as_raw_fd(), &mut current), 0);
            // PENDIN tells of the input, not of a setting (macOS sets it with ICANON)
            (current.c_iflag, current.c_lflag & !libc::PENDIN)
        }
    }

    // The ends of the process that no program can cause (an internal error, a panic, an
    // allocation refused inside Rust) put the terminal back. The test runs itself again at a
    // pseudo-terminal for each.
    #[test]
    fn fatal_ends_restore_the_terminal() {
        if let Ok(end) = std::env::var(END) {
            crate::launch::install_panic_hook();
            enter_raw(RawMode::default()).expect("standard input is a terminal");
            println!("canonical: {}", is_canonical());
            match end.as_str() {
                "fatal" => crate::fatal_runtime_error("test"),
                "memory" => crate::out_of_memory(1),
                _ => panic!("test"),
            }
        }
        for end in ["fatal", "memory", "panic"] {
            let (mut master, mut slave) = (-1, -1);
            // SAFETY: the call opens both ends, which are owned from here on.
            let (_master, slave) = unsafe {
                let result =
                    libc::openpty(&mut master, &mut slave, null_mut(), null_mut(), null_mut());
                assert_eq!(result, 0, "{}", std::io::Error::last_os_error());
                (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
            };
            let before = input_flags(&slave);
            let output = Command::new(std::env::current_exe().expect("the test program"))
                .args(["fatal_ends_restore_the_terminal", "--nocapture"])
                .env(END, end)
                .stdin(Stdio::from(slave.try_clone().expect("the terminal")))
                .output()
                .expect("run the test program");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(stdout.contains("canonical: false"), "{end}: {stdout}");
            assert_eq!(output.status.code(), Some(101), "{end}");
            assert_eq!(input_flags(&slave), before, "{end}");
        }
    }

    fn is_canonical() -> bool {
        platform::save().is_ok_and(|current| current.c_lflag & libc::ICANON != 0)
    }
}
