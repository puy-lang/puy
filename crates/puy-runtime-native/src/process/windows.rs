use super::*;

use std::ffi::{OsStr, c_void};
use std::mem::{MaybeUninit, size_of, size_of_val};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, AsRawSocket, FromRawHandle, OwnedHandle, OwnedSocket};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};

use puy_host::StdioSpec;
use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE,
    HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation, WAIT_FAILED,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Globalization::{CSTR_EQUAL, CSTR_LESS_THAN, CompareStringOrdinal};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, RegisterWaitForSingleObject,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
    UnregisterWaitEx, UpdateProcThreadAttribute, WT_EXECUTEONLYONCE, WaitForSingleObject,
};

pub(super) const SEPARATORS: [char; 2] = ['/', '\\'];

enum Event {
    Spawn(Job),
    Exited(u32),
}

pub(super) struct Watcher(Sender<Event>);

impl Watcher {
    pub(super) fn start() -> Result<Self, HostError> {
        let (events, receive) = mpsc::channel();
        let watcher = Self(events.clone());
        std::thread::Builder::new()
            .name("puy-child-watcher".into())
            .spawn(move || watcher.run(receive))
            .map_err(from_io)?;
        Ok(Self(events))
    }

    pub(super) fn submit(&self, job: Job) -> Result<(), HostError> {
        self.0
            .send(Event::Spawn(job))
            .map_err(|_| HostError::other("the child watcher has stopped"))
    }

    fn run(&self, receive: Receiver<Event>) {
        let mut children = Children::new();
        let mut exit_jobs = Vec::new();
        for event in receive {
            match event {
                Event::Spawn(job) => job(&mut children, self),
                Event::Exited(pid) => {
                    if let Some(registration) = children.remove(&pid) {
                        drop(registration._wait);
                        let mut state = registration.child.lock();
                        let outcome = reap(&mut state);
                        if let Some(job) = state.job.take()
                            && registration.kill_on_parent_exit
                        {
                            // Descendants can outlive the child. Keep their job until they exit
                            // or until Windows closes our handles at process exit.
                            exit_jobs.push(job);
                        }
                        ChildState::finish(state, outcome);
                    }
                }
            }
            exit_jobs.retain(|job| !job_is_empty(job));
        }
    }
}

struct Callback {
    events: Sender<Event>,
    pid: u32,
}

unsafe extern "system" fn exited(context: *mut c_void, _timed_out: bool) {
    // SAFETY: RegisteredWait owns the context until unregistration has waited for this callback.
    let callback = unsafe { &*context.cast::<Callback>() };
    let _ = callback.events.send(Event::Exited(callback.pid));
}

pub(super) struct RegisteredWait {
    wait: HANDLE,
    context: Option<Box<Callback>>,
}

impl RegisteredWait {
    fn new(process: &OwnedHandle, watcher: &Watcher, pid: u32) -> io::Result<Self> {
        let callback = Box::new(Callback {
            events: watcher.0.clone(),
            pid,
        });
        let mut wait = null_mut();
        // SAFETY: the boxed context stays at this address while registered. The watcher
        // owns the process handle for at least as long as this OS wait.
        let ok = unsafe {
            RegisterWaitForSingleObject(
                &mut wait,
                process.as_raw_handle(),
                Some(exited),
                (&raw const *callback).cast(),
                INFINITE,
                WT_EXECUTEONLYONCE,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            wait,
            context: Some(callback),
        })
    }
}

impl Drop for RegisteredWait {
    fn drop(&mut self) {
        // SAFETY: this handle was returned by RegisterWaitForSingleObject. The sentinel
        // makes the call wait for any in-flight callback; we are on the watcher thread.
        if unsafe { UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE) } == 0 {
            // Without confirmation that callbacks stopped, their context must stay live.
            if let Some(callback) = self.context.take() {
                Box::leak(callback);
            }
        }
    }
}

pub(super) fn lookup_in(dir: &Path, spec: &SpawnSpec) -> Option<PathBuf> {
    let extensions = env(&spec.env, "PATHEXT")
        .filter(|value| !value.is_empty())
        .unwrap_or(".COM;.EXE;.BAT;.CMD");
    let candidate = dir.join(&spec.program);
    // A drive-relative name can replace the PATH directory when joined.
    if !candidate.is_absolute() {
        return None;
    }
    let named_extension = candidate.extension().and_then(OsStr::to_str);
    if named_extension.is_some_and(|ext| {
        extensions.split(';').any(|entry| {
            entry
                .strip_prefix('.')
                .is_some_and(|entry| entry.eq_ignore_ascii_case(ext))
        })
    }) && candidate.is_file()
    {
        return Some(candidate);
    }
    extensions
        .split(';')
        .filter(|extension| !extension.is_empty())
        .find_map(|extension| {
            let mut name = candidate.clone().into_os_string();
            name.push(extension);
            let name = PathBuf::from(name);
            name.is_file().then_some(name)
        })
}

pub(super) fn check_program(path: &Path) -> Result<(), HostError> {
    if path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("bat") || extension.eq_ignore_ascii_case("cmd")
        })
    {
        return Err(HostError::new(
            HostErrorKind::InvalidInput,
            "batch files cannot be started directly; start `cmd.exe /c` explicitly",
        ));
    }
    Ok(())
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn environment(env: Vec<(String, String)>) -> Vec<u16> {
    let mut vars = env
        .into_iter()
        .map(|(name, value)| (wide(OsStr::new(&name)), wide(OsStr::new(&value))))
        .collect::<Vec<_>>();
    vars.sort_by(|(left, _), (right, _)| {
        // SAFETY: both keys are NUL-terminated and live throughout the comparison.
        match unsafe { CompareStringOrdinal(left.as_ptr(), -1, right.as_ptr(), -1, 1) } {
            CSTR_LESS_THAN => std::cmp::Ordering::Less,
            CSTR_EQUAL => std::cmp::Ordering::Equal,
            _ => std::cmp::Ordering::Greater,
        }
    });
    let mut block = Vec::new();
    for (mut name, value) in vars {
        name.pop();
        block.extend(name);
        block.push(b'=' as u16);
        block.extend(value);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

struct Attributes {
    // Opaque storage uses pointer alignment and outlives the initialized list.
    _storage: Vec<MaybeUninit<usize>>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
}

impl Attributes {
    fn new(handles: &[HANDLE]) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: the first call queries the size, the second receives aligned storage
        // of that size. The caller keeps the handles array live until CreateProcessW returns.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut storage =
                vec![MaybeUninit::<usize>::uninit(); size.div_ceil(size_of::<usize>())];
            let list = storage.as_mut_ptr().cast();
            if InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
                return Err(io::Error::last_os_error());
            }
            let attributes = Self {
                _storage: storage,
                list,
            };
            if UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(handles),
                null_mut(),
                null(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(attributes)
        }
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: list was initialized in the owned storage.
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

fn null_stdio(input: bool) -> io::Result<OwnedHandle> {
    let path = wide(OsStr::new("NUL"));
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    // SAFETY: path is NUL-terminated, attributes live through the call, and a valid
    // resulting handle is transferred to OwnedHandle once.
    unsafe {
        let handle = CreateFileW(
            path.as_ptr(),
            if input { GENERIC_READ } else { GENERIC_WRITE },
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &attributes,
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(handle))
    }
}

fn inherited_stdio(index: usize) -> io::Result<Option<OwnedHandle>> {
    // SAFETY: GetStdHandle returns a borrowed handle; only the new duplicate is owned.
    let original =
        unsafe { GetStdHandle([STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE][index]) };
    if original.is_null() {
        return Ok(None);
    }
    if original == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    inheritable(original).map(Some)
}

/// An inheritable duplicate of `original`, which stays open and owned by its holder.
fn inheritable(original: HANDLE) -> io::Result<OwnedHandle> {
    // SAFETY: the caller keeps `original` open for the call; only the duplicate is owned.
    unsafe {
        let our_process = GetCurrentProcess();
        let mut handle = null_mut();
        if DuplicateHandle(
            our_process,
            original,
            our_process,
            &mut handle,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(handle))
    }
}

/// Inheritable duplicates of the listeners passed to a child, which the parent closes once the
/// child has started. Only that child inherits them (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`).
fn passed_listeners(
    listeners: &[Arc<puy_host::OwnedOsHandle>],
) -> Result<Vec<OwnedSocket>, HostError> {
    listeners
        .iter()
        .map(|handle| {
            let puy_host::OwnedOsHandle::Socket(socket) = &**handle else {
                return Err(HostError::new(
                    HostErrorKind::InvalidInput,
                    "only a socket can be passed to a child as a listener",
                ));
            };
            let socket = socket.try_clone().map_err(from_io)?;
            // SAFETY: the socket is open and owned here; a socket is a handle.
            let ok = unsafe {
                SetHandleInformation(
                    socket.as_raw_socket() as HANDLE,
                    HANDLE_FLAG_INHERIT,
                    HANDLE_FLAG_INHERIT,
                )
            };
            if ok == 0 {
                return Err(from_io(io::Error::last_os_error()));
            }
            Ok(socket)
        })
        .collect()
}

pub(super) fn spawn_child(
    watcher: &Watcher,
    spec: SpawnSpec,
    program: &Path,
    dir: Option<&Path>,
) -> Result<Started, HostError> {
    if spec.user.is_some() {
        return Err(HostError::unsupported(
            "running the child as another user is not supported on Windows",
        ));
    }
    let program = wide(program.as_os_str());
    let dir = dir.map(|dir| wide(dir.as_os_str()));
    let mut command = String::new();
    quote_windows_argument(&spec.program, &mut command);
    for arg in &spec.args {
        command.push(' ');
        quote_windows_argument(arg, &mut command);
    }
    let mut command = wide(OsStr::new(&command));
    let listeners = passed_listeners(&spec.listeners)?;
    let numbers: Vec<u64> = listeners.iter().map(AsRawSocket::as_raw_socket).collect();
    let mut env = spec.env;
    crate::net::passed::set_var(&mut env, &numbers);
    let env = environment(env);

    let mut child_handles: [Option<OwnedHandle>; 3] = [None, None, None];
    let mut pipes = [None, None, None];
    for (index, mode) in spec.stdio.into_iter().enumerate() {
        let handle = match mode {
            StdioSpec::Inherit => inherited_stdio(index).map_err(from_io)?,
            StdioSpec::Null => Some(null_stdio(index == 0).map_err(from_io)?),
            StdioSpec::Pipe => {
                let (parent, child) = crate::pipe::child_pipe(index == 0).map_err(from_io)?;
                pipes[index] = Some(parent);
                Some(child)
            }
            StdioSpec::File { path, append } => {
                let file = open_stdio(&path, index == 0, append)?;
                Some(inheritable(file.as_raw_handle()).map_err(from_io)?)
            }
            StdioSpec::Handle(handle) => match &*handle {
                puy_host::OwnedOsHandle::Handle(handle) => {
                    Some(inheritable(handle.as_raw_handle()).map_err(from_io)?)
                }
                puy_host::OwnedOsHandle::Socket(_) => {
                    return Err(HostError::new(
                        HostErrorKind::InvalidInput,
                        "a socket cannot be a standard stream of a child",
                    ));
                }
            },
            StdioSpec::Stdout => match &child_handles[1] {
                Some(handle) => Some(inheritable(handle.as_raw_handle()).map_err(from_io)?),
                // The parent has no standard output: the same as the Unix fallback.
                None => match inherited_stdio(1).map_err(from_io)? {
                    Some(handle) => Some(handle),
                    None => Some(null_stdio(false).map_err(from_io)?),
                },
            },
        };
        child_handles[index] = handle;
    }
    let handles = std::array::from_fn(|index| {
        child_handles[index]
            .as_ref()
            .map_or(null_mut(), AsRawHandle::as_raw_handle)
    });
    let inherited: Vec<_> = handles
        .into_iter()
        .filter(|handle| !handle.is_null())
        .chain(
            listeners
                .iter()
                .map(|socket| socket.as_raw_socket() as HANDLE),
        )
        .collect();
    let mut info = STARTUPINFOEXW::default();
    let mut flags = CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT;
    let job = if spec.new_process_group || spec.kill_on_parent_exit {
        flags |= CREATE_SUSPENDED;
        Some(create_job(spec.kill_on_parent_exit).map_err(from_io)?)
    } else {
        None
    };
    let attributes = if inherited.is_empty() {
        info.StartupInfo.cb = size_of::<STARTUPINFOW>() as u32;
        None
    } else {
        let attributes = Attributes::new(&inherited).map_err(from_io)?;
        flags |= EXTENDED_STARTUPINFO_PRESENT;
        info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        info.lpAttributeList = attributes.list;
        Some(attributes)
    };
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    [
        info.StartupInfo.hStdInput,
        info.StartupInfo.hStdOutput,
        info.StartupInfo.hStdError,
    ] = handles;
    let mut created = PROCESS_INFORMATION::default();
    // SAFETY: the program, mutable command and optional directory are NUL-terminated,
    // the environment is double-NUL-terminated, and the inherited handle list is live.
    let ok = unsafe {
        CreateProcessW(
            program.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            i32::from(attributes.is_some()),
            flags,
            env.as_ptr().cast(),
            dir.as_ref().map_or(null(), |dir| dir.as_ptr()),
            &info.StartupInfo,
            &mut created,
        )
    };
    if ok == 0 {
        return Err(from_io(io::Error::last_os_error()));
    }
    // SAFETY: CreateProcessW returned both handles to this caller.
    let (process, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(created.hProcess),
            OwnedHandle::from_raw_handle(created.hThread),
        )
    };
    drop(attributes);
    drop(child_handles);
    drop(listeners);
    let pid = created.dwProcessId;
    let abort = |error| {
        // SAFETY: process is live here. Do not leave a child running or suspended if
        // assigning its job, registering its wait, or resuming it failed.
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        from_io(error)
    };
    if let Some(job) = &job {
        // SAFETY: both handles are owned here, and the process is still suspended.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) } == 0 {
            return Err(abort(io::Error::last_os_error()));
        }
    }
    // SAFETY: the primary thread handle stays live until we finish starting the child.
    if job.is_some() && unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        return Err(abort(io::Error::last_os_error()));
    }
    let wait = RegisteredWait::new(&process, watcher, pid).map_err(|error| {
        if let Some(job) = &job {
            // SAFETY: the job is live and the resumed child is already assigned to it.
            unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
        }
        abort(error)
    })?;
    let child = Arc::new(ChildState {
        pid,
        new_process_group: spec.new_process_group,
        state: Mutex::new(State {
            process: Some(process),
            job,
            ..State::default()
        }),
    });
    Ok((
        Registration {
            child,
            _wait: wait,
            kill_on_parent_exit: spec.kill_on_parent_exit,
        },
        pipes,
    ))
}

fn create_job(kill_on_close: bool) -> io::Result<OwnedHandle> {
    // SAFETY: null arguments request an unnamed, non-inheritable handle owned by this process.
    let job = unsafe {
        let handle = CreateJobObjectW(null(), null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(handle)
    };
    if kill_on_close {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: limits has the layout and size required by this information class.
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(job)
}

fn job_is_empty(job: &OwnedHandle) -> bool {
    let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    // SAFETY: counts is writable and has the size and layout of the requested information.
    let ok = unsafe {
        QueryInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicAccountingInformation,
            (&raw mut counts).cast(),
            size_of_val(&counts) as u32,
            null_mut(),
        )
    };
    ok != 0 && counts.ActiveProcesses == 0
}

fn reap(state: &mut State) -> Outcome {
    let process = state
        .process
        .take()
        .expect("a registered child has a process handle");
    let mut code = 0;
    // SAFETY: the watcher received a notification for this live handle; code is writable.
    let ok = unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) };
    if ok != 0 {
        Ok(ExitStatus::Exited(code))
    } else {
        Err(from_io(io::Error::last_os_error()))
    }
}

pub(super) fn check_signal(_number: i32) -> Result<(), HostError> {
    Err(HostError::unsupported(
        "signals are not supported on Windows",
    ))
}

pub(super) fn kill(pid: u32, state: &State, how: KillHow, group: bool) -> Result<(), HostError> {
    match how {
        KillHow::Signal(number) => return check_signal(number),
        KillHow::Terminate => {
            // SAFETY: the state lock keeps the process handle, and thus this PID, live.
            if unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) } == 0 {
                return Err(HostError::unsupported(
                    "the child does not share a console with this process",
                ));
            }
            return Ok(());
        }
        KillHow::Kill if group => {
            let job = state
                .job
                .as_ref()
                .expect("a child in a new group has a job");
            // SAFETY: the state lock keeps the job handle live.
            if unsafe { TerminateJobObject(job.as_raw_handle(), 1) } == 0 {
                return Err(from_io(io::Error::last_os_error()));
            }
            return Ok(());
        }
        KillHow::Kill => {}
    }
    let process = state
        .process
        .as_ref()
        .expect("a running child has a process handle");
    terminate(process)
}

/// How long to wait for a process that is already ending. It stops the calling isolate, and also the
/// watcher when that has to collect the same child.
const ENDING_MILLIS: u32 = 100;

/// Ends a process whose handle may end it and wait for it. One that is ending or has ended is no
/// error.
pub(super) fn terminate(process: &OwnedHandle) -> Result<(), HostError> {
    // SAFETY: the handle is open.
    if unsafe { TerminateProcess(process.as_raw_handle(), 1) } != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // A process that is already ending refuses it, and takes only a moment to end. The caller may
    // hold the lock of a child here: the end of the process does not need it.
    if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)
        && ends_within(process, ENDING_MILLIS)?
    {
        return Ok(());
    }
    Err(from_io(error))
}

/// Whether the process ends in `millis`. The handle must be one that may be waited for.
pub(super) fn ends_within(process: &OwnedHandle, millis: u32) -> Result<bool, HostError> {
    // SAFETY: the handle is open.
    match unsafe { WaitForSingleObject(process.as_raw_handle(), millis) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_FAILED => Err(from_io(io::Error::last_os_error())),
        _ => Ok(false),
    }
}

pub(super) fn signal_group(_group: u32, number: i32) -> Result<(), HostError> {
    check_signal(number)
}

/// Windows has no zombies: the setting of the reaping of orphans is only kept.
static REAP_ORPHANS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn set_reap_orphans(on: bool) -> Result<(), HostError> {
    REAP_ORPHANS.store(on, std::sync::atomic::Ordering::Release);
    Ok(())
}

pub(super) fn reaps_orphans() -> bool {
    REAP_ORPHANS.load(std::sync::atomic::Ordering::Acquire)
}

pub(super) fn become_subreaper() -> Result<(), HostError> {
    Err(HostError::unsupported(
        "becoming a subreaper is only supported on Linux",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::PROCESS_SYNCHRONIZE;

    // The first existing extension in PATHEXT wins, and batch files are refused.
    #[test]
    fn lookup_obeys_pathext() {
        let dir = std::env::temp_dir().join(format!("puy-pathext-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("puy-child.exe");
        let bat = dir.join("puy-child.bat");
        fs::File::create(&exe).unwrap();
        fs::File::create(&bat).unwrap();
        let mut spec = super::super::tests::command("puy-child".into());
        let default = lookup_in(&dir, &spec);
        spec.env.push(("PATHEXT".into(), ".bAT;.eXE".into()));
        let custom = lookup_in(&dir, &spec);
        spec.program = "puy-child.exe".into();
        let explicit = lookup_in(&dir, &spec);
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(default, Some(exe.with_extension("EXE")));
        assert_eq!(custom, Some(bat.with_extension("bAT")));
        assert_eq!(explicit, Some(exe));
        assert_eq!(
            check_program(&bat).unwrap_err().kind,
            HostErrorKind::InvalidInput
        );
    }

    // Killing a child again while it is ending succeeds, also with its watcher and a wait around.
    #[test]
    fn kill_again_while_the_child_ends() {
        let reactor = Reactor::new().unwrap();
        for round in 0..30 {
            let mut spec = super::super::tests::command(ping());
            spec.args = PING_ARGS.map(String::from).to_vec();
            let root = std::env::var("SystemRoot").unwrap();
            spec.env.push(("SystemRoot".into(), root));
            let mut child = super::super::tests::complete(spawn(Rc::clone(&reactor), spec));
            let mut wait = child.wait();
            let mut cx = Context::from_waker(Waker::noop());
            assert!(wait.as_mut().poll(&mut cx).is_pending(), "{round}");
            for call in 0..20 {
                let result = child.kill(KillHow::Kill, false);
                assert!(result.is_ok(), "{round}/{call}: {result:?}");
            }
            let status = super::super::tests::complete(wait);
            assert_eq!(status, ExitStatus::Exited(1), "{round}");
        }
    }

    // A child this process may not end is an error while it runs, and none once it is ending.
    #[test]
    fn kill_without_the_right_to_end_the_child() {
        for round in 0..10 {
            let mut child = std::process::Command::new(ping())
                .args(PING_ARGS)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let state = State {
                process: Some(wait_only(&child)),
                ..State::default()
            };
            let running = kill(child.id(), &state, KillHow::Kill, false);
            child.kill().unwrap();
            let ending = kill(child.id(), &state, KillHow::Kill, false);
            child.wait().unwrap();
            assert_eq!(
                running.map_err(|error| error.kind),
                Err(HostErrorKind::PermissionDenied),
                "{round}"
            );
            assert!(ending.is_ok(), "{round}: {ending:?}");
        }
    }

    /// The arguments with which `ping` runs until it is stopped.
    const PING_ARGS: [&str; 3] = ["-n", "600", "127.0.0.1"];

    fn ping() -> String {
        format!(
            r"{}\System32\ping.exe",
            std::env::var("SystemRoot").unwrap()
        )
    }

    /// A handle of `child` that may only wait for it.
    fn wait_only(child: &std::process::Child) -> OwnedHandle {
        let mut handle = null_mut();
        // SAFETY: the child's handle is open, and the new handle has no other owner.
        unsafe {
            let own = GetCurrentProcess();
            let ok = DuplicateHandle(
                own,
                child.as_raw_handle(),
                own,
                &mut handle,
                PROCESS_SYNCHRONIZE,
                0,
                0,
            );
            assert_ne!(ok, 0, "{}", io::Error::last_os_error());
            OwnedHandle::from_raw_handle(handle)
        }
    }
}
