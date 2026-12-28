//! Starts and reaps the runtime's children on one process-wide watcher thread.

use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::{Context, Poll, Waker};

use puy_host::{
    ByteStream, Child, ExitStatus, HostError, HostErrorKind, HostFuture, KillHow, SpawnSpec,
};

use crate::{Reactor, pipe::ChildPipe};

#[cfg(target_os = "linux")]
mod confined;
#[cfg(target_os = "linux")]
mod containers;
mod opened;
#[cfg(unix)]
mod replace;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
use windows as platform;

#[cfg(target_os = "linux")]
pub(crate) use containers::{change_container, mount_namespace};

type Job = Box<dyn FnOnce(&mut Children, &platform::Watcher) + Send>;
type Children = HashMap<u32, Registration>;
type Outcome = Result<ExitStatus, HostError>;

struct Registration {
    // Windows must keep the OS wait registered until the watcher collects the status.
    #[cfg(windows)]
    _wait: platform::RegisteredWait,
    kill_on_parent_exit: bool,
    child: Arc<ChildState>,
}

struct ChildState {
    pid: u32,
    new_process_group: bool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    outcome: Option<Outcome>,
    waiters: Vec<Arc<Mutex<Option<Waker>>>>,
    #[cfg(windows)]
    process: Option<std::os::windows::io::OwnedHandle>,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
}

impl ChildState {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// The watcher holds the same lock as Kill while collecting the status.
    #[cfg(unix)]
    fn reap(&self) -> bool {
        let mut state = self.lock();
        let Some(outcome) = platform::reap(self.pid, &mut state) else {
            return false;
        };
        Self::finish(state, outcome);
        true
    }

    #[cfg(unix)]
    fn finish_error(&self, error: HostError) {
        Self::finish(self.lock(), Err(error));
    }

    fn finish(mut state: MutexGuard<'_, State>, outcome: Outcome) {
        state.outcome = Some(outcome);
        let waiters = std::mem::take(&mut state.waiters);
        drop(state);
        for waiter in waiters {
            let waker = waiter
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }

    fn kill(&self, how: KillHow, group: bool) -> Result<(), HostError> {
        if group && !self.new_process_group {
            return Err(HostError::new(
                HostErrorKind::InvalidOperation,
                "the child was not started in a new process group",
            ));
        }
        if let KillHow::Signal(number) = how {
            platform::check_signal(number)?;
        }
        let state = self.lock();
        if state.outcome.is_some() {
            return Ok(());
        }
        platform::kill(self.pid, &state, how, group)
    }
}

struct Wait {
    child: Arc<ChildState>,
    waiter: Arc<Mutex<Option<Waker>>>,
    /// A wait for work outside the isolate until the child has ended.
    pending: Option<crate::pool::Pending>,
}

impl Future for Wait {
    type Output = Outcome;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let mut state = this.child.lock();
        if let Some(outcome) = &state.outcome {
            this.pending = None;
            return Poll::Ready(outcome.clone());
        }
        let mut waker = this
            .waiter
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if waker.is_none() {
            state.waiters.push(Arc::clone(&this.waiter));
        }
        *waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        let mut state = self.child.lock();
        if let Some(index) = state
            .waiters
            .iter()
            .position(|w| Arc::ptr_eq(w, &self.waiter))
        {
            state.waiters.swap_remove(index);
        }
        // Also release the waker if the watcher already took the list.
        self.waiter
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
    }
}

struct NativeChild {
    child: Arc<ChildState>,
    stdio: [Option<Box<dyn ByteStream>>; 3],
}

impl Child for NativeChild {
    fn pid(&self) -> u32 {
        self.child.pid
    }

    fn stdio(&mut self) -> [Option<Box<dyn ByteStream>>; 3] {
        std::mem::take(&mut self.stdio)
    }

    fn wait(&mut self) -> HostFuture<ExitStatus> {
        Box::pin(Wait {
            child: Arc::clone(&self.child),
            waiter: Arc::default(),
            pending: Some(crate::pool::Pending::new(crate::pool::Ends::Maybe)),
        })
    }

    fn try_wait(&mut self) -> Result<Option<ExitStatus>, HostError> {
        self.child.lock().outcome.clone().transpose()
    }

    fn kill(&mut self, how: KillHow, group: bool) -> Result<(), HostError> {
        // The child may now end soon: its wait is a fresh one again
        crate::pool::stir();
        self.child.kill(how, group)
    }
}

type Started = (Registration, [Option<ChildPipe>; 3]);

/// The process-wide watcher of the children, started the first time it is needed.
fn watcher() -> Result<&'static platform::Watcher, HostError> {
    static WATCHER: OnceLock<platform::Watcher> = OnceLock::new();
    static START: Mutex<()> = Mutex::new(());

    if let Some(watcher) = WATCHER.get() {
        return Ok(watcher);
    }
    let _start = START.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(watcher) = WATCHER.get() {
        return Ok(watcher);
    }
    let watcher = platform::Watcher::start()?;
    Ok(WATCHER.get_or_init(|| watcher))
}

/// Starts the child watcher, which installs the SIGCHLD handler on Unix.
#[cfg(unix)]
pub(crate) fn start_watcher() -> Result<(), HostError> {
    watcher().map(|_| ())
}

/// Finds the running process `pid`, whoever started it (`docs/design/process.md` 5.5).
pub(crate) fn open(pid: u32) -> Result<Box<dyn puy_host::OpenedProcess>, HostError> {
    opened::open(pid)
}

/// Sends the signal `number` to the process group `group`.
pub(crate) fn signal_group(group: u32, number: i32) -> Result<(), HostError> {
    platform::check_signal(number)?;
    // The group may be the one of a child, whose wait may now end soon
    crate::pool::stir();
    platform::signal_group(group, number)
}

/// Turns the reaping of orphans on or off for the whole process (`docs/design/process.md` 5.4).
/// While on, the watcher collects every exited child with `waitpid(-1)`: the runtime's children
/// still get their status, and the status of any other child is discarded (a child that an
/// extension started with `std::process::Command` may then fail to wait with `ECHILD`).
/// Windows has no zombies: the setting is only kept.
pub fn set_reap_orphans(on: bool) -> Result<(), HostError> {
    platform::set_reap_orphans(on)
}

/// Whether the reaping of orphans is on.
pub fn reaps_orphans() -> bool {
    platform::reaps_orphans()
}

/// Makes the process the subreaper of its orphaned descendants (Linux's
/// `PR_SET_CHILD_SUBREAPER`) and turns on the reaping of orphans. Other systems return
/// `Unsupported`.
pub fn become_subreaper() -> Result<(), HostError> {
    platform::become_subreaper()
}

/// On Linux, goes on with the start of a child that enters the mount namespace of a process, when
/// this program was started for it, and never returns then. Tells that this program can do so.
/// Called first in `main`, while the process has one thread.
pub fn continue_start() {
    puy_unpack::executable::claim();
    #[cfg(target_os = "linux")]
    confined::continue_start();
}

pub(crate) fn spawn(reactor: Rc<Reactor>, spec: SpawnSpec) -> HostFuture<Box<dyn Child>> {
    // Before the first child: the listeners a parent passed to this process are not for it.
    crate::net::passed::claim();
    Box::pin(async move {
        let (finish, done) = crate::pool::completion(crate::pool::Ends::Surely);
        watcher()?.submit(Box::new(move |children, watcher| {
            let started = invocation(&spec)
                .and_then(|(program, dir)| {
                    platform::spawn_child(watcher, spec, &program, dir.as_deref())
                })
                .map(|(registration, pipes)| {
                    let child = Arc::clone(&registration.child);
                    // Register before completing the request, even if the child has exited.
                    children.insert(child.pid, registration);
                    (child, pipes)
                });
            finish(started);
        }))?;
        let (child, pipes) = done.await?;
        let mut stdio = [None, None, None];
        for (dst, pipe) in stdio.iter_mut().zip(pipes) {
            if let Some(pipe) = pipe {
                match pipe.register(&reactor) {
                    Ok(stream) => *dst = Some(stream),
                    Err(error) => {
                        let _ = child.kill(KillHow::Kill, false);
                        return Err(HostError::from_io(&error));
                    }
                }
            }
        }
        Ok(Box::new(NativeChild { child, stdio }) as Box<dyn Child>)
    })
}

/// Puts the program of `spec` in the place of this process (`TCommand.Exec`), and returns only the
/// failure.
#[cfg(unix)]
pub(crate) fn exec(spec: SpawnSpec) -> HostError {
    // The listeners a parent passed to this process are not for the program.
    crate::net::passed::claim();
    match invocation(&spec) {
        Ok((program, dir)) => replace::replace(spec, &program, dir.as_deref()),
        Err(error) => error,
    }
}

/// See the one of Unix.
#[cfg(not(unix))]
pub(crate) fn exec(_spec: SpawnSpec) -> HostError {
    HostError::unsupported("replacing this program is not supported on Windows")
}

fn invocation(spec: &SpawnSpec) -> Result<(PathBuf, Option<PathBuf>), HostError> {
    if spec.stdio[..2]
        .iter()
        .any(|mode| matches!(mode, puy_host::StdioSpec::Stdout))
    {
        return Err(HostError::new(
            HostErrorKind::InvalidInput,
            "only the standard error can go to the standard output",
        ));
    }
    #[cfg(target_os = "linux")]
    if let Some(linux) = &spec.linux
        && confined::enters_mounts(linux)
    {
        // Both are paths of the namespace the child enters: neither is looked at here
        return Ok((PathBuf::from(&spec.program), None));
    }
    #[cfg(not(target_os = "linux"))]
    if spec.linux.is_some() {
        return Err(HostError::unsupported(puy_host::LINUX_START_UNSUPPORTED));
    }
    let dir = spec.dir.as_deref().map(working_directory).transpose()?;
    let program = if spec.program.contains(platform::SEPARATORS) {
        let program = Path::new(&spec.program);
        if program.is_absolute() {
            program.to_owned()
        } else {
            let path = match &dir {
                Some(dir) => dir.join(program),
                None => program.to_owned(),
            };
            std::path::absolute(path).map_err(from_io)?
        }
    } else {
        lookup(spec).ok_or_else(|| HostError::new(HostErrorKind::NotFound, "program not found"))?
    };
    platform::check_program(&program)?;
    Ok((program, dir))
}

fn working_directory(original: &str) -> Result<PathBuf, HostError> {
    let path = std::path::absolute(original).map_err(from_io)?;
    match fs::metadata(&path) {
        Ok(metadata) if metadata.is_dir() => Ok(path),
        Ok(_) => Err(not_a_directory(original)),
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
            Err(not_a_directory(original))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(HostError::new(
            HostErrorKind::NotFound,
            format!("the working directory `{original}` does not exist"),
        )),
        Err(error) => Err(from_io(error)),
    }
}

fn not_a_directory(path: &str) -> HostError {
    HostError::other(format!("the working directory `{path}` is not a directory"))
}

fn lookup(spec: &SpawnSpec) -> Option<PathBuf> {
    let path = env(&spec.env, "PATH")?;
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| platform::lookup_in(&dir, spec))
}

fn env<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
    env.iter()
        .find(|(key, _)| {
            if cfg!(windows) {
                key.eq_ignore_ascii_case(name)
            } else {
                key == name
            }
        })
        .map(|(_, value)| value.as_str())
}

/// Opens the file of [`puy_host::StdioSpec::File`]: read for standard input; created and
/// truncated, or appended to, for the outputs. Relative to the process's working directory.
fn open_stdio(path: &str, input: bool, append: bool) -> Result<fs::File, HostError> {
    let mut options = fs::OpenOptions::new();
    if input {
        options.read(true);
    } else if append {
        options.append(true).create(true);
    } else {
        options.write(true).create(true).truncate(true);
    }
    options.open(path).map_err(|error| {
        let error = HostError::from_io(&error);
        HostError::new(
            error.kind,
            format!("cannot open `{path}`: {}", error.fixed_text()),
        )
    })
}

fn from_io(error: io::Error) -> HostError {
    HostError::from_io(&error)
}

#[cfg(any(windows, test))]
fn quote_windows_argument(arg: &str, output: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\r', '\n', '"']) {
        output.push_str(arg);
        return;
    }
    output.push('"');
    let mut slashes = 0;
    for ch in arg.chars() {
        if ch == '\\' {
            slashes += 1;
            continue;
        }
        if ch == '"' {
            output.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        output.extend(std::iter::repeat_n('\\', slashes));
        output.push(ch);
        slashes = 0;
    }
    output.extend(std::iter::repeat_n('\\', 2 * slashes));
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Wake;

    // The command line must keep empty arguments, quotes and runs of backslashes.
    #[test]
    fn quotes_windows_arguments() {
        for (input, expected) in [
            ("abc", "abc"),
            ("", r#""""#),
            ("a b", r#""a b""#),
            (r#"a"b"#, r#""a\"b""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r"a b\", r#""a b\\""#),
            (r"a\b c", r#""a\b c""#),
            (r"\\server\share", r"\\server\share"),
        ] {
            let mut output = String::new();
            quote_windows_argument(input, &mut output);
            assert_eq!(output, expected, "{input:?}");
        }
    }

    pub(super) fn command(program: String) -> SpawnSpec {
        SpawnSpec {
            program,
            args: Vec::new(),
            env: Vec::new(),
            dir: None,
            stdio: [const { puy_host::StdioSpec::Null }; 3],
            new_process_group: false,
            kill_on_parent_exit: false,
            user: None,
            listeners: Vec::new(),
            linux: None,
        }
    }

    // Neither an empty PATH entry nor a relative directory can resolve a command.
    #[test]
    fn lookup_skips_empty_and_relative_entries() {
        let name = format!(
            "puy-local-child-{}{}",
            std::process::id(),
            std::env::consts::EXE_SUFFIX
        );
        fs::File::create(&name).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&name, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut spec = command(name.clone());
        spec.env.push((
            "PATH".into(),
            std::env::join_paths(["", "."])
                .unwrap()
                .into_string()
                .unwrap(),
        ));
        let result = lookup(&spec);
        fs::remove_file(name).unwrap();
        assert_eq!(result, None);
    }

    struct ThreadWake(std::thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    pub(super) fn complete<T>(mut future: HostFuture<T>) -> T {
        let waker = Waker::from(Arc::new(ThreadWake(std::thread::current())));
        let mut cx = Context::from_waker(&waker);
        loop {
            if let Poll::Ready(result) = future.as_mut().poll(&mut cx) {
                return result.unwrap();
            }
            std::thread::park();
        }
    }

    // Child notifications from many threads return the status of the corresponding child.
    #[test]
    fn concurrent_spawns_get_their_own_status() {
        std::thread::scope(|scope| {
            for thread in 0..4 {
                scope.spawn(move || {
                    let reactor = Reactor::new().unwrap();
                    #[cfg(unix)]
                    let shell = String::from("/bin/sh");
                    #[cfg(windows)]
                    let shell = std::env::var("ComSpec").unwrap();
                    for index in 0..20 {
                        let code = thread * 20 + index;
                        let mut spec = command(shell.clone());
                        #[cfg(unix)]
                        spec.args.push("-c".into());
                        #[cfg(windows)]
                        {
                            spec.args.push("/c".into());
                            if let Ok(root) = std::env::var("SystemRoot") {
                                spec.env.push(("SystemRoot".into(), root));
                            }
                        }
                        spec.args.push(format!("exit {code}"));
                        let mut child = complete(spawn(Rc::clone(&reactor), spec));
                        assert_eq!(
                            complete(child.wait()),
                            ExitStatus::Exited(code),
                            "{thread}/{index}"
                        );
                    }
                });
            }
        });
    }
}
