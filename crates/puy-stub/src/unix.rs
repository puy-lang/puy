//! Starting the runtime on Linux and macOS: in this process, with the arguments of this process
//! (`argv[0]` included), so that the process and its number stay those the user started.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::Path;

use puy_host::payload::bundle;

use crate::{Attached, Failure, cache};

/// Starts the runtime of `attached`; returns only when it cannot.
pub fn start(attached: Attached, exe: &str) -> Failure {
    #[cfg(target_os = "linux")]
    {
        linux(attached, exe)
    }
    #[cfg(not(target_os = "linux"))]
    {
        set_payload_from(None, exe);
        match cache::dir()
            .and_then(|dir| cache::runtime(&dir, &attached, || crate::unpack(&attached)))
        {
            Ok(path) => run(&path),
            Err(f) => f,
        }
    }
}

/// Tells the runtime where its program is (`PUY_PAYLOAD_FROM`).
fn set_payload_from(fd: Option<i32>, exe: &str) {
    // SAFETY: the stub runs on one thread, so nothing reads the environment meanwhile.
    unsafe { std::env::set_var(bundle::PAYLOAD_FROM, bundle::payload_from(fd, exe)) };
}

/// Runs the runtime at `path` in this process; returns only when it cannot.
fn run(path: &Path) -> Failure {
    let mut args = std::env::args_os();
    let argv0 = args.next().unwrap_or_else(|| OsString::from(path));
    let e = std::process::Command::new(path)
        .arg0(argv0)
        .args(args)
        .exec();
    cache::cannot_run(format!(
        "cannot run `{}`: {}",
        path.display(),
        puy_host::HostError::from_io(&e).fixed_text()
    ))
}

/// Linux: the runtime unpacked at every start into memory and run from there (no file is
/// written), or from the cache where the memory cannot be run (`vm.memfd_noexec`). The stub's
/// own file stays open for the runtime, which reads the program from it.
#[cfg(target_os = "linux")]
fn linux(attached: Attached, exe: &str) -> Failure {
    use std::os::fd::AsRawFd;
    let runtime = match crate::unpack(&attached) {
        Ok(runtime) => runtime,
        Err(f) => return f,
    };
    let file = attached.file.as_ref().expect("the stub's file on Linux");
    let fd = file.as_raw_fd();
    // SAFETY: `fd` is the open descriptor of `file`; clearing `FD_CLOEXEC` only keeps it open
    // across `exec`.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, 0) } == -1 {
        let e = std::io::Error::last_os_error();
        return Failure::start(format!(
            "cannot pass the program to the runtime: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        ));
    }
    set_payload_from(Some(fd), exe);
    // Only an error comes back; then the cache, and when that fails too, the reason the memory
    // could not be used goes first among the notes
    let in_memory = run_in_memory(&runtime);
    let failure = match cache::dir().and_then(|dir| cache::runtime(&dir, &attached, || Ok(runtime)))
    {
        Ok(path) => run(&path),
        Err(f) => f,
    };
    match failure {
        Failure::Start(why, mut notes) => {
            notes.insert(
                0,
                format!(
                    "the runtime cannot run from memory here ({}), so it is unpacked into a folder",
                    puy_host::HostError::from_io(&in_memory).fixed_text()
                ),
            );
            Failure::Start(why, notes)
        }
        f => f,
    }
}

/// Runs `runtime` from a file in memory (`memfd_create` and `fexecve`); returns only when it
/// cannot.
#[cfg(target_os = "linux")]
fn run_in_memory(runtime: &[u8]) -> std::io::Error {
    use std::ffi::CString;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    let name = c"puy-runtime";
    // `MFD_EXEC` asks for a file that can run where the kernel makes them not by default; a
    // kernel older than the flag refuses it, and then makes them so without it
    // SAFETY: `name` is a C string; the flags are those of `memfd_create(2)`.
    let mut fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC | libc::MFD_EXEC) };
    if fd == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINVAL) {
        // SAFETY: as above
        fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
    }
    if fd == -1 {
        return std::io::Error::last_os_error();
    }
    // SAFETY: `fd` was just created and is owned by nothing else.
    let mut memory = unsafe { std::fs::File::from_raw_fd(fd) };
    if let Err(e) = memory.write_all(runtime) {
        return e;
    }
    let c = |s: &std::ffi::OsStr| CString::new(s.as_bytes()).ok();
    let Some(argv) = std::env::args_os()
        .map(|a| c(&a))
        .collect::<Option<Vec<_>>>()
    else {
        return std::io::Error::from(std::io::ErrorKind::InvalidInput);
    };
    let Some(envp) = std::env::vars_os()
        .map(|(k, v)| {
            let mut pair = k;
            pair.push("=");
            pair.push(v);
            c(&pair)
        })
        .collect::<Option<Vec<_>>>()
    else {
        return std::io::Error::from(std::io::ErrorKind::InvalidInput);
    };
    let pointers = |v: &[CString]| {
        v.iter()
            .map(|s| s.as_ptr())
            .chain(std::iter::once(std::ptr::null()))
            .collect::<Vec<_>>()
    };
    let (argv_p, envp_p) = (pointers(&argv), pointers(&envp));
    // SAFETY: `memory` is open; `argv_p` and `envp_p` are arrays of C strings ended by null,
    // which live until the call returns (it returns only on failure).
    unsafe { libc::fexecve(memory.as_raw_fd(), argv_p.as_ptr(), envp_p.as_ptr()) };
    std::io::Error::last_os_error()
}
