//! Processes found by their id (`docs/design/process.md` 5.5). Each system has its own way to
//! stay with the process it found when the id is used again: a pidfd or the start time on Linux,
//! the start time on macOS, a process handle on Windows.

use puy_host::{HostError, HostErrorKind, OpenedProcess};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::open_pidfd;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(windows)]
use windows as system;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(super) fn open(pid: u32) -> Result<Box<dyn OpenedProcess>, HostError> {
    Ok(Box::new(system::Opened::open(pid)?))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(super) fn open(_pid: u32) -> Result<Box<dyn OpenedProcess>, HostError> {
    Err(HostError::unsupported(
        "opening a process by its ID is not supported on this system",
    ))
}

#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    allow(dead_code)
)]
fn not_found() -> HostError {
    HostError::new(HostErrorKind::NotFound, "no such process")
}

/// The file name at the end of the path of a program.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn file_name(path: &std::path::Path) -> Option<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    use puy_host::KillHow;

    /// A child that runs until it is stopped, at the latest when this goes.
    pub(super) struct Sleeper(pub Child);

    impl Sleeper {
        pub fn start() -> Self {
            #[cfg(unix)]
            let mut command = Command::new("sleep");
            #[cfg(unix)]
            command.arg("600");
            #[cfg(windows)]
            let mut command = Command::new("ping");
            #[cfg(windows)]
            command.args(["-n", "600", "127.0.0.1"]);
            command.stdin(Stdio::null()).stdout(Stdio::null());
            Self(command.spawn().unwrap())
        }
    }

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    // The start id is the same each time a process is opened, and differs between processes.
    #[test]
    fn start_id_names_the_process() {
        let pid = std::process::id();
        // Linux counts the start in ticks of 10 ms, so only the pair with the pid is unique
        std::thread::sleep(std::time::Duration::from_millis(50));
        let child = Sleeper::start();
        let own = open(pid).unwrap();
        let again = open(pid).unwrap();
        let other = open(child.0.id()).unwrap();
        assert_eq!(own.start_id(), again.start_id());
        assert_ne!(own.start_id(), other.start_id());
        assert!(own.started() <= other.started());
    }

    // The start is on the wall clock, to about the ticks of 10 ms that Linux counts.
    #[test]
    fn started_is_the_time_of_the_start() {
        let now = || {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap();
            time.as_nanos() as i64
        };
        let slack = 1_000_000_000;
        let before = now();
        let child = Sleeper::start();
        let after = now();
        let started = open(child.0.id()).unwrap().started();
        assert!(
            (before - slack..=after + slack).contains(&started),
            "{before} {started} {after}"
        );
    }

    // The details name the parent and the program, and are gone with the process.
    #[test]
    fn details_until_the_end() {
        let mut child = Sleeper::start();
        let mut opened = open(child.0.id()).unwrap();
        let details = opened.details().unwrap();
        assert!(opened.is_running().unwrap());
        opened.kill(KillHow::Kill).unwrap();
        child.0.wait().unwrap();
        assert_eq!(details.parent, std::process::id());
        assert!(!details.name.is_empty() && !details.name.contains(['/', '\\']));
        assert!(!opened.is_running().unwrap());
        assert_eq!(opened.details().unwrap_err().kind, HostErrorKind::NotFound);
        // Nobody is left to stop: no error
        opened.kill(KillHow::Kill).unwrap();
        assert_eq!(
            open(child.0.id()).err().map(|error| error.kind),
            Some(HostErrorKind::NotFound)
        );
    }

    // An id out of the range of the system's is no process, and never a group or everybody.
    #[test]
    fn huge_ids_are_no_process() {
        for pid in [i32::MAX as u32, 1 << 31, u32::MAX] {
            assert_eq!(
                open(pid).err().map(|error| error.kind),
                Some(HostErrorKind::NotFound),
                "{pid}"
            );
        }
    }
}
