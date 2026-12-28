//! Starting the runtime on Linux and macOS: in this process, with the arguments of this process
//! (`argv[0]` included), so that the process and its number stay those the user started.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::Path;

use puy_host::payload::bundle;

use crate::{Attached, Failure};

/// Starts the runtime of `attached`; returns only when it cannot.
pub fn start(attached: Attached, exe: &str) -> Failure {
    #[cfg(target_os = "linux")]
    {
        linux(attached, exe)
    }
    #[cfg(not(target_os = "linux"))]
    {
        set_payload_from(&[], exe);
        from_cache(&attached)
    }
}

/// Tells the runtime where its program is (`PUY_PAYLOAD_FROM`).
fn set_payload_from(fds: &[i32], exe: &str) {
    // SAFETY: the stub runs on one thread, so nothing reads the environment meanwhile.
    unsafe { std::env::set_var(bundle::PAYLOAD_FROM, bundle::payload_from(fds, exe)) };
}

/// The arguments of the process that starts the runtime `runtime` (`argv[0]` first): those of
/// this process, after what tells the dynamic loader to start it, if one does. The loader of musl
/// has a name of its own, as it lists the libraries of a program when it is started as `ldd`, and
/// takes no library from `LD_PRELOAD`, which is for the libc of the system.
fn arguments(runtime: &Path, with_loader: bool) -> Vec<OsString> {
    let mut args = std::env::args_os();
    let argv0 = args.next().unwrap_or_else(|| OsString::from(runtime));
    let mut all = if with_loader {
        let options = ["puy-loader", "--preload=", "--argv0"];
        let mut all: Vec<OsString> = options.map(OsString::from).into();
        all.extend([argv0, runtime.into()]);
        all
    } else {
        vec![argv0]
    };
    all.extend(args);
    all
}

/// Runs the runtime of `attached` from the cache in this process; returns only when it cannot.
fn from_cache(attached: &Attached) -> Failure {
    let files = attached.cached(&attached.runtime).and_then(|runtime| {
        let loader = attached.loader.as_ref().map(|l| attached.cached(l));
        Ok((runtime, loader.transpose()?))
    });
    let (runtime, loader) = match files {
        Ok(files) => files,
        Err(f) => return f,
    };
    let args = arguments(&runtime, loader.is_some());
    let path = loader.unwrap_or(runtime);
    let e = std::process::Command::new(&path)
        .arg0(&args[0])
        .args(&args[1..])
        .exec();
    attached.cannot_run(&path, &e)
}

/// Linux: the runtime unpacked at every start into memory and run from there (no file is
/// written), or from the cache where the memory cannot be run (`vm.memfd_noexec`). The stub's
/// own file stays open for the runtime, which reads the program from it.
#[cfg(target_os = "linux")]
fn linux(attached: Attached, exe: &str) -> Failure {
    use std::os::fd::AsRawFd;
    let file = attached.file.as_ref().expect("the stub's file on Linux");
    if let Err(e) = keep_on_exec(file) {
        return Failure::start(format!(
            "cannot pass the program to the runtime: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        ));
    }
    // Only an error comes back; then the cache, and when that fails too, the reason the memory
    // could not be used goes first among the notes
    let in_memory = match run_in_memory(&attached, file, exe) {
        Ok(e) => e,
        Err(f) => return f,
    };
    set_payload_from(&[file.as_raw_fd()], exe);
    match from_cache(&attached) {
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

/// Keeps `file` open across `exec`.
#[cfg(target_os = "linux")]
fn keep_on_exec(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: the open descriptor of `file`; clearing `FD_CLOEXEC` only keeps it open.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, 0) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Runs the runtime of `attached` from a file in memory (`memfd_create` and `fexecve`), or its
/// loader from one, which maps the runtime from another; returns only when it cannot: `Ok` when
/// the cache may do, `Err` when the runtime is broken.
#[cfg(target_os = "linux")]
fn run_in_memory(
    attached: &Attached,
    file: &std::fs::File,
    exe: &str,
) -> Result<std::io::Error, Failure> {
    use std::ffi::CString;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;

    use crate::{Piece, Stored};

    let unpack = |piece: &Piece, name, executable| {
        // Before the file in memory, so that a broken runtime is said to be one everywhere
        let unpacked = match &piece.stored {
            Stored::Packed(_) => Some(attached.unpack(piece)?),
            Stored::Plain(_) => None,
        };
        Ok(
            puy_unpack::memory_file(name, executable).and_then(|mut memory| {
                match (&unpacked, &piece.stored) {
                    (None, Stored::Plain(at)) => {
                        puy_unpack::copy_range(file, *at, piece.content.len, &mut memory)?
                    }
                    (bytes, _) => std::io::Write::write_all(
                        &mut memory,
                        bytes.as_ref().expect("unpacked above"),
                    )?,
                }
                Ok(memory)
            }),
        )
    };
    let runtime = match unpack(&attached.runtime, c"puy-runtime", attached.loader.is_none())? {
        Ok(memory) => memory,
        Err(e) => return Ok(e),
    };
    let loader = match &attached.loader {
        None => None,
        Some(piece) => match unpack(piece, c"puy-loader", true)? {
            Ok(memory) => Some(memory),
            Err(e) => return Ok(e),
        },
    };
    let mut fds = vec![file.as_raw_fd()];
    if loader.is_some() {
        // The loader opens the runtime by its descriptor, and the runtime closes it
        if let Err(e) = keep_on_exec(&runtime) {
            return Ok(e);
        }
        fds.push(runtime.as_raw_fd());
    }
    set_payload_from(&fds, exe);
    let path = format!("/proc/self/fd/{}", runtime.as_raw_fd());
    let c = |s: &std::ffi::OsStr| CString::new(s.as_bytes()).ok();
    let argv: Option<Vec<CString>> = arguments(Path::new(&path), loader.is_some())
        .iter()
        .map(|a| c(a))
        .collect();
    let envp: Option<Vec<CString>> = std::env::vars_os()
        .map(|(k, v)| {
            let mut pair = k;
            pair.push("=");
            pair.push(v);
            c(&pair)
        })
        .collect();
    let (Some(argv), Some(envp)) = (argv, envp) else {
        return Ok(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    };
    let pointers = |v: &[CString]| {
        v.iter()
            .map(|s| s.as_ptr())
            .chain(std::iter::once(std::ptr::null()))
            .collect::<Vec<_>>()
    };
    let (argv_p, envp_p) = (pointers(&argv), pointers(&envp));
    let started = loader.as_ref().unwrap_or(&runtime);
    // SAFETY: `started` is open; `argv_p` and `envp_p` are arrays of C strings ended by null,
    // which live until the call returns (it returns only on failure).
    unsafe { libc::fexecve(started.as_raw_fd(), argv_p.as_ptr(), envp_p.as_ptr()) };
    Ok(std::io::Error::last_os_error())
}
