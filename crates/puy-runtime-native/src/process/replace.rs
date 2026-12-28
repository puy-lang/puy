//! Another program in the place of this process (`TCommand.Exec`;
//! `docs/design/linux-containers.md` 4). The `exec` runs on a thread of its own. On Linux that
//! thread alone gets the privileges, the working directory and the standard streams of the
//! program, so the rest of the process is as it was when the `exec` fails. Elsewhere, and where
//! Linux refuses the thread its own descriptors, they are put back.

use super::unix::{Credentials, Settings, null_stdio};
use super::*;

use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use puy_host::StdioSpec;

/// Returns only the failure.
pub(super) fn replace(spec: SpawnSpec, program: &Path, dir: Option<&Path>) -> HostError {
    // The signals and, except on Linux, all else that changes belong to the process: one at a time
    static REPLACING: Mutex<()> = Mutex::new(());
    // Before the lock: to open a FIFO may take long
    let (mut command, end) = match prepare(spec, program, dir) {
        Ok(prepared) => prepared,
        Err(error) => return error,
    };
    let _replacing = REPLACING.lock().unwrap_or_else(|error| error.into_inner());
    let _ = io::stdout().flush();
    crate::terminal::hand_over(|| {
        let kept = Kept::now();
        let failure = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("puy-exec".into())
                .spawn_scoped(scope, || {
                    let shared = match separate_thread() {
                        true => None,
                        false => match Shared::now() {
                            Ok(shared) => Some(shared),
                            Err(error) => return (error, None),
                        },
                    };
                    // Also puts back the default action of SIGPIPE for the program
                    (command.exec(), shared)
                })
                .map(|thread| thread.join().expect("the exec does not panic"))
        });
        kept.restore();
        match failure {
            Ok((error, shared)) => {
                if let Some(shared) = shared {
                    shared.restore();
                }
                end.error(&error)
            }
            Err(error) => from_io(error),
        }
    })
}

fn prepare(
    spec: SpawnSpec,
    program: &Path,
    dir: Option<&Path>,
) -> Result<(Command, End), HostError> {
    let mut env = spec.env;
    crate::net::passed::set_var(&mut env, &[]);
    let settings = Settings {
        program: program.to_owned(),
        name: spec.program,
        args: spec.args,
        env,
        dir: spec.dir,
        credentials: spec.user.map(Credentials::of).transpose()?,
        new_process_group: false,
        kill_on_parent_exit: false,
    };
    let mut command = Command::new(program);
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    let mut streams = Vec::new();
    for (index, mode) in spec.stdio.into_iter().enumerate() {
        streams.push(match mode {
            StdioSpec::Inherit => Stdio::inherit(),
            StdioSpec::Null => null_stdio(index == 0)?.into(),
            StdioSpec::File { path, append } => open_stdio(&path, index == 0, append)?.into(),
            StdioSpec::Pipe | StdioSpec::Handle(_) | StdioSpec::Stdout => {
                return Err(HostError::new(
                    HostErrorKind::InvalidOperation,
                    "the standard streams of a replaced program are only inherited, null or files",
                ));
            }
        });
    }
    let mut streams = streams.into_iter();
    for set in [Command::stdin, Command::stdout, Command::stderr] {
        set(&mut command, streams.next().expect("three streams"));
    }
    let end = End::of(&mut command, spec.linux.as_deref(), settings)?;
    Ok((command, end))
}

#[cfg(target_os = "linux")]
use super::confined::separate_thread;

/// Only Linux can give a thread a working directory and descriptors of its own.
#[cfg(not(target_os = "linux"))]
fn separate_thread() -> bool {
    false
}

/// What the `exec` changes for the whole process on every system.
struct Kept {
    sigpipe: libc::sigaction,
    #[cfg(target_os = "linux")]
    dumpable: super::confined::Dumpable,
}

impl Kept {
    fn now() -> Self {
        // SAFETY: only reads the disposition, into a zeroed record.
        let sigpipe = unsafe {
            let mut action = std::mem::zeroed();
            libc::sigaction(libc::SIGPIPE, std::ptr::null(), &mut action);
            action
        };
        Self {
            sigpipe,
            #[cfg(target_os = "linux")]
            dumpable: super::confined::Dumpable::now(),
        }
    }

    fn restore(self) {
        // SAFETY: the record is the one the system gave.
        unsafe { libc::sigaction(libc::SIGPIPE, &self.sigpipe, std::ptr::null_mut()) };
        #[cfg(target_os = "linux")]
        self.dumpable.restore();
    }
}

/// The working directory and the standard streams, for a thread that shares them with the others.
struct Shared {
    /// Open, as its path may change; the path where the directory cannot be opened.
    dir: Result<fs::File, Option<PathBuf>>,
    /// `None` for a stream that is closed.
    streams: [Option<OwnedFd>; 3],
}

impl Shared {
    fn now() -> io::Result<Self> {
        let mut streams = [None, None, None];
        for (stream, copy) in streams.iter_mut().enumerate() {
            // SAFETY: fcntl with integers; a new descriptor it returns is owned here.
            *copy = unsafe {
                match libc::fcntl(stream as RawFd, libc::F_DUPFD_CLOEXEC, 3) {
                    -1 => match io::Error::last_os_error() {
                        error if error.raw_os_error() == Some(libc::EBADF) => None,
                        error => return Err(error),
                    },
                    fd => Some(OwnedFd::from_raw_fd(fd)),
                }
            };
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        // Needs no permission to read the directory
        #[cfg(target_os = "linux")]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_PATH);
        Ok(Self {
            dir: options.open(".").map_err(|_| std::env::current_dir().ok()),
            streams,
        })
    }

    fn restore(self) {
        match &self.dir {
            // SAFETY: an open descriptor.
            Ok(dir) => unsafe {
                libc::fchdir(dir.as_raw_fd());
            },
            Err(Some(path)) => {
                // Without it, the directory was removed meanwhile
                let _ = std::env::set_current_dir(path);
            }
            Err(None) => {}
        }
        for (stream, copy) in self.streams.iter().enumerate() {
            // SAFETY: integers only. A stream that was closed is closed again.
            unsafe {
                match copy {
                    Some(copy) => libc::dup2(copy.as_raw_fd(), stream as RawFd),
                    None => libc::close(stream as RawFd),
                };
            }
        }
    }
}

/// What tells the failure of an `exec`.
#[cfg(target_os = "linux")]
struct End(super::confined::FailedStep);

#[cfg(target_os = "linux")]
impl End {
    fn of(
        command: &mut Command,
        linux: Option<&puy_host::LinuxStart>,
        settings: Settings,
    ) -> Result<Self, HostError> {
        let none = puy_host::LinuxStart::default();
        let steps = super::confined::Replacement::new(linux.unwrap_or(&none), &settings)?;
        Ok(Self(steps.configure(command)))
    }

    fn error(&self, error: &io::Error) -> HostError {
        self.0.error(error)
    }
}

/// What tells the failure of an `exec`, or ends the process: a change of the user counts for all
/// of it, and cannot be taken back.
#[cfg(not(target_os = "linux"))]
struct End {
    program: String,
    progress: Arc<std::sync::atomic::AtomicU8>,
}

#[cfg(not(target_os = "linux"))]
impl End {
    const GROUPS: u8 = 1;
    const USER: u8 = 2;
    const DONE: u8 = 3;

    fn of(
        command: &mut Command,
        _linux: Option<&puy_host::LinuxStart>,
        mut settings: Settings,
    ) -> Result<Self, HostError> {
        use std::sync::atomic::{AtomicU8, Ordering};

        let end = Self {
            program: settings.name.clone(),
            progress: Arc::new(AtomicU8::new(0)),
        };
        if let Some(user) = settings.credentials.take() {
            check_executable(&settings.program, &user)?;
            let progress = Arc::clone(&end.progress);
            // SAFETY: for `Command::exec`, where no `fork` limits what the closure may do.
            unsafe {
                command.pre_exec(move || {
                    progress.store(Self::GROUPS, Ordering::Relaxed);
                    user.set_groups()?;
                    progress.store(Self::USER, Ordering::Relaxed);
                    user.set_ids()?;
                    progress.store(Self::DONE, Ordering::Relaxed);
                    Ok(())
                })
            };
        }
        settings.configure(command);
        Ok(end)
    }

    fn error(&self, error: &io::Error) -> HostError {
        let error = match self.progress.load(std::sync::atomic::Ordering::Relaxed) {
            0 => return HostError::from_io(error),
            Self::GROUPS => return HostError::at_step("cannot set the groups", error),
            Self::USER => HostError::at_step("cannot change the user", error),
            _ => HostError::from_io(error),
        };
        eprintln!("puy: cannot start `{}`: {}", self.program, error.message);
        crate::terminal::restore_at_exit();
        std::process::exit(127)
    }
}

/// Finds before the change to `user` what would fail after it, from the permission bits that count
/// for that user.
#[cfg(not(target_os = "linux"))]
fn check_executable(program: &Path, user: &Credentials) -> Result<(), HostError> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(program).map_err(from_io)?;
    let bits = if user.uid == 0 {
        0o111
    } else if metadata.uid() == user.uid {
        0o100
    } else if metadata.gid() == user.gid || user.groups.contains(&metadata.gid()) {
        0o010
    } else {
        0o001
    };
    if metadata.is_file() && metadata.mode() & bits != 0 {
        return Ok(());
    }
    Err(from_io(io::Error::from_raw_os_error(libc::EACCES)))
}
