//! Windows: an open process handle keeps the id from being used again.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;

use puy_host::{HostError, KillHow, OpenedProcess, ProcessDetails};
use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetProcessId, GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW,
};

use super::super::windows::{ends_within, terminate};
use super::{file_name, not_found};

/// The UNIX epoch in the 100 ns units of a FILETIME, which counts from 1601.
const UNIX_EPOCH: i64 = 116_444_736_000_000_000;

/// The longest path of a program, in UTF-16 units.
const PATH_SIZE: usize = 32768;

pub(super) struct Opened {
    pid: u32,
    handle: OwnedHandle,
    created: i64,
    start_id: String,
}

impl Opened {
    pub(super) fn open(pid: u32) -> Result<Self, HostError> {
        let handle = open_handle(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE)
            .map_err(|error| match error.raw_os_error() {
                Some(code) if code == ERROR_INVALID_PARAMETER as i32 => not_found(),
                _ => HostError::from_io(&error),
            })?;
        // OpenProcess ignores the lowest bits of the id
        // SAFETY: the handle is open and may query the process.
        if unsafe { GetProcessId(handle.as_raw_handle()) } != pid || has_ended(&handle)? {
            return Err(not_found());
        }
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: the handle is open, and the four times are writable.
        if unsafe { GetProcessTimes(handle.as_raw_handle(), created, exited, kernel, user) } == 0 {
            return Err(HostError::from_io(&io::Error::last_os_error()));
        }
        let created = (i64::from(created.dwHighDateTime) << 32) | i64::from(created.dwLowDateTime);
        Ok(Self {
            pid,
            handle,
            created,
            start_id: created.to_string(),
        })
    }
}

impl OpenedProcess for Opened {
    fn start_id(&self) -> &str {
        &self.start_id
    }

    fn started(&self) -> i64 {
        (self.created - UNIX_EPOCH) * 100
    }

    fn is_running(&mut self) -> Result<bool, HostError> {
        Ok(!has_ended(&self.handle)?)
    }

    fn details(&mut self) -> Result<ProcessDetails, HostError> {
        let entry = snapshot_entry(self.pid)?;
        if !self.is_running()? {
            return Err(not_found());
        }
        let (parent, listed_name) = entry.ok_or_else(not_found)?;
        Ok(ProcessDetails {
            parent,
            name: program_name(&self.handle).unwrap_or(listed_name),
        })
    }

    fn kill(&mut self, how: KillHow) -> Result<(), HostError> {
        match how {
            KillHow::Kill => {}
            KillHow::Terminate => {
                return Err(HostError::unsupported(
                    "only Kill can stop a process by its ID on Windows",
                ));
            }
            KillHow::Signal(_) => {
                return Err(HostError::unsupported(
                    "signals are not supported on Windows",
                ));
            }
        }
        if has_ended(&self.handle)? {
            return Ok(());
        }
        crate::pool::stir();
        // `handle` keeps the id, so this opens the same process, now with the right to end it
        match open_handle(self.pid, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE) {
            Ok(process) => terminate(&process),
            Err(_) if has_ended(&self.handle)? => Ok(()),
            Err(error) => Err(HostError::from_io(&error)),
        }
    }
}

fn open_handle(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> io::Result<OwnedHandle> {
    // SAFETY: OpenProcess takes integers and returns a new handle or null.
    let handle = unsafe { OpenProcess(access, 0, pid) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle is new and has no other owner.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn has_ended(handle: &OwnedHandle) -> Result<bool, HostError> {
    ends_within(handle, 0)
}

/// The parent and the name of the process `pid` in a snapshot of all processes.
fn snapshot_entry(pid: u32) -> Result<Option<(u32, String)>, HostError> {
    // SAFETY: the call takes integers and returns a new handle or INVALID_HANDLE_VALUE.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(HostError::from_io(&io::Error::last_os_error()));
    }
    // SAFETY: the handle is new and has no other owner.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the snapshot is open, and the entry is writable with its size set.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        if entry.th32ProcessID == pid {
            let name = &entry.szExeFile;
            let end = name
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(name.len());
            return Ok(Some((
                entry.th32ParentProcessID,
                String::from_utf16_lossy(&name[..end]),
            )));
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    Ok(None)
}

fn program_name(handle: &OwnedHandle) -> Option<String> {
    let mut path = vec![0_u16; PATH_SIZE];
    let mut size = path.len() as u32;
    // SAFETY: the handle is open, and the buffer is writable with the size given.
    let ok = unsafe {
        QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut size)
    };
    if ok == 0 {
        return None;
    }
    file_name(&PathBuf::from(OsString::from_wide(&path[..size as usize])))
}
