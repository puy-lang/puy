use super::*;

use std::ffi::{CStr, CString};
use std::io::Read;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{
    LazyLock,
    mpsc::{self, Receiver, Sender},
};

use puy_host::{OwnedOsHandle, SpawnUser, StdioSpec};

pub(super) const SEPARATORS: char = '/';

static REAP_PENDING: AtomicBool = AtomicBool::new(false);
static REAP_ORPHANS: AtomicBool = AtomicBool::new(false);
static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);
static PREVIOUS_HANDLER: AtomicUsize = AtomicUsize::new(libc::SIG_DFL);
static PREVIOUS_FLAGS: AtomicI32 = AtomicI32::new(0);

// None means the exit handler has already taken the remaining children.
type ExitChildren = HashMap<u32, Arc<ChildState>>;
static EXIT_CHILDREN: LazyLock<Mutex<Option<ExitChildren>>> =
    LazyLock::new(|| Mutex::new(Some(HashMap::new())));

fn exit_children() -> MutexGuard<'static, Option<ExitChildren>> {
    EXIT_CHILDREN
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

extern "C" fn kill_on_exit() {
    let children = exit_children().take();
    if let Some(children) = children {
        for child in children.into_values() {
            let _ = child.kill(KillHow::Kill, child.new_process_group);
        }
    }
}

fn register_exit_cleanup() -> Result<(), HostError> {
    static REGISTERED: OnceLock<Result<(), HostError>> = OnceLock::new();
    REGISTERED
        .get_or_init(|| {
            // SAFETY: this callback remains valid for the lifetime of the process.
            if unsafe { libc::atexit(kill_on_exit) } == 0 {
                Ok(())
            } else {
                Err(HostError::other(
                    "cannot register child cleanup at process exit",
                ))
            }
        })
        .clone()
}

pub(super) struct Watcher {
    requests: Sender<Job>,
    wake: Arc<mio::unix::pipe::Sender>,
}

impl Watcher {
    pub(super) fn start() -> Result<Self, HostError> {
        let (wake, read) = mio::unix::pipe::new().map_err(from_io)?;
        read.set_nonblocking(false).map_err(from_io)?;
        let (requests, receive) = mpsc::channel();
        let wake = Arc::new(wake);
        let (ready, opened) = mpsc::sync_channel(0);
        let watcher = Self {
            requests: requests.clone(),
            wake: Arc::clone(&wake),
        };
        std::thread::Builder::new()
            .name("puy-child-watcher".into())
            .spawn(move || {
                let installed = install_handler(watcher.wake.as_raw_fd());
                let running = installed.is_ok();
                let _ = ready.send(installed);
                if running {
                    watcher.run(receive, read);
                }
            })
            .map_err(from_io)?;
        opened.recv().map_err(|_| stopped())??;
        Ok(Self { requests, wake })
    }

    pub(super) fn submit(&self, job: Job) -> Result<(), HostError> {
        self.requests.send(job).map_err(|_| stopped())?;
        // SAFETY: wake owns the nonblocking write FD. A full pipe already has a wakeup.
        unsafe { notify(self.wake.as_raw_fd()) };
        Ok(())
    }

    fn run(self, receive: Receiver<Job>, mut wake: mio::unix::pipe::Receiver) {
        let mut children = Children::new();
        let mut bytes = [0; 256];
        loop {
            match wake.read(&mut bytes) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
            while let Ok(job) = receive.try_recv() {
                job(&mut children, &self);
                reap_pending(&mut children);
            }
            reap_pending(&mut children);
        }
        // If the watcher loses its reader, stop the signal handler from writing to it.
        // Keep the endpoints alive: an in-flight handler may still have loaded their FD.
        SIGNAL_FD.store(-1, Ordering::Release);
        std::mem::forget(wake);
        for (_, entry) in children.drain() {
            entry.child.finish_error(stopped());
        }
    }
}

fn reap_pending(children: &mut Children) {
    if !REAP_PENDING.swap(false, Ordering::AcqRel) {
        return;
    }
    if REAP_ORPHANS.load(Ordering::Acquire) {
        reap_all(children);
        return;
    }
    // Only the registered PIDs: the status of a child that the runtime did not start belongs
    // to whoever started it.
    children.retain(|pid, entry| {
        if !entry.child.reap() {
            return true;
        }
        forget_at_exit(entry, *pid);
        false
    });
}

/// Collects every exited child with `waitpid(-1)` (`docs/design/process.md` 5.4): a registered
/// child's status goes to its waiters, any other is discarded. Holding the state lock of every
/// registered child keeps Kill from signaling a PID that this reaps and the OS may reuse.
fn reap_all(children: &mut Children) {
    let states: Vec<Arc<ChildState>> = children
        .values()
        .map(|entry| Arc::clone(&entry.child))
        .collect();
    let mut locked: HashMap<u32, MutexGuard<'_, State>> = states
        .iter()
        .map(|child| (child.pid, child.lock()))
        .collect();
    let mut reaped = Vec::new();
    loop {
        let mut status = 0;
        // SAFETY: status is writable and WNOHANG never blocks.
        let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if pid == 0 {
            break;
        }
        if pid < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            // ECHILD: no child is left.
            break;
        }
        let Some(status) = exit_status(status) else {
            continue;
        };
        if let Some(state) = locked.remove(&(pid as u32)) {
            ChildState::finish(state, Ok(status));
            reaped.push(pid as u32);
        }
    }
    drop(locked);
    for pid in reaped {
        if let Some(entry) = children.remove(&pid) {
            forget_at_exit(&entry, pid);
        }
    }
}

/// Drops a reaped child from the children that the exit cleanup kills.
fn forget_at_exit(entry: &Registration, pid: u32) {
    if entry.kill_on_parent_exit
        && let Some(children) = exit_children().as_mut()
    {
        children.remove(&pid);
    }
}

/// Turns the reaping of orphans on or off. With SIGCHLD ignored by the host process, the
/// kernel already reaps every child, so turning it on succeeds without the watcher.
pub(super) fn set_reap_orphans(on: bool) -> Result<(), HostError> {
    if !on {
        REAP_ORPHANS.store(false, Ordering::Release);
        return Ok(());
    }
    match watcher() {
        Ok(watcher) => {
            REAP_ORPHANS.store(true, Ordering::Release);
            // Collect the zombies that are already there.
            REAP_PENDING.store(true, Ordering::Release);
            watcher.submit(Box::new(|_, _| {}))
        }
        Err(error) if error.kind == HostErrorKind::InvalidOperation => {
            REAP_ORPHANS.store(true, Ordering::Release);
            Ok(())
        }
        Err(error) => Err(error),
    }
}

pub(super) fn reaps_orphans() -> bool {
    REAP_ORPHANS.load(Ordering::Acquire)
}

#[cfg(target_os = "linux")]
pub(super) fn become_subreaper() -> Result<(), HostError> {
    let unused = 0 as libc::c_ulong;
    // SAFETY: prctl takes integer arguments for this operation.
    if unsafe {
        libc::prctl(
            libc::PR_SET_CHILD_SUBREAPER,
            1 as libc::c_ulong,
            unused,
            unused,
            unused,
        )
    } == -1
    {
        return Err(from_io(io::Error::last_os_error()));
    }
    set_reap_orphans(true)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn become_subreaper() -> Result<(), HostError> {
    Err(HostError::unsupported(
        "becoming a subreaper is only supported on Linux",
    ))
}

fn stopped() -> HostError {
    HostError::other("the child watcher has stopped")
}

fn install_handler(fd: i32) -> Result<(), HostError> {
    // SAFETY: both sigaction values have the C layout. The initialized record from the
    // first call is read before installing the replacement; the read end stays open.
    unsafe {
        let mut previous = std::mem::zeroed::<libc::sigaction>();
        if libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut previous) == -1 {
            return Err(from_io(io::Error::last_os_error()));
        }
        if previous.sa_sigaction == libc::SIG_IGN {
            return Err(HostError::new(
                HostErrorKind::InvalidOperation,
                "SIGCHLD is ignored by the host process",
            ));
        }
        PREVIOUS_HANDLER.store(previous.sa_sigaction, Ordering::Relaxed);
        PREVIOUS_FLAGS.store(previous.sa_flags, Ordering::Relaxed);
        SIGNAL_FD.store(fd, Ordering::Release);

        let mut action = std::mem::zeroed::<libc::sigaction>();
        action.sa_sigaction = sigchld as *const () as usize;
        action.sa_flags = libc::SA_RESTART | libc::SA_NOCLDSTOP | libc::SA_SIGINFO;
        action.sa_mask = previous.sa_mask;
        if libc::sigaction(libc::SIGCHLD, &action, std::ptr::null_mut()) == -1 {
            SIGNAL_FD.store(-1, Ordering::Release);
            return Err(from_io(io::Error::last_os_error()));
        }
    }
    Ok(())
}

extern "C" fn sigchld(signal: i32, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    let fd = SIGNAL_FD.load(Ordering::Acquire);
    // SAFETY: the FD belongs to the watcher for the process lifetime. The saved
    // disposition is either SIG_DFL or a C function with the signature given by
    // SA_SIGINFO. The kernel supplies both pointers to the three-argument form.
    unsafe {
        if fd >= 0 {
            REAP_PENDING.store(true, Ordering::Release);
            notify(fd);
        }
        crate::signals::notify_child();
        let previous = PREVIOUS_HANDLER.load(Ordering::Relaxed);
        if previous != libc::SIG_DFL {
            let flags = PREVIOUS_FLAGS.load(Ordering::Relaxed);
            if flags & libc::SA_SIGINFO != 0 {
                let handler: extern "C" fn(i32, *mut libc::siginfo_t, *mut libc::c_void) =
                    std::mem::transmute(previous);
                handler(signal, info, context);
            } else {
                let handler: extern "C" fn(i32) = std::mem::transmute(previous);
                handler(signal);
            }
        }
    }
}

unsafe fn notify(fd: i32) {
    // SAFETY: the caller passes an open FD. A full pipe already has a wakeup.
    unsafe {
        crate::signals::write_byte(fd, 0);
    }
}

pub(super) fn lookup_in(dir: &Path, spec: &SpawnSpec) -> Option<PathBuf> {
    let candidate = dir.join(&spec.program);
    fs::metadata(&candidate).ok().and_then(|metadata| {
        (metadata.is_file() && metadata.permissions().mode() & 0o111 != 0).then_some(candidate)
    })
}

pub(super) fn check_program(_path: &Path) -> Result<(), HostError> {
    Ok(())
}

pub(super) fn spawn_child(
    _watcher: &Watcher,
    spec: SpawnSpec,
    program: &Path,
    dir: Option<&Path>,
) -> Result<Started, HostError> {
    let listeners = passed_listeners(&spec.listeners)?;
    let numbers: Vec<u64> = listeners.iter().map(|fd| fd.as_raw_fd() as u64).collect();
    let mut env = spec.env;
    crate::net::passed::set_var(&mut env, &numbers);
    let credentials = spec.user.map(Credentials::of).transpose()?;
    if spec.kill_on_parent_exit {
        register_exit_cleanup()?;
    }
    let settings = Settings {
        program: program.to_owned(),
        name: spec.program,
        args: spec.args,
        env,
        dir: spec.dir,
        credentials,
        new_process_group: spec.new_process_group,
        kill_on_parent_exit: spec.kill_on_parent_exit,
    };
    let mut command = Command::new(&settings.program);
    if !listeners.is_empty() {
        let fds: Vec<RawFd> = listeners.iter().map(AsRawFd::as_raw_fd).collect();
        // SAFETY: fcntl is async-signal-safe, and the descriptors stay open in the parent
        // (`listeners`) until the child has started.
        unsafe {
            command.pre_exec(move || {
                for &fd in &fds {
                    if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
    }
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    #[cfg(target_os = "linux")]
    let confined = match spec.linux {
        Some(linux) => Some(super::confined::Start::new(*linux, settings)?),
        None => {
            settings.configure(&mut command);
            None
        }
    };
    #[cfg(not(target_os = "linux"))]
    settings.configure(&mut command);
    let mut pipes = [None, None, None];
    let mut fds: [Option<OwnedFd>; 3] = [None, None, None];
    for (index, mode) in spec.stdio.into_iter().enumerate() {
        let fd = match mode {
            StdioSpec::Inherit => None,
            StdioSpec::Null => Some(null_stdio(index == 0)?),
            StdioSpec::Pipe => {
                let (parent, child) = crate::pipe::child_pipe(index == 0).map_err(from_io)?;
                pipes[index] = Some(parent);
                Some(child)
            }
            StdioSpec::File { path, append } => Some(open_stdio(&path, index == 0, append)?.into()),
            StdioSpec::Handle(handle) => Some(handed_over(&handle)?),
            StdioSpec::Stdout => Some(match &fds[1] {
                Some(fd) => fd.try_clone().map_err(from_io)?,
                // SAFETY: only borrowed to duplicate it. Without a standard output (closed),
                // the standard error goes to the null device, on Windows too.
                None => match unsafe { BorrowedFd::borrow_raw(1) }.try_clone_to_owned() {
                    Ok(fd) => fd,
                    Err(_) => null_stdio(false)?,
                },
            }),
        };
        fds[index] = fd;
    }
    let [input, output, error] = fds.map(|fd| fd.map_or_else(Stdio::inherit, Stdio::from));
    command.stdin(input).stdout(output).stderr(error);
    // Keep exit cleanup from passing a marked child while it is being started and registered.
    let mut tracked = spec.kill_on_parent_exit.then(exit_children);
    let tracked = tracked
        .as_mut()
        .map(|children| {
            children
                .as_mut()
                .ok_or_else(|| HostError::other("the parent process is exiting"))
        })
        .transpose()?;
    #[cfg(target_os = "linux")]
    let pid = match confined {
        Some(start) => start.spawn(&mut command)?,
        None => command.spawn().map_err(from_io)?.id(),
    };
    #[cfg(not(target_os = "linux"))]
    let pid = command.spawn().map_err(from_io)?.id();
    drop(listeners);
    let child = Arc::new(ChildState {
        pid,
        new_process_group: spec.new_process_group,
        state: Mutex::default(),
    });
    if let Some(tracked) = tracked {
        tracked.insert(pid, Arc::clone(&child));
    }
    Ok((
        Registration {
            child,
            kill_on_parent_exit: spec.kill_on_parent_exit,
        },
        pipes,
    ))
}

/// How the program of a child starts, apart from its standard streams.
pub(super) struct Settings {
    pub program: PathBuf,
    /// `argv[0]`.
    pub name: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// As the caller gave it: `command` has the checked one.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub dir: Option<String>,
    pub credentials: Option<Credentials>,
    pub new_process_group: bool,
    pub kill_on_parent_exit: bool,
}

impl Settings {
    /// Gives them to `command`, which runs `program`.
    pub(super) fn configure(self, command: &mut Command) {
        command
            .arg0(&self.name)
            .args(self.args)
            .env_clear()
            .envs(self.env);
        if self.new_process_group {
            command.process_group(0);
        }
        let credentials = self.credentials;
        #[cfg(target_os = "linux")]
        let parent = self
            .kill_on_parent_exit
            .then(|| std::process::id() as libc::pid_t);
        if credentials.is_some() || cfg!(target_os = "linux") && self.kill_on_parent_exit {
            // SAFETY: the closure performs only async-signal-safe calls and constructs OS errors.
            unsafe {
                command.pre_exec(move || {
                    if let Some(credentials) = &credentials {
                        credentials.apply()?;
                    }
                    // Credential changes can clear the parent-death signal, so set it last.
                    #[cfg(target_os = "linux")]
                    if let Some(parent) = parent {
                        set_parent_death_signal(parent)?;
                    }
                    Ok(())
                });
            }
        }
    }
}

pub(super) struct Credentials {
    pub uid: libc::uid_t,
    pub gid: libc::gid_t,
    pub groups: Vec<libc::gid_t>,
}

impl Credentials {
    pub(super) fn of(user: SpawnUser) -> Result<Self, HostError> {
        match user {
            SpawnUser::Name(name) => Self::lookup(&name),
            SpawnUser::Id { uid, gid } => Ok(Self {
                uid: uid as libc::uid_t,
                gid: gid as libc::gid_t,
                groups: Vec::new(),
            }),
        }
    }

    fn lookup(original: &str) -> Result<Self, HostError> {
        let name = CString::new(original).map_err(|_| {
            HostError::new(HostErrorKind::InvalidInput, "the user name contains #0")
        })?;
        let mut buffer = vec![0; 1024];
        let mut entry = MaybeUninit::<libc::passwd>::uninit();
        loop {
            let mut found = std::ptr::null_mut();
            // SAFETY: name is NUL-terminated and all output pointers have writable storage.
            let error = unsafe {
                libc::getpwnam_r(
                    name.as_ptr(),
                    entry.as_mut_ptr(),
                    buffer.as_mut_ptr(),
                    buffer.len(),
                    &mut found,
                )
            };
            match error {
                0 if found.is_null() => {
                    return Err(HostError::new(
                        HostErrorKind::NotFound,
                        format!("user `{original}` not found"),
                    ));
                }
                0 => break,
                libc::ERANGE => buffer.resize(buffer.len() * 2, 0),
                _ => return Err(from_io(io::Error::from_raw_os_error(error))),
            }
        }
        // SAFETY: getpwnam_r succeeded with a non-null result. Only copy the two numeric fields.
        let entry = unsafe { entry.assume_init() };
        Ok(Self {
            uid: entry.pw_uid,
            gid: entry.pw_gid,
            groups: lookup_groups(&name, entry.pw_gid)?,
        })
    }

    /// Async-signal-safe, like the two steps it takes in the required order.
    fn apply(&self) -> io::Result<()> {
        self.set_groups()?;
        self.set_ids()
    }

    pub(super) fn set_groups(&self) -> io::Result<()> {
        // SAFETY: the group buffer has the length given, and was allocated before any fork.
        if unsafe { libc::setgroups(self.groups.len() as _, self.groups.as_ptr()) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn set_ids(&self) -> io::Result<()> {
        // SAFETY: integers only.
        if unsafe { libc::setgid(self.gid) == -1 || libc::setuid(self.uid) == -1 } {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

fn lookup_groups(name: &CStr, gid: libc::gid_t) -> Result<Vec<libc::gid_t>, HostError> {
    // Darwin exposes the same 32-bit group IDs through a signed C API.
    #[cfg(target_vendor = "apple")]
    let gid = gid as libc::c_int;

    // SAFETY: sysconf with this key only queries the maximum supplementary group count.
    let max_groups = unsafe { libc::sysconf(libc::_SC_NGROUPS_MAX) };
    // getgrouplist also includes the primary group. Use the Linux maximum as a fallback
    // when sysconf reports no limit.
    let max_entries = usize::try_from(max_groups)
        .unwrap_or(65_536)
        .saturating_add(1)
        .min(libc::c_int::MAX as usize);
    read_group_list(max_entries, |groups, count| {
        // SAFETY: name is NUL-terminated. count gives the number of writable entries, and
        // on success it reports the number used through that same pointer.
        unsafe { libc::getgrouplist(name.as_ptr(), gid, groups.as_mut_ptr().cast(), count) }
    })
}

fn read_group_list(
    max_entries: usize,
    mut read: impl FnMut(&mut [libc::gid_t], &mut libc::c_int) -> libc::c_int,
) -> Result<Vec<libc::gid_t>, HostError> {
    let mut groups = vec![0; 16.min(max_entries)];
    loop {
        let mut count = groups.len() as libc::c_int;
        let result = read(&mut groups, &mut count);
        if result >= 0 {
            groups.truncate(count as usize);
            return Ok(groups);
        }
        // Some systems leave count unchanged on overflow. Grow even without a size hint.
        let reported = usize::try_from(count).unwrap_or(0);
        let capacity = (groups.len() * 2).max(reported).min(max_entries);
        if capacity == groups.len() {
            return Err(HostError::other(
                "cannot look up the user's supplementary groups",
            ));
        }
        groups.resize(capacity, 0);
    }
}

#[cfg(target_os = "linux")]
fn set_parent_death_signal(parent: libc::pid_t) -> io::Result<()> {
    // SAFETY: prctl takes an integer signal for this operation. getppid and kill are safe
    // here even between fork and exec. The check covers parent death before prctl ran.
    unsafe {
        let unused = 0 as libc::c_ulong;
        if libc::prctl(
            libc::PR_SET_PDEATHSIG,
            libc::SIGKILL as libc::c_ulong,
            unused,
            unused,
            unused,
        ) == -1
        {
            return Err(io::Error::last_os_error());
        }
        if libc::getppid() != parent && libc::kill(libc::getpid(), libc::SIGKILL) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// The parent's duplicates of the listeners passed to a child: closed on exec in the parent,
/// above the standard streams (which the child's setup replaces), and made inheritable only in
/// the child.
fn passed_listeners(listeners: &[Arc<OwnedOsHandle>]) -> Result<Vec<OwnedFd>, HostError> {
    listeners
        .iter()
        .map(|handle| {
            let OwnedOsHandle::Fd(fd) = &**handle;
            // SAFETY: fcntl on an open descriptor; a new descriptor it returns is owned here.
            unsafe {
                let dup = libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3);
                if dup == -1 {
                    return Err(from_io(io::Error::last_os_error()));
                }
                Ok(OwnedFd::from_raw_fd(dup))
            }
        })
        .collect()
}

pub(super) fn null_stdio(input: bool) -> Result<OwnedFd, HostError> {
    open_stdio("/dev/null", input, false).map(OwnedFd::from)
}

/// The child's blocking duplicate of a handle handed over to it.
fn handed_over(handle: &OwnedOsHandle) -> Result<OwnedFd, HostError> {
    let OwnedOsHandle::Fd(fd) = handle;
    let fd = fd.try_clone().map_err(from_io)?;
    set_blocking(fd.as_fd()).map_err(from_io)?;
    Ok(fd)
}

/// Clears `O_NONBLOCK`, which the duplicate shares with the parent's end it came from.
fn set_blocking(fd: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: fcntl on an open descriptor with integer arguments only.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if flags == -1
            || libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) == -1
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub(super) fn reap(pid: u32, _state: &mut State) -> Option<Outcome> {
    loop {
        let mut status = 0;
        // SAFETY: this is a registered child PID, status is writable and WNOHANG never blocks.
        let result = unsafe { libc::waitpid(pid as libc::pid_t, &mut status, libc::WNOHANG) };
        if result == 0 {
            return None;
        }
        if result > 0 {
            if let Some(status) = exit_status(status) {
                return Some(Ok(status));
            }
            return None;
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Some(Err(from_io(error)));
        }
    }
}

fn exit_status(status: i32) -> Option<ExitStatus> {
    if libc::WIFEXITED(status) {
        Some(ExitStatus::Exited(libc::WEXITSTATUS(status) as u32))
    } else if libc::WIFSIGNALED(status) {
        Some(ExitStatus::Signaled(libc::WTERMSIG(status)))
    } else {
        None
    }
}

pub(super) fn check_signal(number: i32) -> Result<(), HostError> {
    if number < 1 {
        return Err(HostError::new(
            HostErrorKind::InvalidInput,
            "invalid signal number",
        ));
    }
    Ok(())
}

pub(super) fn kill(pid: u32, _state: &State, how: KillHow, group: bool) -> Result<(), HostError> {
    let signal = signal_number(how);
    let pid = pid as libc::pid_t;
    // SAFETY: the caller holds the child's state lock, which excludes reaping this PID.
    let result = unsafe {
        if group {
            libc::killpg(pid, signal)
        } else {
            libc::kill(pid, signal)
        }
    };
    if result == -1 {
        let error = io::Error::last_os_error();
        // The child is gone: there is nobody to signal
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(signal_error(error));
        }
    }
    Ok(())
}

pub(super) fn signal_number(how: KillHow) -> libc::c_int {
    match how {
        KillHow::Terminate => libc::SIGTERM,
        KillHow::Kill => libc::SIGKILL,
        KillHow::Signal(number) => number,
    }
}

/// The error of a system call that sends a signal, which refuses only the number as invalid.
pub(super) fn signal_error(error: io::Error) -> HostError {
    if error.raw_os_error() == Some(libc::EINVAL) {
        HostError::new(HostErrorKind::InvalidInput, "invalid signal number")
            .with_os_code(Some(libc::EINVAL))
    } else {
        from_io(error)
    }
}

pub(super) fn signal_group(group: u32, number: i32) -> Result<(), HostError> {
    // The groups 0 and 1 would reach the own group and every process
    let group = libc::pid_t::try_from(group)
        .ok()
        .filter(|&group| group > 1)
        .ok_or_else(no_such_group)?;
    // SAFETY: killpg takes integers.
    if unsafe { libc::killpg(group, number) } == -1 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Err(no_such_group());
        }
        return Err(signal_error(error));
    }
    Ok(())
}

fn no_such_group() -> HostError {
    HostError::new(HostErrorKind::NotFound, "no such process group")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Some getgrouplist implementations leave the supplied count unchanged on overflow.
    #[test]
    fn retries_when_getgrouplist_does_not_report_capacity() {
        let expected: Vec<libc::gid_t> = (1..=17).collect();
        let groups = read_group_list(20, |groups, count| {
            if groups.len() < expected.len() {
                return -1;
            }
            groups[..expected.len()].copy_from_slice(&expected);
            *count = expected.len() as libc::c_int;
            0
        })
        .expect("the second lookup fits in the expanded buffer");
        assert_eq!(groups, expected);
    }

    // If the complete list does not fit, fail without using the partial list.
    #[test]
    fn refuses_to_truncate_supplementary_groups() {
        let mut capacities = Vec::new();
        let error = read_group_list(17, |groups, _| {
            capacities.push(groups.len());
            -1
        })
        .unwrap_err();
        assert_eq!(capacities, [16, 17]);
        assert_eq!(error.kind, HostErrorKind::Other);
    }

    // A normal exit and a signal have distinct representations in the wait status.
    #[test]
    fn decodes_wait_status() {
        assert_eq!(exit_status(3 << 8), Some(ExitStatus::Exited(3)));
        assert_eq!(
            exit_status(libc::SIGKILL),
            Some(ExitStatus::Signaled(libc::SIGKILL))
        );
    }

    // Searching PATH ignores ordinary files that do not have an executable bit.
    #[test]
    fn lookup_requires_an_executable_bit() {
        let program = std::env::current_exe().unwrap();
        let dir = program.parent().unwrap();
        let mut spec =
            super::super::tests::command(program.file_name().unwrap().to_str().unwrap().into());
        assert_eq!(lookup_in(dir, &spec), Some(program.clone()));
        let non_executable = dir.join(format!("puy-no-exec-{}", std::process::id()));
        fs::File::create(&non_executable).unwrap();
        spec.program = non_executable.file_name().unwrap().to_str().unwrap().into();
        let resolved = lookup_in(dir, &spec);
        fs::remove_file(non_executable).unwrap();
        assert_eq!(resolved, None);
    }
}
