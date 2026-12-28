//! macOS: the start time that the kernel keeps is compared right before each signal, which
//! leaves a short gap between the comparison and the signal.

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use puy_host::{HostError, HostErrorKind, KillHow, OpenedProcess, ProcessDetails};

use super::super::unix::{signal_error, signal_number};
use super::{file_name, not_found};

pub(super) struct Opened {
    pid: libc::pid_t,
    start: Start,
    start_id: String,
}

/// The wall clock when the process started: seconds and microseconds.
type Start = (i64, i32);

impl Opened {
    pub(super) fn open(pid: u32) -> Result<Self, HostError> {
        let pid = libc::pid_t::try_from(pid).map_err(|_| not_found())?;
        let info = read_info(pid)?;
        Ok(Self {
            pid,
            start: info.start,
            start_id: format!("{}.{:06}", info.start.0, info.start.1),
        })
    }

    /// The process's record; `NotFound` once it has ended, even if its id is used again.
    fn info(&self) -> Result<Info, HostError> {
        let info = read_info(self.pid)?;
        if info.start != self.start {
            return Err(not_found());
        }
        Ok(info)
    }
}

impl OpenedProcess for Opened {
    fn start_id(&self) -> &str {
        &self.start_id
    }

    fn started(&self) -> i64 {
        self.start.0 * 1_000_000_000 + i64::from(self.start.1) * 1000
    }

    fn is_running(&mut self) -> Result<bool, HostError> {
        match self.info() {
            Ok(_) => Ok(true),
            Err(error) if error.kind == HostErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn details(&mut self) -> Result<ProcessDetails, HostError> {
        let info = self.info()?;
        let name = program_name(self.pid).unwrap_or(info.name);
        // The id may have gone to another process before the path was read
        self.info()?;
        Ok(ProcessDetails {
            parent: info.parent,
            name,
        })
    }

    fn kill(&mut self, how: KillHow) -> Result<(), HostError> {
        if !self.is_running()? {
            return Ok(());
        }
        crate::pool::stir();
        // SAFETY: kill takes integers; the pid is positive.
        if unsafe { libc::kill(self.pid, signal_number(how)) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        Err(signal_error(error))
    }
}

struct Info {
    start: Start,
    parent: u32,
    name: String,
}

// The fields used of `struct kinfo_proc` in <sys/sysctl.h> (64-bit), which the libc crate lacks.
const INFO_SIZE: usize = 648;
const START_SECONDS: usize = 0;
const START_MICROS: usize = 8;
const STATE: usize = 36;
const NAME: usize = 243;
const NAME_SIZE: usize = 17;
const PARENT: usize = 560;

/// Reads the record of a running process. `sysctl` gives it for the processes of every user.
fn read_info(pid: libc::pid_t) -> Result<Info, HostError> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut record = [0_u8; INFO_SIZE];
    let mut size = record.len();
    // SAFETY: the name has the length given, and the record and its size are writable.
    let result = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            record.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if result == -1 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Err(not_found());
        }
        return Err(HostError::from_io(&error));
    }
    // No record: there is no such process
    if size != INFO_SIZE || u32::from(record[STATE]) == libc::SZOMB {
        return Err(not_found());
    }
    let word = |at: usize| -> [u8; 4] {
        record[at..at + 4]
            .try_into()
            .expect("a range of four bytes")
    };
    let seconds = record[START_SECONDS..START_SECONDS + 8]
        .try_into()
        .expect("a range of eight bytes");
    let name = &record[NAME..NAME + NAME_SIZE];
    let end = name.iter().position(|&byte| byte == 0).unwrap_or(NAME_SIZE);
    Ok(Info {
        start: (
            i64::from_ne_bytes(seconds),
            i32::from_ne_bytes(word(START_MICROS)),
        ),
        parent: u32::from_ne_bytes(word(PARENT)),
        name: String::from_utf8_lossy(&name[..end]).into_owned(),
    })
}

fn program_name(pid: libc::pid_t) -> Option<String> {
    let mut path = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is writable and has the size given.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    let length = usize::try_from(length).ok().filter(|&length| length > 0)?;
    file_name(Path::new(OsStr::from_bytes(&path[..length])))
}
