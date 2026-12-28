//! Starting a child in namespaces and a cgroup, with chosen groups and capabilities
//! (`docs/design/linux-containers.md` 3.2, 3.3). `fork` makes an in-between process, which joins
//! and creates what only counts for the next child, and starts the child with `CLONE_PARENT`: the
//! child is one of this process, like any other. Every step after the `fork` is a system call
//! that neither allocates nor locks, on values made before.
//!
//! A child that enters the mount namespace of a process could be made to run this program's own
//! file from there (a script that starts with `#!/proc/self/exe`) and then change it. So this
//! program is started once more from a mount that cannot be written, and that process does the
//! steps ([`continue_start`]).
//!
//! The parent and the in-between process talk over a socket ([`Message`]): the parent writes the
//! maps of a new user namespace, as only a process outside of it can write any map, and hears
//! which step failed. The end of the socket is the `exec` of the child.

use std::ffi::{CStr, CString, c_char, c_int, c_long};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use puy_host::{HostError, HostErrorKind, IdRange, LinuxStart, Namespace, OwnedOsHandle};

use super::unix::Settings;

/// The descriptor of the socket to the parent, for the process that [`continue_start`] goes on in.
const START_VAR: &str = "PUY_START";

/// Whether the `main` of this program called [`continue_start`].
static CONTINUES: AtomicBool = AtomicBool::new(false);

const NONE: i64 = -1;

/// Whether the child enters the mount namespace of a process.
pub(super) fn enters_mounts(linux: &LinuxStart) -> bool {
    linux.enter.as_ref().is_some_and(|enter| {
        enter
            .handles
            .iter()
            .any(|(kind, _)| *kind == Namespace::Mount)
    })
}

fn clone_flag(kind: Namespace) -> c_int {
    match kind {
        Namespace::Mount => libc::CLONE_NEWNS,
        Namespace::Pid => libc::CLONE_NEWPID,
        Namespace::Uts => libc::CLONE_NEWUTS,
        Namespace::Ipc => libc::CLONE_NEWIPC,
        Namespace::Network => libc::CLONE_NEWNET,
        Namespace::Cgroup => libc::CLONE_NEWCGROUP,
        Namespace::User => libc::CLONE_NEWUSER,
    }
}

/// The file in `/proc/<pid>/ns`.
pub(super) fn file_name(kind: Namespace) -> &'static str {
    match kind {
        Namespace::Mount => "mnt",
        Namespace::Pid => "pid",
        Namespace::Uts => "uts",
        Namespace::Ipc => "ipc",
        Namespace::Network => "net",
        Namespace::Cgroup => "cgroup",
        Namespace::User => "user",
    }
}

/// A step of a start, which a failure names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Step {
    Cgroup,
    Enter,
    Create,
    Maps,
    Root,
    Private,
    Loopback,
    Fork,
    Group,
    Dir,
    Groups,
    User,
    Capabilities,
    NoNewPrivileges,
    Parent,
    Program,
}

impl Step {
    const ALL: [Step; 16] = [
        Step::Cgroup,
        Step::Enter,
        Step::Create,
        Step::Maps,
        Step::Root,
        Step::Private,
        Step::Loopback,
        Step::Fork,
        Step::Group,
        Step::Dir,
        Step::Groups,
        Step::User,
        Step::Capabilities,
        Step::NoNewPrivileges,
        Step::Parent,
        Step::Program,
    ];

    fn error(self, error: &io::Error, cgroup: &str, dir: &str) -> HostError {
        let step = match self {
            Step::Cgroup => format!("cannot join the cgroup `{cgroup}`"),
            Step::Enter => "cannot enter the namespaces".into(),
            Step::Create => "cannot create the namespaces".into(),
            Step::Maps => "cannot write the user and group maps".into(),
            Step::Root => "cannot become the user 0 of the namespace".into(),
            Step::Private => "cannot make the mounts private".into(),
            Step::Loopback => "cannot start the loopback interface".into(),
            Step::Fork => "cannot create the process".into(),
            Step::Group => "cannot create the process group".into(),
            Step::Dir => format!("cannot enter the working directory `{dir}`"),
            Step::Groups => "cannot set the groups".into(),
            Step::User => "cannot change the user".into(),
            Step::Capabilities => "cannot set the capabilities".into(),
            Step::NoNewPrivileges => "cannot give up new privileges".into(),
            Step::Parent => "cannot follow the end of the parent".into(),
            // The failure of any start
            Step::Program => return HostError::from_io(error),
        };
        HostError::at_step(&step, error)
    }
}

/// What the child says to the parent. The parent answers [`Message::Maps`] with one byte:
/// [`GROUPS_ALLOWED`] or [`GROUPS_DENIED`]; its end of the socket closed is a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Message {
    /// The process with this ID is in its new user namespace and waits for the maps.
    Maps(libc::pid_t),
    /// The ID of the child.
    Started(libc::pid_t),
    /// The step that failed, and its `errno`.
    Failed(Step, c_int),
}

const GROUPS_ALLOWED: u8 = 1;
const GROUPS_DENIED: u8 = 2;

impl Message {
    const LEN: usize = 12;

    fn encode(self) -> [u8; Self::LEN] {
        let words: [i32; 3] = match self {
            Message::Maps(pid) => [0, pid, 0],
            Message::Started(pid) => [1, pid, 0],
            Message::Failed(step, errno) => [2, step as i32, errno],
        };
        let mut bytes = [0; Self::LEN];
        for (at, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *at = word.to_ne_bytes();
        }
        bytes
    }

    fn decode(bytes: [u8; Self::LEN]) -> Option<Self> {
        let word = |at: usize| {
            i32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        Some(match word(0) {
            0 => Message::Maps(word(4)),
            1 => Message::Started(word(4)),
            2 => Message::Failed(*Step::ALL.get(word(4) as usize)?, word(8)),
            _ => return None,
        })
    }
}

/// Everything the steps need: numbers and C strings, so that it also crosses to the process that
/// [`continue_start`] goes on in, where the descriptors keep their numbers. [`NONE`] is an absent
/// descriptor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Plan {
    socket: i64,
    /// `cgroup.procs`, open for writing.
    cgroup: i64,
    /// The namespaces to enter, with their clone flags.
    enter: Vec<(i64, i64)>,
    /// The clone flags of the namespaces to create.
    create: i64,
    /// Become the user and the group 0 of the user namespace.
    root_user: bool,
    root_group: bool,
    groups_denied: bool,
    process_group: bool,
    /// The working directory, when it is one of the mount namespace entered.
    dir: Option<CString>,
    user: Option<(i64, i64)>,
    /// The groups of `user`, or those asked for (`own_groups`).
    groups: Vec<i64>,
    own_groups: bool,
    capabilities: Option<i64>,
    no_new_privileges: bool,
    /// The signal at the end of the parent (0: none).
    death_signal: i64,
    /// The parent for `KillOnParentExit` (0: none), and its pidfd if the system has them.
    parent: i64,
    parent_fd: i64,
    /// The program, or the open file to run in its place.
    program: CString,
    program_fd: i64,
    args: Vec<CString>,
    env: Vec<CString>,
}

/// One way through the fields of a [`Plan`], for writing and for reading.
trait Fields {
    fn number(&mut self, value: &mut i64) -> Option<()>;
    fn text(&mut self, value: &mut CString) -> Option<()>;
    /// The most elements a list can have here.
    fn longest_list(&self) -> usize;

    fn flag(&mut self, value: &mut bool) -> Option<()> {
        let mut number = i64::from(*value);
        self.number(&mut number)?;
        *value = number != 0;
        Some(())
    }

    fn list<T: Clone + Default>(
        &mut self,
        values: &mut Vec<T>,
        mut each: impl FnMut(&mut Self, &mut T) -> Option<()>,
    ) -> Option<()> {
        let mut len = values.len() as i64;
        self.number(&mut len)?;
        let len = usize::try_from(len).ok()?;
        if len > self.longest_list() {
            return None;
        }
        values.resize(len, T::default());
        values.iter_mut().try_for_each(|value| each(self, value))
    }

    fn option<T: Clone + Default>(
        &mut self,
        value: &mut Option<T>,
        each: impl FnMut(&mut Self, &mut T) -> Option<()>,
    ) -> Option<()> {
        let mut values: Vec<T> = value.take().into_iter().collect();
        self.list(&mut values, each)?;
        *value = values.pop();
        Some(())
    }
}

/// Appends the fields to the bytes.
struct Writing(Vec<u8>);

impl Fields for Writing {
    fn number(&mut self, value: &mut i64) -> Option<()> {
        self.0.extend(value.to_ne_bytes());
        Some(())
    }

    fn text(&mut self, value: &mut CString) -> Option<()> {
        self.0.extend(value.to_bytes_with_nul());
        Some(())
    }

    fn longest_list(&self) -> usize {
        usize::MAX
    }
}

/// Takes the fields from the front of the bytes.
struct Reading<'a>(&'a [u8]);

impl Fields for Reading<'_> {
    fn number(&mut self, value: &mut i64) -> Option<()> {
        let (bytes, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        *value = i64::from_ne_bytes(*bytes);
        Some(())
    }

    fn text(&mut self, value: &mut CString) -> Option<()> {
        let text = CStr::from_bytes_until_nul(self.0).ok()?;
        self.0 = &self.0[text.to_bytes_with_nul().len()..];
        *value = text.into();
        Some(())
    }

    fn longest_list(&self) -> usize {
        // Every element takes at least one byte
        self.0.len()
    }
}

impl Plan {
    /// The plan of the steps that need no other process, without a socket.
    fn of(linux: &LinuxStart, settings: &Settings) -> Result<Self, HostError> {
        let mut plan = Plan {
            socket: NONE,
            cgroup: NONE,
            capabilities: linux.capabilities.map(|bits| bits as i64),
            no_new_privileges: linux.no_new_privileges,
            parent_fd: NONE,
            program: c_string(settings.program.as_os_str().as_bytes())?,
            program_fd: NONE,
            ..Plan::default()
        };
        if let Some(user) = &settings.credentials {
            plan.user = Some((user.uid.into(), user.gid.into()));
            plan.groups = user.groups.iter().map(|&group| group.into()).collect();
        }
        if let Some(groups) = &linux.groups {
            plan.groups = groups.iter().map(|&group| group.into()).collect();
            plan.own_groups = true;
        }
        plan.args = std::iter::once(&settings.name)
            .chain(&settings.args)
            .map(|arg| c_string(arg.as_str()))
            .collect::<Result<_, _>>()?;
        plan.env = settings
            .env
            .iter()
            .filter(|(name, _)| name != puy_unpack::executable::VAR)
            .map(|(name, value)| c_string(format!("{name}={value}")))
            .collect::<Result<_, _>>()?;
        Ok(plan)
    }

    fn fields<F: Fields>(&mut self, fields: &mut F) -> Option<()> {
        fields.number(&mut self.socket)?;
        fields.number(&mut self.cgroup)?;
        fields.list(&mut self.enter, |f, (fd, flag)| {
            f.number(fd)?;
            f.number(flag)
        })?;
        fields.number(&mut self.create)?;
        fields.flag(&mut self.root_user)?;
        fields.flag(&mut self.root_group)?;
        fields.flag(&mut self.groups_denied)?;
        fields.flag(&mut self.process_group)?;
        fields.option(&mut self.dir, F::text)?;
        fields.option(&mut self.user, |f, (uid, gid)| {
            f.number(uid)?;
            f.number(gid)
        })?;
        fields.list(&mut self.groups, F::number)?;
        fields.flag(&mut self.own_groups)?;
        fields.option(&mut self.capabilities, F::number)?;
        fields.flag(&mut self.no_new_privileges)?;
        fields.number(&mut self.death_signal)?;
        fields.number(&mut self.parent)?;
        fields.number(&mut self.parent_fd)?;
        fields.text(&mut self.program)?;
        fields.number(&mut self.program_fd)?;
        fields.list(&mut self.args, F::text)?;
        fields.list(&mut self.env, F::text)
    }

    /// The plan as its length and its bytes.
    fn encode(&mut self) -> Vec<u8> {
        let mut writing = Writing(vec![0; 8]);
        self.fields(&mut writing).expect("writing never fails");
        let len = (writing.0.len() - 8) as u64;
        writing.0[..8].copy_from_slice(&len.to_ne_bytes());
        writing.0
    }

    fn read(from: &mut impl Read) -> io::Result<Plan> {
        let mut len = [0; 8];
        from.read_exact(&mut len)?;
        let mut bytes = Vec::new();
        from.take(u64::from_ne_bytes(len)).read_to_end(&mut bytes)?;
        let mut plan = Plan::default();
        plan.fields(&mut Reading(&bytes))
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(plan)
    }

    /// The descriptors the steps use.
    fn descriptors(&self) -> Vec<RawFd> {
        [self.socket, self.cgroup, self.parent_fd, self.program_fd]
            .into_iter()
            .chain(self.enter.iter().map(|(fd, _)| *fd))
            .filter(|&fd| fd != NONE)
            .map(|fd| fd as RawFd)
            .collect()
    }
}

/// A start that is ready for the `fork`.
pub(super) struct Start {
    plan: Plan,
    /// This program, to go on in ([`continue_start`]).
    through: Option<Program>,
    ours: UnixStream,
    theirs: UnixStream,
    maps: Option<Maps>,
    cgroup: String,
    dir: String,
    /// What the numbers in the plan stand for, open until the child has started.
    _files: Vec<OwnedFd>,
    _namespaces: Vec<Arc<OwnedOsHandle>>,
}

/// The text of the maps of a new user namespace.
struct Maps {
    user: String,
    group: String,
}

impl Maps {
    fn of(linux: &LinuxStart) -> Self {
        let text = |ranges: &[IdRange], own: u32| {
            if ranges.is_empty() {
                return format!("0 {own} 1\n");
            }
            ranges
                .iter()
                .map(|range| format!("{} {} {}\n", range.inside, range.outside, range.count))
                .collect()
        };
        // SAFETY: both have no preconditions.
        let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
        Self {
            user: text(&linux.user_map, uid),
            group: text(&linux.group_map, gid),
        }
    }

    /// Writes the maps of the process `pid`, and tells whether it may set its groups: without
    /// privileges the group map needs that denied first.
    fn write(&self, pid: libc::pid_t) -> io::Result<u8> {
        let write = |file: &str, text: &str| {
            File::options()
                .write(true)
                .open(format!("/proc/{pid}/{file}"))?
                .write_all(text.as_bytes())
        };
        write("uid_map", &self.user)?;
        match write("gid_map", &self.group) {
            Err(error) if error.raw_os_error() == Some(libc::EPERM) => {
                write("setgroups", "deny")?;
                write("gid_map", &self.group)?;
                Ok(GROUPS_DENIED)
            }
            result => result.map(|()| GROUPS_ALLOWED),
        }
    }
}

/// Whether `/proc` counts the processes like this one does. It does not in a new PID namespace
/// until it is mounted again: the ID of a child would be another process there.
fn proc_is_own() -> bool {
    std::fs::read_link("/proc/self")
        .is_ok_and(|link| link.to_str() == Some(&std::process::id().to_string()))
}

fn has_zero(ranges: &[IdRange]) -> bool {
    ranges.is_empty() || ranges.iter().any(|range| range.inside == 0)
}

fn c_string(text: impl Into<Vec<u8>>) -> Result<CString, HostError> {
    CString::new(text).map_err(|_| {
        HostError::new(
            HostErrorKind::InvalidInput,
            "an argument or a variable contains #0",
        )
    })
}

fn number(fd: &impl AsRawFd) -> i64 {
    i64::from(fd.as_raw_fd())
}

impl Start {
    pub(super) fn new(linux: LinuxStart, settings: Settings) -> Result<Self, HostError> {
        let (ours, theirs) = UnixStream::pair().map_err(super::from_io)?;
        let mut files = Vec::new();
        let mut plan = Plan {
            socket: number(&theirs),
            create: linux
                .new_namespaces
                .iter()
                .fold(0, |flags, &kind| flags | i64::from(clone_flag(kind))),
            process_group: settings.new_process_group,
            ..Plan::of(&linux, &settings)?
        };
        let cgroup = linux.cgroup.clone().unwrap_or_default();
        if linux.cgroup.is_some() {
            // Opened here, where nothing has changed yet
            let file = File::options()
                .write(true)
                .open(Path::new(&cgroup).join("cgroup.procs"))
                .map_err(|error| Step::Cgroup.error(&error, &cgroup, ""))?;
            // A frozen cgroup would stop the start halfway, and the parent with it
            let events = std::fs::read_to_string(Path::new(&cgroup).join("cgroup.events"));
            if events.is_ok_and(|events| events.lines().any(|line| line == "frozen 1")) {
                return Err(HostError::new(
                    HostErrorKind::InvalidOperation,
                    format!("the cgroup `{cgroup}` is frozen"),
                ));
            }
            plan.cgroup = number(&file);
            files.push(file.into());
        }
        let mut through = None;
        if enters_mounts(&linux) {
            // The program starts where the entered namespace has its root
            plan.dir = settings.dir.clone().map(c_string).transpose()?;
            through = Some(Program::this()?);
        } else if linux.own_program && linux.new_namespaces.contains(&Namespace::Mount) {
            let program = Program::open(&settings.program)?;
            plan.program_fd = number(&program.file);
            files.push(program.file);
        }
        let mut namespaces = Vec::new();
        if let Some(enter) = linux.enter.clone() {
            // The user namespace first: it gives the capabilities to enter the others
            let (user, others): (Vec<_>, Vec<_>) = enter
                .handles
                .into_iter()
                .partition(|(kind, _)| *kind == Namespace::User);
            plan.root_user = !user.is_empty();
            plan.root_group = plan.root_user;
            plan.groups_denied = enter.groups_denied;
            for (kind, handle) in user.into_iter().chain(others) {
                let OwnedOsHandle::Fd(fd) = &*handle;
                plan.enter.push((number(fd), i64::from(clone_flag(kind))));
                namespaces.push(handle);
            }
        }
        let new_user = linux.new_namespaces.contains(&Namespace::User);
        if new_user && !proc_is_own() {
            return Err(HostError::new(
                HostErrorKind::InvalidOperation,
                "a new user namespace needs the /proc of the own PID namespace, which is not mounted",
            ));
        }
        let maps = new_user.then(|| {
            plan.root_user = has_zero(&linux.user_map);
            plan.root_group = has_zero(&linux.group_map);
            Maps::of(&linux)
        });
        if settings.kill_on_parent_exit {
            plan.death_signal = libc::SIGKILL.into();
            plan.parent = std::process::id().into();
            // SAFETY: getpid has no preconditions.
            if let Ok(fd) = super::opened::open_pidfd(unsafe { libc::getpid() }) {
                plan.parent_fd = number(&fd);
                files.push(fd);
            }
        }
        if plan.program_fd != NONE {
            let mut variable = format!("{}=", puy_unpack::executable::VAR).into_bytes();
            variable.extend(settings.program.as_os_str().as_bytes());
            plan.env.push(c_string(variable)?);
        }
        Ok(Self {
            plan,
            through,
            ours,
            theirs,
            maps,
            cgroup,
            dir: settings.dir.unwrap_or_default(),
            _files: files,
            _namespaces: namespaces,
        })
    }

    /// Starts the child with the standard streams and the working directory of `command`, and
    /// returns its ID. Called on the thread that reaps the children, which nothing else starts
    /// or waits for meanwhile.
    pub(super) fn spawn(self, command: &mut Command) -> Result<u32, HostError> {
        let link = Link {
            ours: self.ours,
            theirs: self.theirs,
            maps: self.maps,
        };
        let (mut between, heard) = match self.through {
            None => link.spawn(command, self.plan)?,
            Some(this) => link.spawn_through(command, self.plan, this)?,
        };
        // The in-between process has done its part or failed
        let _ = between.wait();
        let error = match (heard.failure, heard.pid) {
            (None, Some(pid)) => return Ok(pid as u32),
            (None, None) => HostError::other("the start of the child ended early"),
            (Some((step, error)), _) => step.error(&error, &self.cgroup, &self.dir),
        };
        if let Some(pid) = heard.pid {
            wait_for(pid);
        }
        Err(error)
    }
}

/// The socket between the parent and the child, and the maps the parent writes for it.
struct Link {
    ours: UnixStream,
    theirs: UnixStream,
    maps: Option<Maps>,
}

/// What the parent heard until the child ran its program or failed.
#[derive(Default)]
struct Heard {
    pid: Option<libc::pid_t>,
    failure: Option<(Step, io::Error)>,
}

impl Link {
    /// Does the steps between the `fork` and the `exec`.
    fn spawn(self, command: &mut Command, plan: Plan) -> Result<(Child, Heard), HostError> {
        let ready = Ready::new(plan);
        // SAFETY: the steps are async-signal-safe, and what they use is open and lives in the
        // closure. They do not return.
        unsafe { command.pre_exec(move || ready.run()) };
        let Self { ours, theirs, maps } = self;
        if maps.is_none() {
            let between = command.spawn().map_err(super::from_io)?;
            drop(theirs);
            return Ok((between, hear(ours, None)));
        }
        // `Command::spawn` returns after the `exec` of the child, which waits for the maps: another
        // thread writes them
        std::thread::scope(|scope| {
            let hearing = std::thread::Builder::new()
                .spawn_scoped(scope, || hear(ours, maps))
                .map_err(super::from_io)?;
            let between = command.spawn();
            drop(theirs);
            let heard = hearing.join().expect("hearing does not panic");
            Ok((between.map_err(super::from_io)?, heard))
        })
    }

    /// Starts `this` program once more, which does the steps ([`continue_start`]).
    fn spawn_through(
        self,
        command: &mut Command,
        mut plan: Plan,
        this: Program,
    ) -> Result<(Child, Heard), HostError> {
        let kept = plan.descriptors();
        let exec = this.exec(self.theirs.as_raw_fd())?;
        // SAFETY: fcntl and execveat are async-signal-safe, and what they use is open and lives in
        // the closure.
        unsafe {
            command.pre_exec(move || {
                for &fd in &kept {
                    check(libc::fcntl(fd, libc::F_SETFD, 0))?;
                }
                Err(exec.run())
            });
        }
        let between = command
            .spawn()
            .map_err(|error| HostError::at_step("cannot start this program again", &error))?;
        // With its last descriptor the mount is gone, and no process can change it any more: before
        // the plan, without which the new process enters nothing
        drop(this);
        drop(self.theirs);
        let _ = (&self.ours).write_all(&plan.encode()); // hear() tells when the process has ended
        Ok((between, hear(self.ours, self.maps)))
    }
}

/// Reads the messages until the child ran its program or failed, and writes the maps when asked.
fn hear(mut socket: UnixStream, maps: Option<Maps>) -> Heard {
    let mut heard = Heard::default();
    let mut bytes = [0; Message::LEN];
    while socket.read_exact(&mut bytes).is_ok() {
        match Message::decode(bytes) {
            Some(Message::Started(pid)) => heard.pid = Some(pid),
            Some(Message::Failed(step, errno)) => {
                heard.failure = Some((step, io::Error::from_raw_os_error(errno)));
            }
            Some(Message::Maps(pid)) => {
                let written = match &maps {
                    Some(maps) => maps.write(pid),
                    None => Err(io::ErrorKind::InvalidData.into()),
                };
                match written.and_then(|groups| socket.write_all(&[groups])) {
                    Ok(()) => {}
                    Err(error) => {
                        heard.failure = Some((Step::Maps, error));
                        // The process ends, and with it the messages
                        let _ = socket.shutdown(std::net::Shutdown::Write);
                    }
                }
            }
            None => break,
        }
    }
    heard
}

/// Reaps the child `pid`, which failed before its program and ends at once.
fn wait_for(pid: libc::pid_t) {
    // SAFETY: a child of this process that nobody else knows; no status is asked for.
    while unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } == -1
        && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
    {}
}

fn guard_error(error: &io::Error) -> HostError {
    HostError::at_step("cannot protect the executable of this program", error)
}

/// A program open to run in a namespace from which its file cannot be written.
struct Program {
    /// What it is started as, and the path it finds itself by.
    path: PathBuf,
    file: OwnedFd,
}

impl Program {
    /// This program, if it goes on with starts.
    fn this() -> Result<Self, HostError> {
        if !CONTINUES.load(Ordering::Relaxed) {
            return Err(HostError::unsupported(
                "this program cannot start a child in the mount namespace of a process",
            ));
        }
        // A program unpacked into memory or run by a loader starts again from its own file
        let path = match crate::os::outer_executable() {
            Some(outer) => outer.to_owned(),
            None => puy_unpack::executable::current_exe().map_err(|error| guard_error(&error))?,
        };
        let file = if crate::os::outer_executable().is_some() {
            &path
        } else {
            Path::new("/proc/self/exe")
        };
        Ok(Self {
            file: protected(file).map_err(|error| guard_error(&error))?,
            path,
        })
    }

    /// The program at `path`.
    fn open(path: &Path) -> Result<Self, HostError> {
        Ok(Self {
            file: protected(path).map_err(|error| guard_error(&error))?,
            path: path.to_owned(),
        })
    }

    /// The `exec` of this program that goes on with a start over `socket`.
    fn exec(&self, socket: RawFd) -> Result<Exec, HostError> {
        let variable = |name: &std::ffi::OsStr, value: &std::ffi::OsStr| {
            let mut text = name.to_owned();
            text.push("=");
            text.push(value);
            c_string(text.into_vec())
        };
        let mut env = std::env::vars_os()
            .filter(|(name, _)| name != START_VAR && name != puy_unpack::executable::VAR)
            .map(|(name, value)| variable(&name, &value))
            .collect::<Result<Vec<_>, _>>()?;
        env.push(variable(
            puy_unpack::executable::VAR.as_ref(),
            self.path.as_os_str(),
        )?);
        env.push(variable(START_VAR.as_ref(), socket.to_string().as_ref())?);
        Ok(Exec {
            program: CString::default(),
            fd: self.file.as_raw_fd(),
            args: Strings::new(vec![c_string(self.path.as_os_str().as_bytes())?]),
            env: Strings::new(env),
        })
    }
}

/// The file at `path` open to run, so that the process it becomes offers no way to write it: from
/// a mount of its own that is read-only, or where the system or the permissions have none, from a
/// copy in memory that is sealed.
fn protected(path: &Path) -> io::Result<OwnedFd> {
    read_only_mount(path).or_else(|_| sealed_copy(path))
}

fn read_only_mount(path: &Path) -> io::Result<OwnedFd> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    detached_mount(&path, MOUNT_ATTR_RDONLY, false)
}

/// Read-only, for [`detached_mount`].
const MOUNT_ATTR_RDONLY: u64 = 1;

/// A copy of the mount that shows `path`, with it as the root and not part of any namespace yet,
/// which has the attributes `set` more. With `below`, so are the mounts below it. The kernel may
/// have no such call (`ENOSYS`; 5.2, and 5.12 for attributes).
pub(super) fn detached_mount(path: &CStr, set: u64, below: bool) -> io::Result<OwnedFd> {
    // The same numbers on every architecture; not all C libraries have them
    const SYS_OPEN_TREE: c_long = 428;
    const SYS_MOUNT_SETATTR: c_long = 442;
    const OPEN_TREE_CLONE: c_int = 1;
    const AT_RECURSIVE: c_int = 0x8000;
    let below = if below { AT_RECURSIVE } else { 0 };
    // attr_set, attr_clr, propagation, userns_fd
    let attributes = [set, 0, 0, 0u64];
    // SAFETY: `path` is a C string and `attributes` a `struct mount_attr` of the length given. The
    // descriptor is new and has no other owner.
    unsafe {
        let fd = check(libc::syscall(
            SYS_OPEN_TREE,
            libc::AT_FDCWD,
            path.as_ptr(),
            OPEN_TREE_CLONE | libc::O_CLOEXEC | below,
        ))?;
        let mount = OwnedFd::from_raw_fd(fd as RawFd);
        if set == 0 {
            return Ok(mount);
        }
        check(libc::syscall(
            SYS_MOUNT_SETATTR,
            mount.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH | below,
            attributes.as_ptr(),
            size_of_val(&attributes),
        ))?;
        Ok(mount)
    }
}

/// The copy is kept for the next start: nothing can change it.
fn sealed_copy(path: &Path) -> io::Result<OwnedFd> {
    type Identity = (u64, u64, u64, i64, i64);
    static COPY: Mutex<Option<(Identity, OwnedFd)>> = Mutex::new(None);
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_CLOEXEC)
        .open(path)?;
    let metadata = file.metadata()?;
    let identity = (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    );
    let mut copy = COPY.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((of, fd)) = &*copy
        && *of == identity
    {
        return fd.try_clone();
    }
    let fd = OwnedFd::from(puy_unpack::sealed_copy(c"puy", &file)?);
    let result = fd.try_clone();
    *copy = Some((identity, fd));
    result
}

/// C strings and the array of pointers to them that `exec` takes.
struct Strings {
    /// Owns what the pointers point to.
    _strings: Vec<CString>,
    pointers: Vec<*const c_char>,
}

// SAFETY: the pointers go to the strings the value owns, which nothing changes.
unsafe impl Send for Strings {}
// SAFETY: as above.
unsafe impl Sync for Strings {}

impl Strings {
    fn new(strings: Vec<CString>) -> Self {
        Self {
            pointers: strings
                .iter()
                .map(|text| text.as_ptr())
                .chain([std::ptr::null()])
                .collect(),
            _strings: strings,
        }
    }
}

/// An `exec` with everything it takes.
struct Exec {
    program: CString,
    /// The open file to run in place of `program`, or -1.
    fd: RawFd,
    args: Strings,
    env: Strings,
}

impl Exec {
    /// Returns only the failure. Async-signal-safe.
    fn run(&self) -> io::Error {
        let (args, env) = (self.args.pointers.as_ptr(), self.env.pointers.as_ptr());
        // SAFETY: both arrays end with null, and their strings live as long as `self`.
        unsafe {
            if self.fd == -1 {
                libc::execve(self.program.as_ptr(), args, env);
            } else {
                libc::syscall(
                    libc::SYS_execveat,
                    self.fd,
                    c"".as_ptr(),
                    args,
                    env,
                    libc::AT_EMPTY_PATH,
                );
            }
        }
        io::Error::last_os_error()
    }
}

/// The result of a system call that returns -1 on a failure. Async-signal-safe.
pub(super) fn check<T: Copy + PartialEq + From<i8>>(result: T) -> io::Result<T> {
    if result == T::from(-1) {
        return Err(io::Error::last_os_error());
    }
    Ok(result)
}

/// A plan with all that its steps need made in advance: they may run after a `fork` of a process
/// with threads, where nothing may allocate or lock.
struct Ready {
    socket: RawFd,
    cgroup: Option<RawFd>,
    enter: Vec<(RawFd, c_int)>,
    create: c_int,
    plan: Plan,
    groups: Vec<libc::gid_t>,
    exec: Exec,
    /// `/bin/sh` with the program as its script: what `execvp` does for a file that is neither a
    /// binary nor says what runs it.
    shell: Exec,
}

type StepResult = Result<(), (Step, io::Error)>;

fn at<T>(step: Step, result: io::Result<T>) -> Result<T, (Step, io::Error)> {
    result.map_err(|error| (step, error))
}

impl Ready {
    fn new(mut plan: Plan) -> Self {
        let args = std::mem::take(&mut plan.args);
        let env = std::mem::take(&mut plan.env);
        let script = [c"/bin/sh".to_owned(), plan.program.clone()]
            .into_iter()
            .chain(args.iter().skip(1).cloned())
            .collect();
        Self {
            socket: plan.socket as RawFd,
            cgroup: (plan.cgroup != NONE).then_some(plan.cgroup as RawFd),
            enter: plan
                .enter
                .iter()
                .map(|&(fd, flag)| (fd as RawFd, flag as c_int))
                .collect(),
            create: plan.create as c_int,
            groups: plan
                .groups
                .iter()
                .map(|&group| group as libc::gid_t)
                .collect(),
            exec: Exec {
                program: plan.program.clone(),
                fd: plan.program_fd as RawFd,
                args: Strings::new(args),
                env: Strings::new(env.clone()),
            },
            shell: Exec {
                program: c"/bin/sh".to_owned(),
                fd: -1,
                args: Strings::new(script),
                env: Strings::new(env),
            },
            plan,
        }
    }

    /// Does the steps in the in-between process, and runs the program in the child.
    fn run(&self) -> ! {
        let mut denied = self.plan.groups_denied;
        let result = self
            .before_child(&mut denied)
            .and_then(|()| self.child(denied));
        if let Err((step, error)) = result {
            self.send(Message::Failed(step, error.raw_os_error().unwrap_or(0)));
        }
        // SAFETY: _exit has no preconditions, and runs nothing of the parent's.
        unsafe { libc::_exit(127) }
    }

    fn send(&self, message: Message) {
        let bytes = message.encode();
        // SAFETY: `bytes` has the length given. Without a parent there is nobody to tell.
        unsafe {
            libc::send(
                self.socket,
                bytes.as_ptr().cast(),
                bytes.len(),
                libc::MSG_NOSIGNAL,
            )
        };
    }

    /// What counts for the next child, up to the `fork` that makes it.
    fn before_child(&self, denied: &mut bool) -> StepResult {
        // SAFETY: system calls on descriptors that are open and numbers.
        unsafe {
            // The namespaces below may hide the parent: without a pidfd this is the only look
            if self.plan.parent != 0 && i64::from(libc::getppid()) != self.plan.parent {
                libc::_exit(127);
            }
            // "0" is the process that writes
            if let Some(fd) = self.cgroup {
                at(
                    Step::Cgroup,
                    check(libc::write(fd, c"0".as_ptr().cast(), 1)),
                )?;
            }
            for &(fd, flag) in &self.enter {
                at(Step::Enter, check(libc::setns(fd, flag)))?;
            }
            if self.create != 0 {
                at(Step::Create, check(libc::unshare(self.create)))?;
            }
            if self.create & libc::CLONE_NEWUSER != 0 {
                self.send(Message::Maps(libc::getpid()));
                match self.answer() {
                    Some(groups) => *denied = groups == GROUPS_DENIED,
                    // The parent knows why
                    None => libc::_exit(127),
                }
            }
        }
        self.become_root(*denied)?;
        if self.create & libc::CLONE_NEWNS != 0 {
            at(Step::Private, make_mounts_private())?;
        }
        if self.create & libc::CLONE_NEWNET != 0 {
            at(Step::Loopback, start_loopback())?;
        }
        // From its first moment the child is in sight of the PID namespace, and until its `exec` it
        // runs the file of this program and has a copy of its memory: no process of the namespace
        // must get at them. The `exec` undoes this. Not before the maps, whose files would become
        // those of root
        at(Step::Fork, control(libc::PR_SET_DUMPABLE, 0))?;
        // Again a child of the parent: a PID namespace only counts for the next child, and the
        // parent waits for it like for any other. The child gets a copy of the stack.
        let flags = libc::CLONE_PARENT | libc::SIGCHLD;
        let unused: c_long = 0;
        // SAFETY: without CLONE_VM and with a null stack this is a `fork`; the order of the last
        // arguments depends on the architecture, and all are 0.
        let pid = at(
            Step::Fork,
            check(unsafe {
                libc::syscall(
                    libc::SYS_clone,
                    flags as c_long,
                    unused,
                    unused,
                    unused,
                    unused,
                )
            }),
        )?;
        if pid != 0 {
            self.send(Message::Started(pid as libc::pid_t));
            // SAFETY: as in `run`.
            unsafe { libc::_exit(0) };
        }
        Ok(())
    }

    /// Waits for the byte the parent answers with; `None` when it refuses or has ended.
    fn answer(&self) -> Option<u8> {
        let mut byte = 0u8;
        loop {
            // SAFETY: one writable byte.
            let count = unsafe { libc::read(self.socket, (&raw mut byte).cast(), 1) };
            match count {
                1 => return Some(byte),
                -1 if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => {}
                _ => return None,
            }
        }
    }

    /// Becomes the user and the group 0 of the user namespace just created or entered.
    fn become_root(&self, denied: bool) -> StepResult {
        if self.plan.root_group {
            if !denied {
                // The groups of the parent mean nothing in the namespace
                at(Step::Root, set_groups(&[]))?;
            }
            at(Step::Root, set_group(0))?;
        }
        if self.plan.root_user {
            at(Step::Root, set_user(0))?;
        }
        Ok(())
    }

    /// What the child, or the thread of a [`Replacement`], does for itself, and then its program.
    fn child(&self, denied: bool) -> StepResult {
        // SAFETY: system calls on numbers and a C string.
        unsafe {
            // Here and not in the in-between process, whose ID would become the group's
            if self.plan.process_group {
                at(Step::Group, check(libc::setpgid(0, 0)))?;
            }
            if let Some(dir) = &self.plan.dir {
                at(Step::Dir, check(libc::chdir(dir.as_ptr())))?;
            }
        }
        self.privileges(denied)?;
        // SAFETY: prctl with integer arguments, and kill on the own process.
        unsafe {
            if self.plan.no_new_privileges {
                at(Step::NoNewPrivileges, control(libc::PR_SET_NO_NEW_PRIVS, 1))?;
            }
            // Again: a change of the user may have undone it
            at(Step::Program, control(libc::PR_SET_DUMPABLE, 0))?;
            if self.plan.death_signal != 0 {
                // A change of the user clears it, so it comes last
                at(
                    Step::Parent,
                    control(libc::PR_SET_PDEATHSIG, self.plan.death_signal as _),
                )?;
                // The parent may have ended before. `getppid` is 0 in a new PID namespace
                if self.plan.parent_fd != NONE && has_ended(self.plan.parent_fd as RawFd) {
                    libc::kill(libc::getpid(), libc::SIGKILL);
                    libc::_exit(127);
                }
            }
        }
        let mut error = self.exec.run();
        if error.raw_os_error() == Some(libc::ENOEXEC) {
            error = self.shell.run();
        }
        Err((Step::Program, error))
    }

    /// Sets the groups, the user and the capabilities, in the order in which each step still has
    /// the privileges it needs.
    fn privileges(&self, denied: bool) -> StepResult {
        let keep = self.plan.capabilities.map(|bits| bits as u64);
        if let Some(keep) = keep {
            at(Step::Capabilities, limit_capabilities(keep))?;
        }
        if self.plan.own_groups || (self.plan.user.is_some() && !denied) {
            at(Step::Groups, set_groups(&self.groups))?;
        }
        if let Some((uid, gid)) = self.plan.user {
            if keep.is_some() {
                at(Step::Capabilities, control(libc::PR_SET_KEEPCAPS, 1))?;
            }
            at(Step::User, set_group(gid as libc::gid_t))?;
            at(Step::User, set_user(uid as libc::uid_t))?;
        }
        if let Some(keep) = keep {
            at(Step::Capabilities, set_capabilities(keep))?;
        }
        Ok(())
    }
}

fn control(operation: c_int, argument: libc::c_ulong) -> io::Result<c_int> {
    let unused: libc::c_ulong = 0;
    // SAFETY: only called for the operations that take integers.
    check(unsafe { libc::prctl(operation, argument, unused, unused, unused) })
}

// The system calls rather than the functions of the C library, which look for the other threads of
// the process, and these did not come along with the `fork`.

fn set_groups(groups: &[libc::gid_t]) -> io::Result<c_long> {
    // SAFETY: the array has the length given.
    check(unsafe { libc::syscall(libc::SYS_setgroups, groups.len(), groups.as_ptr()) })
}

fn set_group(gid: libc::gid_t) -> io::Result<c_long> {
    // SAFETY: integers only.
    check(unsafe { libc::syscall(libc::SYS_setresgid, gid, gid, gid) })
}

fn set_user(uid: libc::uid_t) -> io::Result<c_long> {
    // SAFETY: integers only.
    check(unsafe { libc::syscall(libc::SYS_setresuid, uid, uid, uid) })
}

/// Takes all but `keep` out of the set that bounds what any later program can get.
fn limit_capabilities(keep: u64) -> io::Result<()> {
    for capability in 0..u64::BITS {
        // SAFETY: prctl with integer arguments.
        match unsafe { libc::prctl(libc::PR_CAPBSET_READ, libc::c_ulong::from(capability)) } {
            0 => {}
            // After the last one the kernel knows
            -1 => break,
            _ if keep >> capability & 1 == 1 => {}
            _ => {
                control(libc::PR_CAPBSET_DROP, libc::c_ulong::from(capability))?;
            }
        }
    }
    Ok(())
}

/// Makes `keep` the capabilities of this process and of its program. Any user but 0 loses them at
/// the `exec` unless they are in the ambient set.
fn set_capabilities(keep: u64) -> io::Result<()> {
    /// `struct __user_cap_header_struct`
    #[repr(C)]
    struct Header {
        version: u32,
        pid: c_int,
    }
    /// `struct __user_cap_data_struct`
    #[repr(C)]
    struct Data {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }
    const VERSION_3: u32 = 0x2008_0522;
    // SAFETY: geteuid has no preconditions.
    let ambient = unsafe { libc::geteuid() } != 0;
    let half = |half: u32| {
        let kept = (keep >> (32 * half)) as u32;
        Data {
            effective: kept,
            permitted: kept,
            inheritable: if ambient { kept } else { 0 },
        }
    };
    let header = Header {
        version: VERSION_3,
        pid: 0,
    };
    let data = [half(0), half(1)];
    control(libc::PR_CAP_AMBIENT, libc::PR_CAP_AMBIENT_CLEAR_ALL as _)?;
    // SAFETY: version 3 takes one header and two halves.
    check(unsafe { libc::syscall(libc::SYS_capset, &raw const header, data.as_ptr()) })?;
    if ambient {
        for capability in (0..u64::BITS).filter(|bit| keep >> bit & 1 == 1) {
            let unused: libc::c_ulong = 0;
            // SAFETY: prctl with integer arguments.
            check(unsafe {
                libc::prctl(
                    libc::PR_CAP_AMBIENT,
                    libc::PR_CAP_AMBIENT_RAISE as libc::c_ulong,
                    libc::c_ulong::from(capability),
                    unused,
                    unused,
                )
            })?;
        }
    }
    Ok(())
}

/// Keeps what is mounted in this mount namespace from the one it is a copy of.
fn make_mounts_private() -> io::Result<c_int> {
    // SAFETY: C strings, and null where the operation takes nothing.
    check(unsafe {
        libc::mount(
            std::ptr::null(),
            c"/".as_ptr(),
            std::ptr::null(),
            libc::MS_REC | libc::MS_PRIVATE,
            std::ptr::null(),
        )
    })
}

/// Starts `lo`, which a new network namespace has but stopped.
fn start_loopback() -> io::Result<()> {
    // SAFETY: `request` is one writable `struct ifreq`, in which the flags are the field that both
    // operations use. The descriptor is new and closed here.
    unsafe {
        let socket = check(libc::socket(
            libc::AF_INET,
            libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
            0,
        ))?;
        let socket = OwnedFd::from_raw_fd(socket);
        let mut request: libc::ifreq = std::mem::zeroed();
        for (to, from) in request.ifr_name.iter_mut().zip(b"lo") {
            *to = *from as c_char;
        }
        check(libc::ioctl(
            socket.as_raw_fd(),
            libc::SIOCGIFFLAGS as _,
            &raw mut request,
        ))?;
        request.ifr_ifru.ifru_flags |= libc::IFF_UP as libc::c_short;
        check(libc::ioctl(
            socket.as_raw_fd(),
            libc::SIOCSIFFLAGS as _,
            &raw mut request,
        ))?;
    }
    Ok(())
}

/// Whether the process of the pidfd has ended. Async-signal-safe.
fn has_ended(fd: RawFd) -> bool {
    let mut poll = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one writable record.
    unsafe { libc::poll(&raw mut poll, 1, 0) > 0 }
}

/// The signal that this process asked to get at the end of its parent, when it began (0: none).
static DEATH_SIGNAL: AtomicI32 = AtomicI32::new(0);

/// Another program in the place of this one (`TCommand.Exec`): the thread that runs its steps
/// changes its own privileges, and the other threads keep theirs when it fails.
pub(super) struct Replacement {
    ready: Ready,
    failed: Arc<Mutex<Option<Step>>>,
}

impl Replacement {
    pub(super) fn new(linux: &LinuxStart, settings: &Settings) -> Result<Self, HostError> {
        let plan = Plan {
            // Only the thread that asked for it has it
            death_signal: DEATH_SIGNAL.load(Ordering::Relaxed).into(),
            ..Plan::of(linux, settings)?
        };
        Ok(Self {
            ready: Ready::new(plan),
            failed: Arc::default(),
        })
    }

    /// Makes `command` do the steps and run the program. [`FailedStep`] knows which failed.
    pub(super) fn configure(self, command: &mut Command) -> FailedStep {
        let failed = FailedStep(Arc::clone(&self.failed));
        // SAFETY: for `Command::exec`, where no `fork` limits what the closure may do.
        unsafe {
            command.pre_exec(move || match self.ready.child(false) {
                Ok(()) => Ok(()),
                Err((step, error)) => {
                    *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(step);
                    Err(error)
                }
            })
        };
        failed
    }
}

/// The step at which a [`Replacement`] failed.
pub(super) struct FailedStep(Arc<Mutex<Option<Step>>>);

impl FailedStep {
    pub(super) fn error(&self, error: &io::Error) -> HostError {
        match *self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(step) => step.error(error, "", ""),
            None => HostError::from_io(error),
        }
    }
}

/// Whether other processes may look into this one: a thread that changes its privileges takes
/// that from the whole process.
pub(super) struct Dumpable(c_int);

impl Dumpable {
    pub(super) fn now() -> Self {
        Self(control(libc::PR_GET_DUMPABLE, 0).unwrap_or(0))
    }

    pub(super) fn restore(self) {
        if self.0 == 1 {
            // It takes no privileges, and there is nobody to tell of a failure
            let _ = control(libc::PR_SET_DUMPABLE, 1);
        }
    }
}

/// Gives this thread a working directory and descriptors of its own; `false` where that is
/// refused (the seccomp profile of a container may forbid `unshare`).
pub(super) fn separate_thread() -> bool {
    // SAFETY: integers only.
    unsafe { libc::unshare(libc::CLONE_FS | libc::CLONE_FILES) == 0 }
}

/// See [`super::continue_start`].
pub(super) fn continue_start() {
    let mut signal: c_int = 0;
    // SAFETY: the operation writes one integer.
    unsafe { libc::prctl(libc::PR_GET_PDEATHSIG, &raw mut signal) };
    DEATH_SIGNAL.store(signal, Ordering::Relaxed);
    let socket = std::env::var_os(START_VAR);
    if socket.is_some() {
        // SAFETY: the process has no other thread yet, so nothing reads the environment meanwhile.
        unsafe { std::env::remove_var(START_VAR) };
    }
    // A program that runs with more privileges than its caller (setuid) takes no orders from it
    // SAFETY: getauxval only reads.
    if unsafe { libc::getauxval(libc::AT_SECURE) } != 0 {
        return;
    }
    CONTINUES.store(true, Ordering::Relaxed);
    let Some(socket) = socket
        .and_then(|value| value.to_str()?.parse::<RawFd>().ok())
        .filter(|&socket| socket >= 0)
    else {
        return;
    };
    // SAFETY: the parent left the descriptor open for this process, which ends below.
    let mut stream = unsafe { UnixStream::from_raw_fd(socket) };
    match Plan::read(&mut stream) {
        Ok(plan) => {
            // SAFETY: the descriptors of the plan came along through the `exec` for the steps
            // below, and SIGPIPE goes back to what a program expects: the start of a Rust program
            // ignored it.
            unsafe {
                for fd in plan.descriptors() {
                    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                }
                libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            }
            Ready::new(plan).run()
        }
        // The parent hears the end of the socket
        Err(_) => std::process::exit(127),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every field crosses to the process that goes on with a start.
    #[test]
    fn plans_round_trip() {
        let plan = Plan {
            socket: 3,
            cgroup: NONE,
            enter: vec![(4, 5), (6, 7)],
            create: 8,
            root_user: true,
            root_group: false,
            groups_denied: true,
            process_group: true,
            dir: Some(c"/a b".to_owned()),
            user: Some((9, 10)),
            groups: vec![11, 12],
            own_groups: true,
            capabilities: Some(-1),
            no_new_privileges: true,
            death_signal: 16,
            parent: 13,
            parent_fd: 14,
            program: c"/bin/x".to_owned(),
            program_fd: 15,
            args: vec![c"x".to_owned(), c"".to_owned()],
            env: vec![c"A=1".to_owned()],
        };
        for plan in [plan, Plan::default()] {
            let bytes = plan.clone().encode();
            assert_eq!(Plan::read(&mut &bytes[..]).unwrap(), plan);
            // A plan cut short is none
            let mut cut = bytes[..bytes.len() - 1].to_vec();
            assert!(Plan::read(&mut &cut[..]).is_err());
            cut.truncate(4);
            assert!(Plan::read(&mut &cut[..]).is_err());
        }
    }

    // A length that the bytes cannot hold is refused before anything of that size is allocated.
    #[test]
    fn a_list_longer_than_the_bytes_is_refused() {
        let mut bytes = Vec::new();
        bytes.extend((1i64 << 40).to_ne_bytes());
        bytes.extend([0; 8]);
        let mut list: Vec<i64> = Vec::new();
        let read = Reading(&bytes).list(&mut list, Reading::number);
        assert_eq!((read, list.len()), (None, 0));
    }

    // Each message is read back as it was sent, and other bytes are none.
    #[test]
    fn messages_round_trip() {
        let failures = Step::ALL.map(|step| Message::Failed(step, libc::EPERM));
        for message in [Message::Maps(1), Message::Started(2)]
            .into_iter()
            .chain(failures)
        {
            assert_eq!(Message::decode(message.encode()), Some(message));
        }
        assert_eq!(Message::decode([0xff; Message::LEN]), None);
        let mut step = Message::Failed(Step::Program, 0).encode();
        step[4] += 1;
        assert_eq!(Message::decode(step), None);
    }

    // The file open to run is refused for writing, also from the sealed copy in memory, which
    // needs no privileges and is made once.
    #[test]
    fn a_sealed_copy_cannot_be_written() {
        let path = std::env::temp_dir().join(format!("puy-sealed-{}", std::process::id()));
        std::fs::write(&path, b"content").unwrap();
        let copy = sealed_copy(&path).unwrap();
        let again = sealed_copy(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let link = format!("/proc/self/fd/{}", copy.as_raw_fd());
        assert_eq!(std::fs::read(&link).unwrap(), b"content");
        let mut writable = File::options().write(true).open(&link).unwrap();
        let error = writable.write_all(b"other").unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::EPERM));
        let inode = |fd: OwnedFd| File::from(fd).metadata().unwrap().ino();
        assert_eq!(inode(copy), inode(again));
    }
}
