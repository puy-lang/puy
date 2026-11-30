use super::*;

use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32};

/// The write end of the dispatcher's pipe (-1 until it starts).
static PIPE_FD: AtomicI32 = AtomicI32::new(-1);
/// Which signals arrived while the pipe was full, by [`Signal::index`].
static OVERFLOW: [AtomicBool; Signal::ALL.len()] = [const { AtomicBool::new(false) }; 8];
/// The disposition each handler replaced, for the handler to chain to.
static PREVIOUS_HANDLER: [AtomicUsize; Signal::ALL.len()] = [const { AtomicUsize::new(0) }; 8];
static PREVIOUS_FLAGS: [AtomicI32; Signal::ALL.len()] = [const { AtomicI32::new(0) }; 8];
/// The full dispositions to put back when the last watcher of a signal closes.
static SAVED: Mutex<[Option<libc::sigaction>; Signal::ALL.len()]> = Mutex::new([None; 8]);

fn number(signal: Signal) -> libc::c_int {
    match signal {
        Signal::Hup => libc::SIGHUP,
        Signal::Int => libc::SIGINT,
        Signal::Quit => libc::SIGQUIT,
        Signal::Usr1 => libc::SIGUSR1,
        Signal::Usr2 => libc::SIGUSR2,
        Signal::Term => libc::SIGTERM,
        Signal::Chld => libc::SIGCHLD,
        Signal::Winch => libc::SIGWINCH,
    }
}

/// Async-signal-safe: a plain comparison of numbers.
fn signal_of(number: libc::c_int) -> Option<Signal> {
    Signal::ALL
        .into_iter()
        .find(|&signal| self::number(signal) == number)
}

fn from_io(error: io::Error) -> HostError {
    HostError::from_io(&error)
}

fn start_dispatcher() -> Result<(), HostError> {
    static STARTED: OnceLock<Result<(), HostError>> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            let (wake, mut read) = mio::unix::pipe::new().map_err(from_io)?;
            read.set_nonblocking(false).map_err(from_io)?;
            std::thread::Builder::new()
                .name("puy-signal-dispatcher".into())
                .spawn(move || {
                    let mut bytes = [0; 64];
                    loop {
                        let count = match read.read(&mut bytes) {
                            Ok(0) => break,
                            Ok(count) => count,
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        };
                        // The bytes keep the order the signals arrived in.
                        for &byte in &bytes[..count] {
                            if let Some(&signal) = Signal::ALL.get(usize::from(byte)) {
                                dispatch(signal);
                            }
                        }
                        for signal in Signal::ALL {
                            if OVERFLOW[signal.index()].swap(false, Ordering::AcqRel) {
                                dispatch(signal);
                            }
                        }
                    }
                })
                .map_err(from_io)?;
            // The write end stays open for the life of the process: a handler may use it.
            PIPE_FD.store(wake.as_raw_fd(), Ordering::Release);
            std::mem::forget(wake);
            Ok(())
        })
        .clone()
}

pub(super) fn install(signal: Signal) -> Result<(), HostError> {
    start_dispatcher()?;
    if signal == Signal::Chld {
        // The child watcher's handler tells the watchers too (`notify_child`), and stays.
        return crate::process::start_watcher();
    }
    let number = number(signal);
    let index = signal.index();
    let mut saved = SAVED.lock().unwrap_or_else(|error| error.into_inner());
    if saved[index].is_some() {
        // Installed already (by the default end of the program, or a watcher)
        return Ok(());
    }
    // SAFETY: both records have the C layout; the first call only reads the disposition.
    unsafe {
        let mut previous = std::mem::zeroed::<libc::sigaction>();
        if libc::sigaction(number, std::ptr::null(), &mut previous) == -1 {
            return Err(from_io(io::Error::last_os_error()));
        }
        PREVIOUS_HANDLER[index].store(previous.sa_sigaction, Ordering::Relaxed);
        PREVIOUS_FLAGS[index].store(previous.sa_flags, Ordering::Relaxed);
        let mut action = std::mem::zeroed::<libc::sigaction>();
        action.sa_sigaction = handler as *const () as usize;
        action.sa_flags = libc::SA_RESTART | libc::SA_SIGINFO;
        libc::sigemptyset(&mut action.sa_mask);
        if libc::sigaction(number, &action, std::ptr::null_mut()) == -1 {
            return Err(from_io(io::Error::last_os_error()));
        }
        saved[index] = Some(previous);
    }
    Ok(())
}

pub(super) fn restore(signal: Signal) {
    // The default end of the program keeps its handler
    if signal == Signal::Chld || shutdown::takes(signal) {
        return;
    }
    let previous = SAVED.lock().unwrap_or_else(|error| error.into_inner())[signal.index()].take();
    if let Some(previous) = previous {
        // SAFETY: puts back the disposition read when the handler was installed.
        unsafe {
            libc::sigaction(number(signal), &previous, std::ptr::null_mut());
        }
    }
}

extern "C" fn handler(number: i32, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    let Some(signal) = signal_of(number) else {
        return;
    };
    if watched(signal) || shutdown::takes(signal) {
        notify(signal);
        return;
    }
    // Nobody watches it (the last watcher is closing): what the replaced disposition does.
    let previous = PREVIOUS_HANDLER[signal.index()].load(Ordering::Relaxed);
    // SAFETY: the saved disposition is SIG_IGN, SIG_DFL or a C function with the signature
    // its SA_SIGINFO flag gives; the kernel supplies both pointers to the three-argument form.
    unsafe {
        if previous == libc::SIG_IGN {
        } else if previous == libc::SIG_DFL {
            // The default of every watchable signal handled here ends the process except
            // SIGWINCH's, which ignores it.
            if signal != Signal::Winch {
                let mut action = std::mem::zeroed::<libc::sigaction>();
                action.sa_sigaction = libc::SIG_DFL;
                libc::sigaction(number, &action, std::ptr::null_mut());
                libc::raise(number);
            }
        } else if PREVIOUS_FLAGS[signal.index()].load(Ordering::Relaxed) & libc::SA_SIGINFO != 0 {
            let handler: extern "C" fn(i32, *mut libc::siginfo_t, *mut libc::c_void) =
                std::mem::transmute(previous);
            handler(number, info, context);
        } else {
            let handler: extern "C" fn(i32) = std::mem::transmute(previous);
            handler(number);
        }
    }
}

/// Whether `signal` was ignored before the runtime handled it: the default end of the program
/// leaves it so (a shell starts background jobs with SIGINT ignored).
pub(super) fn ignored(signal: Signal) -> Result<bool, HostError> {
    if let Some(previous) = SAVED.lock().unwrap_or_else(|error| error.into_inner())[signal.index()]
    {
        return Ok(previous.sa_sigaction == libc::SIG_IGN);
    }
    // SAFETY: only reads the disposition into a zeroed record.
    unsafe {
        let mut current = std::mem::zeroed::<libc::sigaction>();
        if libc::sigaction(number(signal), std::ptr::null(), &mut current) == -1 {
            return Err(from_io(io::Error::last_os_error()));
        }
        Ok(current.sa_sigaction == libc::SIG_IGN)
    }
}

/// Puts back the default action of `signal` and sends it to the process (`shutdown.rs`).
pub(super) fn exit_by_signal(signal: Signal) -> ! {
    let number = number(signal);
    // SAFETY: plain calls; the process is meant to end here.
    unsafe {
        let mut action = std::mem::zeroed::<libc::sigaction>();
        action.sa_sigaction = libc::SIG_DFL;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(number, &action, std::ptr::null_mut());
        let mut set = std::mem::zeroed::<libc::sigset_t>();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, number);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
        libc::raise(number);
    }
    // Only if the signal did not end it
    std::process::exit(128 + number)
}

/// Async-signal-safe: passes `signal` to the dispatcher.
fn notify(signal: Signal) {
    let fd = PIPE_FD.load(Ordering::Acquire);
    if fd < 0 {
        return;
    }
    // SAFETY: the write end stays open for the life of the process.
    if !unsafe { write_byte(fd, signal.index() as u8) } {
        // A full pipe already has a wakeup for the dispatcher, which reads the flag after it.
        OVERFLOW[signal.index()].store(true, Ordering::Release);
    }
}

/// Called by the SIGCHLD handler of the child watcher. Async-signal-safe.
pub(crate) fn notify_child() {
    if watched(Signal::Chld) {
        notify(Signal::Chld);
    }
}

/// Writes `byte` to the nonblocking `fd`, keeping `errno` as it was; false if it could not
/// (a full pipe). Async-signal-safe.
///
/// # Safety
///
/// `fd` must be open.
pub(crate) unsafe fn write_byte(fd: i32, byte: u8) -> bool {
    // SAFETY: errno is thread-local, and write is async-signal-safe. Save errno so a signal
    // arriving during an unrelated OS call cannot change its error.
    unsafe {
        let errno = errno_ptr();
        let saved = *errno;
        let written = loop {
            let result = libc::write(fd, (&raw const byte).cast(), 1);
            if result >= 0 || *errno != libc::EINTR {
                break result == 1;
            }
        };
        *errno = saved;
        written
    }
}

unsafe fn errno_ptr() -> *mut libc::c_int {
    // libc exposes the errno location using the platform's usual accessor.
    #[cfg(any(target_os = "illumos", target_os = "solaris"))]
    use libc::___errno as errno;
    #[cfg(any(
        target_os = "android",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "cygwin",
        target_os = "nuttx"
    ))]
    use libc::__errno as errno;
    #[cfg(any(
        target_os = "linux",
        target_os = "hurd",
        target_os = "dragonfly",
        target_os = "emscripten"
    ))]
    use libc::__errno_location as errno;
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    use libc::__error as errno;
    #[cfg(target_os = "nto")]
    use libc::__get_errno_ptr as errno;
    #[cfg(target_os = "aix")]
    use libc::_Errno as errno;
    #[cfg(target_os = "haiku")]
    use libc::_errnop as errno;
    // SAFETY: returns the location for the calling thread.
    unsafe { errno() }
}

/// Ignores SIGPIPE if it has its default action, as when C code embeds the runtime
/// (`docs/design/process.md` 6.5): a write to a closed pipe then fails with `EPIPE`. A handler
/// the embedder installed stays. Children get the default back when they start.
pub(crate) fn ignore_sigpipe() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: reads the disposition, and replaces it only while it is the default.
    ONCE.call_once(|| unsafe {
        let mut current = std::mem::zeroed::<libc::sigaction>();
        if libc::sigaction(libc::SIGPIPE, std::ptr::null(), &mut current) == 0
            && current.sa_sigaction == libc::SIG_DFL
        {
            let mut action = std::mem::zeroed::<libc::sigaction>();
            action.sa_sigaction = libc::SIG_IGN;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGPIPE, &action, std::ptr::null_mut());
        }
    });
}

#[cfg(test)]
pub(super) fn set_previous(index: usize, handler: usize, flags: i32) {
    PREVIOUS_HANDLER[index].store(handler, Ordering::Relaxed);
    PREVIOUS_FLAGS[index].store(flags, Ordering::Relaxed);
}

#[cfg(test)]
pub(super) fn call_handler(number: i32) {
    handler(number, std::ptr::null_mut(), std::ptr::null_mut());
}
