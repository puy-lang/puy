//! The section `process` (M7-78): the processes of a run, which the page's JavaScript starts
//! (`docs/spec/web.md` 3.10, 4.12; `docs/design/web-processes.md`). The glue's option `process`
//! gives a function `spawn(request)` that starts a child and returns its streams, its end and how
//! to signal it: a Worker with the same program, a real process of Node, or a fake of a test.
//! The options `stdout` and `stderr` give the run streams of bytes that its writes wait for, as a
//! process whose output is a pipe has.
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `process` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`]. The glue tells what the run has
//! with the export `puy_process` before the `HostSet` is made; without the option `process` the
//! run has no `Process`. What is passed to a child besides its standard streams belongs to the
//! sections `listeners` and `pipes`, which add their records to the request ([`encode`]).

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use puy_core::vm::StdoutBuffering;
use puy_host::{
    ByteStream, Child, Console, ExitStatus, HostError, HostErrorKind, HostFuture, HostSet, KillHow,
    NamedPipeListener, OutStream, PipeEnds, PipeNamespace, Process, ProcessUnavailable, SpawnSpec,
    StdioSpec, ready,
};

use crate::config::write_record;
use crate::pipes::PipeEnd;
use crate::sockets::PageNet;
use crate::value::JsValue;
use crate::wait::{self, Completion, Operation, Settled};

// The bits of the export `puy_process`
/// The run may start children.
const SPAWN: u32 = 1;
/// The standard output is a stream whose writes wait.
const STDOUT: u32 = 2;
/// The standard error is one.
const STDERR: u32 = 4;
/// The standard output is written out in blocks instead of lines.
const FULL_BUFFERING: u32 = 8;

/// The program that `TCommand.CreateSelf` starts: the glue gives `request.self` for it.
const SELF_PROGRAM: &str = "puy:self";

// The records of the request of a child, framed as the options of a run (`crate::config`)
const TAG_PROGRAM: u8 = 1;
const TAG_ARG: u8 = 2;
/// `NAME=VALUE`: the whole environment of the child.
const TAG_ENV: u8 = 3;
/// The working directory; none when the command does not set it.
const TAG_DIR: u8 = 4;
/// Three bytes: what the standard input, output and error are (`STDIO_*`).
const TAG_STDIO: u8 = 5;
/// One byte: the sum of `NEW_GROUP` and `KILL_ON_PARENT_EXIT`.
const TAG_FLAGS: u8 = 6;

const STDIO_INHERIT: u8 = 0;
const STDIO_NULL: u8 = 1;
const STDIO_PIPE: u8 = 2;
/// The standard error goes where the standard output does.
const STDIO_STDOUT: u8 = 3;
/// A pipe end handed over, which the section `pipes` describes in a record of its own.
const STDIO_HANDED: u8 = 4;

const NEW_GROUP: u8 = 1;
const KILL_ON_PARENT_EXIT: u8 = 2;

thread_local! {
    static FLAGS: Cell<u32> = const { Cell::new(0) };
    static PID: Cell<u32> = const { Cell::new(0) };
    /// Why the run cannot start children, if the glue said.
    static UNAVAILABLE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The writes the glue took without the VM waiting for them ([`Console::write_in_place`]).
    static UNWAITED: RefCell<Vec<Operation>> = const { RefCell::new(Vec::new()) };
}

/// The glue's options of the next run of the instance: the bits above, and the PID of the run
/// (0: it is no process of a tree). Read when the `HostSet` is made.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_process(flags: u32, pid: u32) {
    FLAGS.set(flags);
    PID.set(pid);
}

/// Why the next run of the instance cannot start children, for the exceptions the program gets
/// (`docs/spec/web.md` 4.12): UTF-8 in a buffer of `puy_alloc`, which this takes over. Read when
/// the `HostSet` is made.
///
/// # Safety
///
/// `ptr` and `len` are those of a buffer of `puy_alloc` that nobody else frees.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_process_unavailable(ptr: *mut u8, len: usize) {
    // SAFETY: the caller's promise
    let reason = unsafe { crate::entry::take(ptr, len) };
    UNAVAILABLE.set(Some(String::from_utf8_lossy(&reason).into_owned()));
}

fn has(flag: u32) -> bool {
    FLAGS.get() & flag != 0
}

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut HostSet) {
    if has(SPAWN) {
        host.process = Some(Box::new(PageProcess));
    } else if let Some(reason) = UNAVAILABLE.with_borrow(Clone::clone) {
        host.extras.insert(ProcessUnavailable(reason));
    }
    if has(STDOUT | STDERR)
        && let Some(inner) = host.console.take()
    {
        host.console = Some(Box::new(StreamConsole { inner }));
    }
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// How the VM buffers the standard output of the run (`docs/spec/web.md` 4.1).
#[cfg_attr(
    not(all(target_arch = "wasm32", target_os = "unknown")),
    allow(dead_code)
)]
pub(crate) fn stdout_buffering() -> StdoutBuffering {
    if has(FULL_BUFFERING) {
        StdoutBuffering::Full
    } else {
        StdoutBuffering::Line
    }
}

/// The PID of the run in the table of the glue, or 0.
pub(crate) fn own_pid() -> u32 {
    PID.get()
}

/// The processors a run that may start children can use; 1 for the others, which have one thread.
pub(crate) fn cpu_count() -> u32 {
    if has(SPAWN) {
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_proc_cpus() }
    } else {
        1
    }
}

/// The command that starts the program of the run again, if it may start children.
pub(crate) fn self_command() -> Vec<String> {
    if has(SPAWN) {
        vec![SELF_PROGRAM.to_string()]
    } else {
        Vec::new()
    }
}

// ---- The streams of the run's own output ----

/// The console of a run whose output goes to streams of the glue: a write waits until the stream
/// took the bytes, which is the backpressure of a pipe.
struct StreamConsole {
    inner: Box<dyn Console>,
}

/// Starts writing `bytes` to the stream of the glue, if `stream` is one.
fn start_write(stream: OutStream, bytes: &[u8]) -> Option<Operation> {
    let (flag, number) = match stream {
        OutStream::Stdout => (STDOUT, 1),
        OutStream::Stderr => (STDERR, 2),
    };
    if !has(flag) {
        return None;
    }
    let op = wait::begin();
    // SAFETY: the glue copies `len` bytes at the pointer during the call
    unsafe { crate::imports::puy_proc_output(op.id(), number, bytes.as_ptr(), bytes.len()) };
    Some(op)
}

/// The result of a write to a stream of the glue: it fails when nobody reads any more.
fn written(done: &Completion) -> Result<(), HostError> {
    if done.status == 0 {
        Ok(())
    } else {
        Err(HostError::new(HostErrorKind::BrokenPipe, "broken pipe"))
    }
}

impl Console for StreamConsole {
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        match start_write(stream, bytes) {
            Some(op) => Box::pin(async move { written(&op.await) }),
            None => self.inner.write(stream, bytes),
        }
    }

    /// The glue has the bytes when this returns: nothing of JavaScript runs while the VM waits in
    /// place, so a full stream would never take them. The end of the run waits for them
    /// ([`poll_unwaited`]).
    fn write_in_place(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        match start_write(stream, bytes) {
            Some(op) => {
                // A failure to write standard error has nowhere to be reported, as on the
                // other targets
                if stream == OutStream::Stdout {
                    UNWAITED.with_borrow_mut(|ops| {
                        // Those done well are not kept until the end of a long run
                        ops.retain(|op| !op.is_done(0));
                        ops.push(op);
                    });
                } else {
                    drop(op);
                }
                ready(Ok(()))
            }
            None => self.inner.write_in_place(stream, bytes),
        }
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        self.inner.read(max)
    }
}

/// Runs the loop of the glue again.
struct Schedule;

impl Wake for Schedule {
    fn wake(self: Arc<Self>) {
        schedule();
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn schedule() {
    // SAFETY: an import without pointers
    unsafe { crate::imports::puy_schedule() }
}

#[cfg(test)]
thread_local! {
    // How many times the loop would have been asked to run (the unit tests)
    static SCHEDULED: Cell<usize> = const { Cell::new(0) };
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn schedule() {
    #[cfg(test)]
    SCHEDULED.set(SCHEDULED.get() + 1);
}

/// Whether the glue has written all the VM did not wait for, and the first failure. While it has
/// not, the loop of the glue runs again when it has.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub(crate) fn poll_unwaited() -> Poll<Result<(), HostError>> {
    let waker = Waker::from(Arc::new(Schedule));
    let mut cx = Context::from_waker(&waker);
    UNWAITED.with_borrow_mut(|ops| {
        // In the order written: a stream that failed fails the writes after it too
        while let Some(op) = ops.first_mut() {
            let Poll::Ready(done) = Pin::new(op).poll(&mut cx) else {
                return Poll::Pending;
            };
            ops.remove(0);
            if let Err(e) = written(&done) {
                ops.clear();
                return Poll::Ready(Err(e));
            }
        }
        Poll::Ready(Ok(()))
    })
}

// ---- The children ----

struct PageProcess;

impl Process for PageProcess {
    fn spawn(&mut self, spec: &SpawnSpec) -> HostFuture<Box<dyn Child>> {
        let request = match encode(spec) {
            Ok(request) => request,
            Err(e) => return ready(Err(e)),
        };
        let op = wait::begin();
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe { crate::imports::puy_proc_spawn(op.id(), request.as_ptr(), request.len()) };
        // A child that came once nobody waits for it: nobody could stop it
        let op = Settled::new(op, |done| {
            if let Ok(started) = child_of(&done) {
                started.signal(SIGKILL, false);
            }
        });
        Box::pin(async move {
            let started = child_of(&op.await)?;
            Ok(Box::new(PageChild::new(started)) as Box<dyn Child>)
        })
    }

    fn pipe(&mut self) -> Result<PipeEnds, HostError> {
        Ok(crate::pipes::open())
    }

    /// The names of the named pipes, which the processes of the tree share.
    fn named_pipe_namespace(&mut self) -> Result<PipeNamespace, HostError> {
        named_pipes()?;
        Ok(PipeNamespace::Directory(
            crate::listeners::PIPE_DIRECTORY.to_string(),
        ))
    }

    fn named_pipe_connect(&mut self, path: &str) -> HostFuture<Option<Box<dyn ByteStream>>> {
        match named_pipes() {
            Ok(net) => crate::listeners::pipe_connect(&net, path),
            Err(e) => ready(Err(e)),
        }
    }

    fn named_pipe_listen(&mut self, path: &str) -> HostFuture<Box<dyn NamedPipeListener>> {
        match named_pipes() {
            Ok(net) => crate::listeners::pipe_listen(&net, path),
            Err(e) => ready(Err(e)),
        }
    }
}

/// The named pipes of the tree; none when the embedder's own table of the processes has no
/// network.
fn named_pipes() -> Result<PageNet, HostError> {
    crate::sockets::pipes()
        .ok_or_else(|| HostError::unsupported("named pipes are not available on this host"))
}

/// The request of a child as records.
fn encode(spec: &SpawnSpec) -> Result<Vec<u8>, HostError> {
    let refused = |what: &str| HostError::unsupported(format!("{what} in the browser"));
    if spec.user.is_some() {
        return Err(refused(
            "running the child as another user is not supported",
        ));
    }
    if spec.linux.is_some() {
        return Err(HostError::unsupported(puy_host::LINUX_START_UNSUPPORTED));
    }
    let mut out = Vec::new();
    write_record(&mut out, TAG_PROGRAM, spec.program.as_bytes());
    for arg in &spec.args {
        write_record(&mut out, TAG_ARG, arg.as_bytes());
    }
    for (name, value) in &spec.env {
        write_record(&mut out, TAG_ENV, format!("{name}={value}").as_bytes());
    }
    if let Some(dir) = &spec.dir {
        write_record(&mut out, TAG_DIR, dir.as_bytes());
    }
    let mut stdio = [STDIO_INHERIT; 3];
    for (index, io) in spec.stdio.iter().enumerate() {
        stdio[index] = match io {
            StdioSpec::Inherit => STDIO_INHERIT,
            StdioSpec::Null => STDIO_NULL,
            StdioSpec::Pipe => STDIO_PIPE,
            StdioSpec::Stdout => STDIO_STDOUT,
            StdioSpec::File { .. } => {
                return Err(refused(
                    "a file as a standard stream of a child is not supported",
                ));
            }
            StdioSpec::Handle(handle) => {
                crate::pipes::encode(index, handle, &mut out)?;
                STDIO_HANDED
            }
        };
    }
    write_record(&mut out, TAG_STDIO, &stdio);
    let mut flags = 0;
    if spec.new_process_group {
        flags |= NEW_GROUP;
    }
    if spec.kill_on_parent_exit {
        flags |= KILL_ON_PARENT_EXIT;
    }
    write_record(&mut out, TAG_FLAGS, &[flags]);
    crate::listeners::encode(&spec.listeners, &mut out)?;
    Ok(out)
}

/// The number `index` of the completion `done` (4 bytes each, little-endian).
fn word(done: &Completion, index: usize) -> u32 {
    let at = 4 * index;
    let bytes = done.bytes.get(at..at + 4).and_then(|b| b.try_into().ok());
    u32::from_le_bytes(bytes.expect("the glue gives the numbers of the completion"))
}

fn text(done: &Completion) -> String {
    String::from_utf8_lossy(&done.bytes).into_owned()
}

/// A child the glue started.
struct Started {
    value: JsValue,
    pid: u32,
    /// The parent's ends of its standard streams.
    stdio: [Option<PipeEnd>; 3],
}

impl Started {
    /// Sends the signal `number`, and tells whether the glue could.
    fn signal(&self, number: i32, group: bool) -> bool {
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_proc_kill(self.value.handle(), number, u32::from(group)) == 0 }
    }
}

/// The child of a completion of `puy_proc_spawn`. Status 0: the number of the child in the table
/// of values, its PID, and the numbers of the parent's ends of its standard streams (0: none).
/// The others: why it did not start, and the text.
fn child_of(done: &Completion) -> Result<Started, HostError> {
    let kind = match done.status {
        0 => {
            return Ok(Started {
                value: JsValue::from_handle(word(done, 0)),
                pid: word(done, 1),
                stdio: std::array::from_fn(|n| match word(done, 2 + n) {
                    0 => None,
                    handle => Some(PipeEnd::new(JsValue::from_handle(handle))),
                }),
            });
        }
        2 => HostErrorKind::Unsupported,
        3 => HostErrorKind::NotFound,
        _ => HostErrorKind::Other,
    };
    Err(HostError::new(kind, text(done)))
}

/// The end of a child, asked for once when it starts: every wait reads it here.
struct Ending {
    op: Option<Operation>,
    status: Option<Result<ExitStatus, String>>,
    waiting: Arc<Waiting>,
}

/// The tasks that wait for the end of one child.
#[derive(Default)]
struct Waiting(Mutex<Vec<Waker>>);

impl Waiting {
    fn wakers(&self) -> std::sync::MutexGuard<'_, Vec<Waker>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Wake for Waiting {
    fn wake(self: Arc<Self>) {
        let wakers = std::mem::take(&mut *self.wakers());
        wakers.into_iter().for_each(Waker::wake);
    }
}

impl Ending {
    fn new(op: Operation) -> Ending {
        Ending {
            op: Some(op),
            status: None,
            waiting: Arc::default(),
        }
    }

    /// The end, once the glue has told it. Status 0: the exit code; 1: the number of the signal;
    /// 2: the text of why it is not known.
    fn poll(&mut self) -> Option<Result<ExitStatus, HostError>> {
        if let Some(op) = &mut self.op {
            let waker = Waker::from(Arc::clone(&self.waiting));
            let Poll::Ready(done) = Pin::new(op).poll(&mut Context::from_waker(&waker)) else {
                return None;
            };
            self.op = None;
            self.status = Some(match done.status {
                0 => Ok(ExitStatus::Exited(word(&done, 0))),
                1 => Ok(ExitStatus::Signaled(word(&done, 0) as i32)),
                _ => Err(text(&done)),
            });
        }
        let status = self.status.clone().expect("set when the operation ends");
        Some(status.map_err(HostError::other))
    }

    /// Waits for the end; the wait can be dropped without losing it.
    fn wait(ending: &Rc<RefCell<Ending>>) -> HostFuture<ExitStatus> {
        let ending = Rc::clone(ending);
        Box::pin(std::future::poll_fn(move |cx| {
            let mut ending = ending.borrow_mut();
            if let Some(status) = ending.poll() {
                return Poll::Ready(status);
            }
            let mut wakers = ending.waiting.wakers();
            if !wakers.iter().any(|w| w.will_wake(cx.waker())) {
                wakers.push(cx.waker().clone());
            }
            Poll::Pending
        }))
    }
}

/// Linux's numbers, which the glue takes.
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

struct PageChild {
    started: Started,
    ending: Rc<RefCell<Ending>>,
}

impl PageChild {
    fn new(started: Started) -> PageChild {
        let op = wait::begin();
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_proc_wait(op.id(), started.value.handle()) };
        PageChild {
            started,
            ending: Rc::new(RefCell::new(Ending::new(op))),
        }
    }
}

impl Child for PageChild {
    fn pid(&self) -> u32 {
        self.started.pid
    }

    fn stdio(&mut self) -> [Option<Box<dyn ByteStream>>; 3] {
        std::mem::take(&mut self.started.stdio)
            .map(|stream| stream.map(|s| Box::new(s) as Box<dyn ByteStream>))
    }

    fn wait(&mut self) -> HostFuture<ExitStatus> {
        Ending::wait(&self.ending)
    }

    fn try_wait(&mut self) -> Result<Option<ExitStatus>, HostError> {
        self.ending.borrow_mut().poll().transpose()
    }

    fn kill(&mut self, how: KillHow, group: bool) -> Result<(), HostError> {
        let number = match how {
            KillHow::Terminate => SIGTERM,
            KillHow::Kill => SIGKILL,
            KillHow::Signal(number) => number,
        };
        // Nothing is sent once it has ended
        if self.ending.borrow_mut().poll().is_some() || self.started.signal(number, group) {
            Ok(())
        } else {
            Err(HostError::unsupported(
                "the child cannot be sent the signal",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::records;

    fn done(status: i32, bytes: &[u8]) -> Completion {
        Completion {
            status,
            bytes: bytes.to_vec(),
        }
    }

    fn spec() -> SpawnSpec {
        SpawnSpec {
            program: "puy:self".into(),
            args: vec!["a b".into(), "".into()],
            env: vec![("NAME".into(), "x=y".into())],
            dir: Some("/tmp".into()),
            stdio: [StdioSpec::Pipe, StdioSpec::Null, StdioSpec::Stdout],
            new_process_group: true,
            kill_on_parent_exit: false,
            user: None,
            listeners: Vec::new(),
            linux: None,
        }
    }

    // The request of a child crosses as records in the order the glue reads them.
    #[test]
    fn a_request_is_records() {
        let bytes = encode(&spec()).unwrap();
        assert_eq!(
            records(&bytes).unwrap(),
            [
                (1, &b"puy:self"[..]),
                (2, b"a b"),
                (2, b""),
                (3, b"NAME=x=y"),
                (4, b"/tmp"),
                (5, &[2, 1, 3]),
                (6, &[1]),
            ]
        );
    }

    // What the browser has no way to give a child is refused before the glue is asked.
    #[test]
    fn what_a_child_cannot_have_is_refused() {
        let file = StdioSpec::File {
            path: "a".into(),
            append: false,
        };
        for (idx, (spec, message)) in [
            (
                SpawnSpec {
                    user: Some(puy_host::SpawnUser::Name("bob".into())),
                    ..spec()
                },
                "running the child as another user is not supported in the browser",
            ),
            (
                SpawnSpec {
                    linux: Some(Box::default()),
                    ..spec()
                },
                "namespaces, cgroups and capabilities are only supported on Linux",
            ),
            (
                SpawnSpec {
                    stdio: [file, StdioSpec::Null, StdioSpec::Null],
                    ..spec()
                },
                "a file as a standard stream of a child is not supported in the browser",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let e = encode(&spec).unwrap_err();
            assert_eq!(
                (e.kind, e.message.as_str()),
                (HostErrorKind::Unsupported, message),
                "{idx}"
            );
        }
    }

    // A completion of the start gives the child and the parent's ends of its streams, or the
    // kind of the failure and the glue's text.
    #[test]
    fn completions_of_a_start() {
        let numbers: Vec<u8> = [7u32, 3, 0, 8, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let started = child_of(&done(0, &numbers)).expect("a child");
        assert_eq!((started.value.handle(), started.pid), (7, 3));
        assert_eq!(
            started.stdio.each_ref().map(Option::is_some),
            [false, true, false]
        );
        for (status, kind) in [
            (1, HostErrorKind::Other),
            (2, HostErrorKind::Unsupported),
            (3, HostErrorKind::NotFound),
        ] {
            let e = child_of(&done(status, b"why")).err().expect("a failure");
            assert_eq!((e.kind, e.message.as_str()), (kind, "why"), "{status}");
        }
    }

    // Every wait for a child gets its end, also one begun after another was dropped, and one
    // after the end; the glue is asked once.
    #[test]
    fn every_wait_gets_the_end() {
        let op = wait::begin();
        let id = op.id();
        let ending = Rc::new(RefCell::new(Ending::new(op)));
        let mut cx = Context::from_waker(Waker::noop());
        let mut dropped = Ending::wait(&ending);
        assert!(dropped.as_mut().poll(&mut cx).is_pending());
        drop(dropped);
        let mut waits = [Ending::wait(&ending), Ending::wait(&ending)];
        for wait in &mut waits {
            assert!(wait.as_mut().poll(&mut cx).is_pending());
        }
        assert!(ending.borrow_mut().poll().is_none());
        wait::complete(id, done(1, &15u32.to_le_bytes()));
        for wait in &mut waits {
            assert_eq!(
                wait.as_mut().poll(&mut cx),
                Poll::Ready(Ok(ExitStatus::Signaled(15)))
            );
        }
        assert_eq!(
            ending.borrow_mut().poll(),
            Some(Ok(ExitStatus::Signaled(15)))
        );
    }

    // The end of the run waits for the writes the VM did not wait for, in their order, and takes
    // the first failure. The loop of the glue is asked to run again once the write it waits for
    // is done.
    #[test]
    fn the_end_waits_for_the_unwaited_writes() {
        assert_eq!(poll_unwaited(), Poll::Ready(Ok(())));
        let ops = [wait::begin(), wait::begin(), wait::begin()];
        let ids = ops.each_ref().map(Operation::id);
        UNWAITED.with_borrow_mut(|u| u.extend(ops));
        wait::complete(ids[1], done(1, b""));
        assert_eq!(poll_unwaited(), Poll::Pending);
        assert_eq!(SCHEDULED.get(), 0);
        wait::complete(ids[0], done(0, b""));
        assert_eq!(SCHEDULED.get(), 1);
        let Poll::Ready(Err(e)) = poll_unwaited() else {
            panic!("the second write did not fail");
        };
        assert_eq!(e.kind, HostErrorKind::BrokenPipe);
        assert_eq!(poll_unwaited(), Poll::Ready(Ok(())));
    }
}
