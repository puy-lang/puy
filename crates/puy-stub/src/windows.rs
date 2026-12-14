//! Starting the runtime on Windows: unpacked once into the cache and run as a child process with
//! the command line of this one, the same standard handles, and in a job that ends it when the
//! stub ends. The stub leaves Ctrl+C to the runtime and exits with its exit code.

use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Environment::GetCommandLineW;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessW, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
};
use windows_sys::core::BOOL;

use puy_host::payload::bundle;

use crate::{Attached, Failure, cache};

/// Starts the runtime of `attached` and exits with its exit code; returns only when it cannot
/// start.
pub fn start(attached: Attached, exe: &str) -> Failure {
    let path = match cache::dir()
        .and_then(|dir| cache::runtime(&dir, &attached, || crate::unpack(&attached)))
    {
        Ok(path) => path,
        Err(f) => return f,
    };
    // SAFETY: the stub runs on one thread, so nothing reads the environment meanwhile.
    unsafe { std::env::set_var(bundle::PAYLOAD_FROM, bundle::payload_from(None, exe)) };
    match run(&path) {
        Ok(code) => std::process::exit(code as i32),
        Err(e) => cache::cannot_run(format!(
            "cannot run `{}`: {}",
            path.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        )),
    }
}

/// Ignores Ctrl+C and Ctrl+Break in the stub: the runtime, in the same console, gets them and
/// ends the program, and the stub ends with it. Not inherited, unlike ignoring them with no
/// handler.
unsafe extern "system" fn ignore(event: u32) -> BOOL {
    BOOL::from(event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT)
}

/// Runs the runtime at `path` with the command line of the stub (so that its `ParamStr(0)` is
/// the stub's) and waits for it: its exit code.
fn run(path: &std::path::Path) -> std::io::Result<u32> {
    let last = std::io::Error::last_os_error;
    let application: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the calls below are given valid, null-ended strings, structures of the sizes they
    // ask for, and handles this process owns; every handle they return is closed or lives until
    // the process exits.
    unsafe {
        let line = GetCommandLineW();
        let mut length = 0;
        while *line.add(length) != 0 {
            length += 1;
        }
        // CreateProcessW may change the command line it is given: a copy
        let mut command_line: Vec<u16> = std::slice::from_raw_parts(line, length + 1).to_vec();

        let mut startup: STARTUPINFOW = std::mem::zeroed();
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        startup.dwFlags = STARTF_USESTDHANDLES;
        let mut std_handles = [null_mut(); 3];
        for (i, which) in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
            .into_iter()
            .enumerate()
        {
            let handle: HANDLE = GetStdHandle(which);
            if !handle.is_null() && handle as isize != -1 {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
            }
            std_handles[i] = handle;
        }
        startup.hStdInput = std_handles[0];
        startup.hStdOutput = std_handles[1];
        startup.hStdError = std_handles[2];

        // The job ends the runtime when the stub ends; the processes the runtime starts are
        // not in it, so they live as they would beside an executable that is not compressed
        let job = CreateJobObjectW(null(), null());
        if !job.is_null() {
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
        }
        SetConsoleCtrlHandler(Some(ignore), 1);

        let mut process: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(
            application.as_ptr(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_SUSPENDED,
            null(),
            null(),
            &startup,
            &mut process,
        ) == 0
        {
            return Err(last());
        }
        // Without the job (it could not be made or joined), the runtime still runs
        if !job.is_null() {
            AssignProcessToJobObject(job, process.hProcess);
        }
        ResumeThread(process.hThread);
        CloseHandle(process.hThread);
        WaitForSingleObject(process.hProcess, INFINITE);
        let mut code = 0u32;
        if GetExitCodeProcess(process.hProcess, &mut code) == 0 {
            return Err(last());
        }
        Ok(code)
    }
}
