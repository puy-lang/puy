//! Linux: a pidfd stays with the process. Where the kernel or a seccomp filter has none, the
//! start time in `/proc/<pid>/stat` is compared right before each signal, which leaves a short
//! gap between the comparison and the signal.

use std::ffi::OsStr;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use puy_host::{
    EnterNamespaces, HostError, HostErrorKind, KillHow, Namespace, OpenedProcess, OwnedOsHandle,
    ProcessDetails,
};

use super::super::unix::{signal_error, signal_number};
use super::{file_name, not_found};

pub(super) struct Opened {
    pid: libc::pid_t,
    ticks: u64,
    start_id: String,
    started: i64,
    fd: Option<OwnedFd>,
}

impl Opened {
    pub(super) fn open(pid: u32) -> Result<Self, HostError> {
        Self::open_with(pid, has_pidfd())
    }

    fn open_with(pid: u32, pidfd: bool) -> Result<Self, HostError> {
        let pid = libc::pid_t::try_from(pid).map_err(|_| not_found())?;
        // The pidfd first: while it has not ended, what is read below is about its process
        let fd = if pidfd {
            Some(open_pidfd(pid).map_err(open_error)?)
        } else {
            None
        };
        let stat = read_stat(pid)?;
        if stat.ended || (fd.is_none() && !is_thread_group(pid)) {
            return Err(not_found());
        }
        if let Some(fd) = &fd
            && has_ended(fd)?
        {
            return Err(not_found());
        }
        Ok(Self {
            pid,
            ticks: stat.ticks,
            start_id: start_id(stat.ticks),
            started: started(stat.ticks),
            fd,
        })
    }

    /// The process's stat; `NotFound` once it has ended, even if its id is used again.
    fn stat(&self) -> Result<Stat, HostError> {
        let stat = read_stat(self.pid)?;
        if stat.ended || stat.ticks != self.ticks {
            return Err(not_found());
        }
        Ok(stat)
    }

    fn send(&self, signal: libc::c_int) -> io::Result<()> {
        let result = match &self.fd {
            Some(fd) => send_to_pidfd(fd, signal),
            // SAFETY: kill takes integers; the pid is positive.
            None => unsafe { libc::kill(self.pid, signal) }.into(),
        };
        if result == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl OpenedProcess for Opened {
    fn start_id(&self) -> &str {
        &self.start_id
    }

    fn started(&self) -> i64 {
        self.started
    }

    fn is_running(&mut self) -> Result<bool, HostError> {
        if let Some(fd) = &self.fd {
            return Ok(!has_ended(fd)?);
        }
        match self.stat() {
            Ok(_) => Ok(true),
            Err(error) if error.kind == HostErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn details(&mut self) -> Result<ProcessDetails, HostError> {
        let stat = self.stat()?;
        let name = program_name(self.pid).unwrap_or(stat.name);
        // The id may have gone to another process before the link was read
        if !self.is_running()? {
            return Err(not_found());
        }
        Ok(ProcessDetails {
            parent: stat.parent,
            name,
        })
    }

    fn kill(&mut self, how: KillHow) -> Result<(), HostError> {
        if self.fd.is_none() && !self.is_running()? {
            return Ok(());
        }
        crate::pool::stir();
        match self.send(signal_number(how)) {
            Err(error)
                if error.raw_os_error() == Some(libc::ESRCH)
                    // Someone else's zombie refuses the signal
                    || (error.raw_os_error() == Some(libc::EPERM) && !self.is_running()?) =>
            {
                Ok(())
            }
            result => result.map_err(signal_error),
        }
    }

    fn namespaces(&mut self, kinds: &[Namespace]) -> Result<EnterNamespaces, HostError> {
        let gone = |error: io::Error| match error.raw_os_error() {
            Some(libc::ENOENT | libc::ESRCH) => not_found(),
            _ => HostError::from_io(&error),
        };
        let handles = kinds
            .iter()
            .map(|&kind| {
                let name = super::super::confined::file_name(kind);
                let file = std::fs::File::open(format!("/proc/{}/ns/{name}", self.pid));
                let handle = OwnedOsHandle::Fd(file.map_err(gone)?.into());
                Ok((kind, Arc::new(handle)))
            })
            .collect::<Result<_, HostError>>()?;
        let groups_denied = kinds.contains(&Namespace::User)
            && std::fs::read(format!("/proc/{}/setgroups", self.pid))
                .is_ok_and(|text| text.starts_with(b"deny"));
        // The id may have gone to another process before the files were opened
        if !self.is_running()? {
            return Err(not_found());
        }
        Ok(EnterNamespaces {
            handles,
            groups_denied,
        })
    }
}

pub(in crate::process) fn open_pidfd(pid: libc::pid_t) -> io::Result<OwnedFd> {
    // SAFETY: pidfd_open takes a pid and flags, and returns a new descriptor (close-on-exec).
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor is new and has no other owner.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) })
}

fn open_error(error: io::Error) -> HostError {
    match error.raw_os_error() {
        // EINVAL and ENOENT: the id is the one of a thread that is not the first of its process
        Some(libc::ESRCH | libc::EINVAL | libc::ENOENT) => not_found(),
        _ => HostError::from_io(&error),
    }
}

fn send_to_pidfd(fd: &OwnedFd, signal: libc::c_int) -> libc::c_long {
    // SAFETY: the descriptor is open; a null siginfo means the one that kill sends.
    unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    }
}

/// Whether this system lets the process open a pidfd (Linux 5.3) and send a signal to it.
fn has_pidfd() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    if let Some(&has) = HAS.get() {
        return has;
    }
    // SAFETY: getpid has no preconditions.
    let probe = open_pidfd(unsafe { libc::getpid() }).and_then(|fd| {
        if send_to_pidfd(&fd, 0) == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    });
    match probe.map_err(|error| error.raw_os_error()) {
        // Out of descriptors or memory says nothing about the system: opening the process then
        // tells the error, and the next one looks again
        Err(Some(libc::EMFILE | libc::ENFILE | libc::ENOMEM)) => true,
        result => *HAS.get_or_init(|| result.is_ok()),
    }
}

/// The file name of the program of `pid`. `None` without the permission to read the link, and
/// for a kernel thread, which has none.
fn program_name(pid: libc::pid_t) -> Option<String> {
    let path = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let link = path.as_os_str().as_bytes();
    if link.starts_with(b"/memfd:") || link == b"/" {
        // A program that runs from memory, like a compressed one (`docs/spec/build.md` 7.3), or
        // from a mount of its own (`confined`): the link does not name the program, while the
        // first argument still does
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let program = line.split(|&byte| byte == 0).next()?;
        return file_name(Path::new(OsStr::from_bytes(program)));
    }
    let name = file_name(&path)?;
    Some(match name.strip_suffix(" (deleted)") {
        Some(name) => name.to_owned(),
        None => name,
    })
}

/// Whether the process of a pidfd has ended: it is then readable, also while it is a zombie.
fn has_ended(fd: &OwnedFd) -> Result<bool, HostError> {
    let mut poll = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        // SAFETY: `poll` is one writable record.
        let count = unsafe { libc::poll(&mut poll, 1, 0) };
        if count != -1 {
            return Ok(count > 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(HostError::from_io(&error));
        }
    }
}

/// What `/proc/<pid>/stat` says.
#[derive(Debug, PartialEq)]
struct Stat {
    name: String,
    /// A zombie whose threads have all ended.
    ended: bool,
    parent: u32,
    /// The start in clock ticks since the boot.
    ticks: u64,
}

fn read_stat(pid: libc::pid_t) -> Result<Stat, HostError> {
    match std::fs::read(format!("/proc/{pid}/stat")) {
        Ok(bytes) => parse_stat(&bytes)
            .ok_or_else(|| HostError::other("the process information in /proc is malformed")),
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                || error.raw_os_error() == Some(libc::ESRCH) =>
        {
            Err(missing(pid))
        }
        Err(error) => Err(HostError::from_io(&error)),
    }
}

/// Why `/proc` does not show the process `pid`.
fn missing(pid: libc::pid_t) -> HostError {
    // SAFETY: the signal 0 only checks that the process is there.
    let there = unsafe { libc::kill(pid, 0) } == 0
        || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    if !there {
        not_found()
    } else if Path::new("/proc/self/stat").exists() {
        // Mounted with `hidepid`
        HostError::new(
            HostErrorKind::PermissionDenied,
            "/proc does not show the process",
        )
    } else {
        HostError::unsupported("the process information (/proc) is not available on this system")
    }
}

fn parse_stat(bytes: &[u8]) -> Option<Stat> {
    // The name is in parentheses and may contain any byte, also parentheses and spaces
    let open = bytes.iter().position(|&byte| byte == b'(')?;
    let close = bytes.iter().rposition(|&byte| byte == b')')?;
    let name = String::from_utf8_lossy(bytes.get(open + 1..close)?).into_owned();
    let rest = std::str::from_utf8(&bytes[close + 1..]).ok()?;
    // The first of them is the third field of proc_pid_stat(5)
    let fields: Vec<&str> = rest.split_ascii_whitespace().collect();
    let field = |number: usize| fields.get(number - 3).copied();
    let threads: i64 = field(20)?.parse().ok()?;
    Some(Stat {
        name,
        // The first thread of a process is a zombie while the others still run
        ended: matches!(field(3)?, "Z" | "X" | "x") && threads <= 1,
        parent: field(4)?.parse().ok()?,
        ticks: field(22)?.parse().ok()?,
    })
}

/// Whether `pid` is the id of a process: `/proc` and `kill` also take the one of any thread.
fn is_thread_group(pid: libc::pid_t) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/status")).is_ok_and(|status| {
        status
            .lines()
            .find_map(|line| line.strip_prefix("Tgid:"))
            .is_some_and(|id| id.trim() == pid.to_string())
    })
}

/// The ticks count from the boot, so the id of the boot goes with them.
fn start_id(ticks: u64) -> String {
    match std::fs::read_to_string("/proc/sys/kernel/random/boot_id") {
        Ok(boot) => format!("{ticks}@{}", boot.trim()),
        Err(_) => ticks.to_string(),
    }
}

/// The wall clock at `ticks` after the boot, in nanoseconds since the UNIX epoch.
fn started(ticks: u64) -> i64 {
    // SAFETY: sysconf has no preconditions.
    let per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as i128;
    let boot = clock(libc::CLOCK_REALTIME) - clock(libc::CLOCK_BOOTTIME);
    let nanos = boot + i128::from(ticks) * 1_000_000_000 / per_second;
    i64::try_from(nanos).unwrap_or(0)
}

fn clock(id: libc::clockid_t) -> i128 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is writable. Both clocks exist on every supported kernel.
    unsafe { libc::clock_gettime(id, &mut time) };
    i128::from(time.tv_sec) * 1_000_000_000 + i128::from(time.tv_nsec)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::tests::Sleeper;
    use super::*;

    // A program names itself freely: the fields start after the last parenthesis.
    #[test]
    fn stat_with_parentheses_in_the_name() {
        let stat = b"42 (a) R 1 (b) S 7 42 42 0 -1 4194304 1 0 0 0 0 0 0 0 20 0 1 0 98765 0 0\n";
        assert_eq!(
            parse_stat(stat),
            Some(Stat {
                name: "a) R 1 (b".into(),
                ended: false,
                parent: 7,
                ticks: 98765,
            })
        );
    }

    // A zombie has ended, but not while other threads of its process run.
    #[test]
    fn zombies_end_with_their_last_thread() {
        for (threads, ended) in [(1, true), (2, false)] {
            let stat = format!("42 (a) Z 7 42 42 0 -1 0 1 0 0 0 0 0 0 0 20 0 {threads} 0 5 0 0\n");
            let stat = parse_stat(stat.as_bytes()).unwrap();
            assert_eq!(stat.ended, ended, "{threads}");
        }
    }

    // Without a pidfd, the start time tells that the process has ended, also as a zombie.
    #[test]
    fn start_time_stands_in_for_the_pidfd() {
        let mut child = Sleeper::start();
        let mut opened = Opened::open_with(child.0.id(), false).unwrap();
        assert!(opened.is_running().unwrap());
        assert_eq!(opened.details().unwrap().parent, std::process::id());
        opened.kill(KillHow::Kill).unwrap();
        // The child is not reaped yet: it becomes a zombie
        while opened.is_running().unwrap() {
            std::thread::yield_now();
        }
        assert!(Opened::open_with(child.0.id(), false).is_err());
        child.0.wait().unwrap();
        assert!(!opened.is_running().unwrap());
        opened.kill(KillHow::Kill).unwrap();
    }

    // A process that got the id of an ended one is not signaled.
    #[test]
    fn another_start_time_is_another_process() {
        let mut child = Sleeper::start();
        let mut opened = Opened::open_with(child.0.id(), false).unwrap();
        opened.ticks -= 1;
        opened.kill(KillHow::Kill).unwrap();
        let running = opened.is_running().unwrap();
        let details = opened.details().map_err(|error| error.kind);
        let left_alone = Opened::open_with(child.0.id(), false).is_ok();
        child.0.kill().unwrap();
        child.0.wait().unwrap();
        assert!(!running);
        assert_eq!(details, Err(HostErrorKind::NotFound));
        assert!(left_alone);
    }

    // A program that runs from a memory file is named by its first argument.
    #[test]
    fn programs_in_memory_have_the_name_of_their_first_argument() {
        // SAFETY: the name is a C string, and the call returns a new descriptor.
        let fd = unsafe { libc::memfd_create(c"hidden".as_ptr(), libc::MFD_CLOEXEC) };
        assert_ne!(fd, -1);
        // SAFETY: the descriptor is new and has no other owner.
        let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
        // Not a program like `sleep`: that of uutils ends at once when its file has another name
        let shell = std::fs::read("/bin/sh").unwrap();
        io::Write::write_all(&mut file, &shell).unwrap();
        // A file that is open for writing cannot be run
        let path = format!("/proc/self/fd/{fd}");
        let program = std::fs::File::open(&path).unwrap();
        drop(file);
        let mut command =
            std::process::Command::new(format!("/proc/self/fd/{}", program.as_raw_fd()));
        std::os::unix::process::CommandExt::arg0(&mut command, "/opt/app/sh");
        // It waits for a script from the pipe
        command.stdin(std::process::Stdio::piped());
        let in_time = |start: Instant| start.elapsed() < Duration::from_secs(30);
        let start = Instant::now();
        let mut child = loop {
            match command.spawn() {
                Ok(child) => break Sleeper(child),
                // A child that another test is starting may still have the writing descriptor. Linux
                // 6.18 does not count the one of `memfd_create`; others may
                Err(error)
                    if error.kind() == io::ErrorKind::ExecutableFileBusy && in_time(start) =>
                {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("the program did not start: {error}"),
            }
        };
        // The kernel sets the arguments a moment after the start that `spawn` waits for
        let pid = child.0.id();
        let read = |file: &str| std::fs::read(format!("/proc/{pid}/{file}"));
        let start = Instant::now();
        while read("cmdline").unwrap().is_empty() {
            // The arguments of a process that has ended are empty too
            if let Some(status) = child.0.try_wait().unwrap() {
                panic!("the program ended by itself: {status}");
            }
            if !in_time(start) {
                let state = ["stat", "wchan"]
                    .map(|file| read(file).map(|text| String::from_utf8_lossy(&text).into_owned()));
                // Not waited for: a process stuck in the kernel would hold up the message
                let _ = child.0.kill();
                std::mem::forget(child);
                panic!("the program has no arguments: {state:#?}");
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut opened = Opened::open(pid).unwrap();
        assert_eq!(opened.details().unwrap().name, "sh");
    }

    // Without the permission to signal a process, it can still be opened, and the error says so.
    #[test]
    fn signals_need_permission() {
        // SAFETY: geteuid has no preconditions.
        let user = unsafe { libc::geteuid() };
        // Only the process of another user refuses the signal, and never root's. In a container,
        // the process 1 may belong to the user of the test
        let owner = std::fs::metadata("/proc/1").unwrap();
        if user == 0 || std::os::unix::fs::MetadataExt::uid(&owner) == user {
            return;
        }
        for pidfd in [false, has_pidfd()] {
            let mut init = Opened::open_with(1, pidfd).unwrap();
            // The signal 0 only checks the permission
            let error = init.kill(KillHow::Signal(0)).unwrap_err();
            assert_eq!(error.kind, HostErrorKind::PermissionDenied, "{pidfd}");
        }
    }

    // The id of a thread that is not the first of its process is not a process.
    #[test]
    fn threads_are_no_process() {
        let (send, receive) = std::sync::mpsc::channel();
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            // SAFETY: gettid has no preconditions.
            send.send(unsafe { libc::syscall(libc::SYS_gettid) } as u32)
                .unwrap();
            let _ = stopped.recv();
        });
        let id = receive.recv().unwrap();
        for pidfd in [false, has_pidfd()] {
            let kind = Opened::open_with(id, pidfd).err().map(|error| error.kind);
            assert_eq!(kind, Some(HostErrorKind::NotFound), "{pidfd}");
        }
        drop(stop);
        thread.join().unwrap();
    }
}
