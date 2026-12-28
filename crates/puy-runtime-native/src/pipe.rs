//! Anonymous pipes, named pipes and FIFOs over the isolate's I/O reactor
//! (`docs/design/net.md` 7).

use std::cell::{Cell, RefCell};
use std::io::{self, Write};
use std::ops::Deref;
use std::rc::Rc;
use std::task::{Poll, ready};

use puy_host::{
    ByteStream, HostError, HostFuture, NamedPipeListener, OpenedProcess, OsHandleSource,
    OwnedOsHandle, PipeEnds, PipeNamespace, PollSource, Process, SharedBytes, SpawnSpec, copied,
};

use crate::endpoint::{self, Endpoint, wait_after_block};
use crate::{Interest, Reactor, Source};

#[cfg(unix)]
mod fifo;
#[cfg(unix)]
use mio::unix::pipe::{self, Receiver, Sender};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{Reader as Receiver, Writer as Sender};

/// The backlog of the Unix domain socket behind a named pipe.
#[cfg(unix)]
const NAMED_PIPE_BACKLOG: u32 = 128;

pub(crate) struct NativeProcess(pub Rc<Reactor>);

impl Process for NativeProcess {
    fn spawn(&mut self, spec: &SpawnSpec) -> HostFuture<Box<dyn puy_host::Child>> {
        crate::process::spawn(Rc::clone(&self.0), spec.clone())
    }

    fn exec(&mut self, spec: &SpawnSpec) -> HostError {
        crate::process::exec(spec.clone())
    }

    fn pipe(&mut self) -> Result<PipeEnds, HostError> {
        open(&self.0).map_err(|err| HostError::from_io(&err))
    }

    fn open_process(&mut self, pid: u32) -> Result<Box<dyn OpenedProcess>, HostError> {
        crate::process::open(pid)
    }

    fn signal_group(&mut self, group: u32, number: i32) -> Result<(), HostError> {
        crate::process::signal_group(group, number)
    }

    fn reap_orphans(&mut self, on: bool) -> Result<(), HostError> {
        crate::process::set_reap_orphans(on)
    }

    fn reaps_orphans(&mut self) -> bool {
        crate::process::reaps_orphans()
    }

    fn become_subreaper(&mut self) -> Result<(), HostError> {
        crate::process::become_subreaper()
    }

    #[cfg(target_os = "linux")]
    fn change_container(&mut self, change: puy_host::ContainerChange<'_>) -> Result<(), HostError> {
        crate::process::change_container(change)
    }

    #[cfg(target_os = "linux")]
    fn mount_namespace(&mut self) -> Option<String> {
        crate::process::mount_namespace()
    }

    #[cfg(target_os = "linux")]
    fn notify_service(&mut self, socket: &str, state: &str) -> Result<bool, HostError> {
        crate::service::notify(socket, state).map_err(|err| HostError::from_io(&err))
    }

    #[cfg(unix)]
    fn named_pipe_namespace(&mut self) -> Result<PipeNamespace, HostError> {
        Ok(PipeNamespace::Directory(named_pipe_directory(|var| {
            std::env::var(var).ok()
        })))
    }

    #[cfg(windows)]
    fn named_pipe_namespace(&mut self) -> Result<PipeNamespace, HostError> {
        Ok(PipeNamespace::Windows)
    }

    #[cfg(unix)]
    fn named_pipe_connect(&mut self, path: &str) -> HostFuture<Option<Box<dyn ByteStream>>> {
        let connect = crate::net::unix::connect(&self.0, path);
        Box::pin(async move { Ok(Some(connect.await? as Box<dyn ByteStream>)) })
    }

    #[cfg(windows)]
    fn named_pipe_connect(&mut self, path: &str) -> HostFuture<Option<Box<dyn ByteStream>>> {
        puy_host::ready(windows::named_connect(&self.0, path))
    }

    #[cfg(unix)]
    fn named_pipe_listen(&mut self, path: &str) -> HostFuture<Box<dyn NamedPipeListener>> {
        let listener = crate::net::unix::listen(&self.0, path, NAMED_PIPE_BACKLOG);
        puy_host::ready(
            listener.map(|l| Box::new(UnixPipeListener(l)) as Box<dyn NamedPipeListener>),
        )
    }

    #[cfg(windows)]
    fn named_pipe_listen(&mut self, path: &str) -> HostFuture<Box<dyn NamedPipeListener>> {
        puy_host::ready(windows::named_listen(&self.0, path))
    }

    #[cfg(unix)]
    fn fifo_create(&mut self, path: &str) -> Result<(), HostError> {
        fifo::create(path)
    }

    #[cfg(unix)]
    fn fifo_open_reader(&mut self, path: &str) -> HostFuture<Box<dyn ByteStream>> {
        fifo::open_reader(&self.0, path)
    }

    #[cfg(unix)]
    fn fifo_open_writer(&mut self, path: &str) -> Result<Option<Box<dyn ByteStream>>, HostError> {
        fifo::open_writer(&self.0, path)
    }

    #[cfg(windows)]
    fn fifo_create(&mut self, _path: &str) -> Result<(), HostError> {
        Err(windows::fifos_unsupported())
    }

    #[cfg(windows)]
    fn fifo_open_reader(&mut self, _path: &str) -> HostFuture<Box<dyn ByteStream>> {
        puy_host::ready(Err(windows::fifos_unsupported()))
    }

    #[cfg(windows)]
    fn fifo_open_writer(&mut self, _path: &str) -> Result<Option<Box<dyn ByteStream>>, HostError> {
        Err(windows::fifos_unsupported())
    }
}

/// The directory of the sockets behind named pipes: `$XDG_RUNTIME_DIR`, else `$TMPDIR`, else
/// `/tmp`, without a trailing `/` (the root is the empty string).
#[cfg(unix)]
fn named_pipe_directory(var: impl Fn(&str) -> Option<String>) -> String {
    let dir = ["XDG_RUNTIME_DIR", "TMPDIR"]
        .into_iter()
        .find_map(|name| var(name).filter(|dir| !dir.is_empty()))
        .unwrap_or_else(|| "/tmp".to_owned());
    dir.trim_end_matches('/').to_owned()
}

#[cfg(unix)]
struct UnixPipeListener(Box<dyn puy_host::UnixListener>);

#[cfg(unix)]
impl NamedPipeListener for UnixPipeListener {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        self.0.poll_source()
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        self.0.os_handle()
    }

    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        self.0.take_os_handle()
    }

    fn accept(&mut self) -> HostFuture<Box<dyn ByteStream>> {
        let accept = self.0.accept();
        Box::pin(async move { Ok(accept.await? as Box<dyn ByteStream>) })
    }
}

/// The two ends of a pipe that only this isolate holds (`TPipe.Create`). On Unix the writer
/// learns when the reader closes: a child being started by another task or isolate holds a
/// copy of every descriptor until it has exec'd (the kernel resumes the parent before the
/// close-on-exec descriptors are closed), so the OS would accept the write.
#[cfg(unix)]
fn open(reactor: &Rc<Reactor>) -> io::Result<PipeEnds> {
    let (writer, reader) = pipe::new()?;
    let closed = Rc::new(Cell::new(false));
    let reader = Endpoint::new(reactor.register(reader, Interest::READABLE)?);
    let writer = Endpoint::new(reactor.register(writer, Interest::WRITABLE)?);
    Ok((
        Box::new(PipeReader(reader, Some(Rc::clone(&closed)))),
        Box::new(PipeWriter(writer, Some(closed))),
    ))
}

/// The two ends of a pipe that only this isolate holds (`TPipe.Create`). Windows children
/// inherit only the handles handed to them, so the OS knows when the reader is closed.
#[cfg(windows)]
fn open(reactor: &Rc<Reactor>) -> io::Result<PipeEnds> {
    let (reader, writer) = raw_pair()?;
    Ok((
        ChildPipe(reader).register(reactor)?,
        ChildPipe(writer).register(reactor)?,
    ))
}

/// The two ends of an anonymous pipe, overlapped and not registered.
#[cfg(windows)]
fn raw_pair() -> io::Result<(RawEnd, RawEnd)> {
    let (reader, writer) = windows::pipe_handles(false, false)?;
    Ok((RawEnd::Read(reader), RawEnd::Write(writer)))
}

fn register_reader(reactor: &Rc<Reactor>, reader: Receiver) -> io::Result<Box<dyn ByteStream>> {
    let reader = Endpoint::new(reactor.register(reader, Interest::READABLE)?);
    Ok(Box::new(PipeReader(reader, None)))
}

fn register_writer(reactor: &Rc<Reactor>, writer: Sender) -> io::Result<Box<dyn ByteStream>> {
    let writer = Endpoint::new(reactor.register(writer, Interest::WRITABLE)?);
    Ok(Box::new(PipeWriter(writer, None)))
}

/// A pipe end that is not registered with a reactor yet.
pub(crate) enum RawEnd {
    #[cfg(unix)]
    Read(Receiver),
    #[cfg(unix)]
    Write(Sender),
    #[cfg(windows)]
    Read(std::os::windows::io::OwnedHandle),
    #[cfg(windows)]
    Write(std::os::windows::io::OwnedHandle),
}

impl RawEnd {
    fn register(self, reactor: &Rc<Reactor>) -> io::Result<Box<dyn ByteStream>> {
        match self {
            #[cfg(unix)]
            Self::Read(reader) => register_reader(reactor, reader),
            #[cfg(unix)]
            Self::Write(writer) => register_writer(reactor, writer),
            #[cfg(windows)]
            Self::Read(handle) => register_reader(reactor, windows::reader(handle)),
            #[cfg(windows)]
            Self::Write(handle) => register_writer(reactor, windows::writer(handle)),
        }
    }

    fn into_os_handle(self) -> OwnedOsHandle {
        match self {
            #[cfg(unix)]
            Self::Read(reader) => OwnedOsHandle::Fd(reader.into()),
            #[cfg(unix)]
            Self::Write(writer) => OwnedOsHandle::Fd(writer.into()),
            #[cfg(windows)]
            Self::Read(handle) | Self::Write(handle) => OwnedOsHandle::Handle(handle),
        }
    }
}

/// A pipe end that travels from the watcher to the isolate.
pub(crate) struct ChildPipe(pub(crate) RawEnd);

impl ChildPipe {
    /// The end as a stream of `reactor`. With IOCP it registers on its first use, so that
    /// until then it can be handed over (to a child) without operations in flight: mio keeps a
    /// read in flight on a registered Windows pipe, which would take the bytes meant for the
    /// child. The other backends register at once, as they can hand a registered end over (or
    /// refuse pipes, which is reported here).
    pub(crate) fn register(self, reactor: &Rc<Reactor>) -> io::Result<Box<dyn ByteStream>> {
        if reactor.io_backend() != puy_host::IoBackend::Iocp {
            return self.0.register(reactor);
        }
        Ok(Box::new(LazyEnd {
            reactor: Rc::clone(reactor),
            state: Rc::new(RefCell::new(EndState::Raw(self.0))),
        }))
    }
}

/// A pipe end registered with its reactor on first use ([`ChildPipe::register`]).
struct LazyEnd {
    reactor: Rc<Reactor>,
    state: Rc<RefCell<EndState>>,
}

enum EndState {
    Raw(RawEnd),
    Open(Box<dyn ByteStream>),
    /// Registration failed: the end is closed, and its operations report the failure.
    Failed(HostError),
    Closed,
}

/// Runs `f` on the registered stream, registering the end first.
fn with_open<T>(
    state: &RefCell<EndState>,
    reactor: &Rc<Reactor>,
    f: impl FnOnce(&mut Box<dyn ByteStream>) -> T,
) -> Result<T, HostError> {
    let mut state = state.borrow_mut();
    if matches!(*state, EndState::Raw(_)) {
        let EndState::Raw(raw) = std::mem::replace(&mut *state, EndState::Closed) else {
            unreachable!("the state was checked above");
        };
        *state = match raw.register(reactor) {
            Ok(stream) => EndState::Open(stream),
            Err(err) => EndState::Failed(HostError::from_io(&err)),
        };
    }
    match &mut *state {
        EndState::Open(stream) => Ok(f(stream)),
        EndState::Failed(err) => Err(err.clone()),
        _ => Err(HostError::other("the stream is closed")),
    }
}

impl ByteStream for LazyEnd {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        with_open(&self.state, &self.reactor, |stream| stream.poll_source())
            .ok()
            .flatten()
    }

    /// Lends the handle without registering the end: `DetachOSHandle` asks for it to check the
    /// pins before taking the handle. Only a pin registers it.
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(Rc::new(LazyLend {
            reactor: Rc::clone(&self.reactor),
            state: Rc::downgrade(&self.state),
        }))
    }

    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        let mut state = self.state.borrow_mut();
        match std::mem::replace(&mut *state, EndState::Closed) {
            EndState::Raw(raw) => Ok(raw.into_os_handle()),
            EndState::Open(mut stream) => {
                let taken = stream.take_os_handle();
                if taken.is_err() {
                    *state = EndState::Open(stream);
                }
                taken
            }
            EndState::Failed(err) => {
                *state = EndState::Failed(err.clone());
                Err(err)
            }
            EndState::Closed => Err(HostError::other("the stream is closed")),
        }
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        with_open(&self.state, &self.reactor, |stream| stream.read(max))
            .unwrap_or_else(|err| puy_host::ready(Err(err)))
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        with_open(&self.state, &self.reactor, |stream| stream.write(bytes))
            .unwrap_or_else(|err| puy_host::ready(Err(err)))
    }

    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        with_open(&self.state, &self.reactor, |stream| {
            stream.write_shared(bytes)
        })
        .unwrap_or_else(|err| puy_host::ready(Err(err)))
    }
}

/// The OS handle of a [`LazyEnd`], lent to an extension. It refers to the end without keeping
/// it open, and registers the end only when the extension pins the handle.
struct LazyLend {
    reactor: Rc<Reactor>,
    state: std::rc::Weak<RefCell<EndState>>,
}

impl LazyLend {
    /// The lending source of the registered stream, if the end is registered.
    fn registered(&self) -> Option<Rc<dyn OsHandleSource>> {
        let state = self.state.upgrade()?;
        let state = state.borrow();
        match &*state {
            EndState::Open(stream) => stream.os_handle(),
            _ => None,
        }
    }
}

impl OsHandleSource for LazyLend {
    fn is_closed(&self) -> bool {
        let Some(state) = self.state.upgrade() else {
            return true;
        };
        let raw = matches!(*state.borrow(), EndState::Raw(_));
        !raw && self.registered().is_none_or(|source| source.is_closed())
    }

    fn is_pinned(&self) -> bool {
        self.registered().is_some_and(|source| source.is_pinned())
    }

    fn pin(&self) -> Option<puy_host::OsHandlePin> {
        let state = self.state.upgrade()?;
        let source = with_open(&state, &self.reactor, |stream| stream.os_handle())
            .ok()
            .flatten()?;
        source.pin()
    }
}

/// The parent's end and the child's end (blocking, inheritable on Windows) of a pipe for a
/// child's standard stream.
#[cfg(unix)]
pub(crate) fn child_pipe(input: bool) -> io::Result<(ChildPipe, std::os::fd::OwnedFd)> {
    let (writer, reader) = pipe::new()?;
    if input {
        reader.set_nonblocking(false)?;
        Ok((ChildPipe(RawEnd::Write(writer)), reader.into()))
    } else {
        writer.set_nonblocking(false)?;
        Ok((ChildPipe(RawEnd::Read(reader)), writer.into()))
    }
}

#[cfg(windows)]
pub(crate) use windows::child_pipe;

/// A read end, with the flag it sets on closing when the writer is in the same isolate.
struct PipeReader(Endpoint<Receiver>, Option<ReaderClosed>);
/// A write end, with the flag of its reader when the reader is in the same isolate.
struct PipeWriter(
    Endpoint<Sender>,
    // Windows pairs have no flag: the OS knows when the reader is closed.
    #[cfg_attr(windows, allow(dead_code))] Option<ReaderClosed>,
);

/// Set once the read end of a `TPipe.Create` pair has closed its descriptor. A reader
/// whose handle was taken or is pinned does not set it: someone else may still read.
type ReaderClosed = Rc<Cell<bool>>;

impl Drop for PipeReader {
    fn drop(&mut self) {
        if let Some(closed) = &self.1
            && self.0.closes_on_drop()
        {
            closed.set(true);
        }
    }
}

impl ByteStream for PipeReader {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.0.poll_source())
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.0.os_handle())
    }

    /// mio's Windows pipes cannot hand their handle over (`crate::reactor::Detach`).
    #[cfg(unix)]
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        self.0.take_os_handle()
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        endpoint::read(&self.0, max)
    }

    fn write(&mut self, _bytes: &[u8]) -> HostFuture<()> {
        puy_host::ready(Err(HostError::unsupported(
            "the read end of a pipe cannot be written",
        )))
    }
}

impl ByteStream for PipeWriter {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.0.poll_source())
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.0.os_handle())
    }

    /// mio's Windows pipes cannot hand their handle over (`crate::reactor::Detach`).
    #[cfg(unix)]
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        self.0.take_os_handle()
    }

    fn read(&mut self, _max: usize) -> HostFuture<Vec<u8>> {
        puy_host::ready(Err(HostError::unsupported(
            "the write end of a pipe cannot be read",
        )))
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        if let Err(err) = self.check_reader(bytes) {
            return puy_host::ready(Err(err));
        }
        write_copied(&self.0, bytes)
    }

    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        if let Err(err) = self.check_reader(&bytes) {
            return puy_host::ready(Err(err));
        }
        write_all(&self.0, bytes)
    }
}

impl PipeWriter {
    /// The error of writing `bytes` when the reader in the same isolate has closed. Only Unix
    /// pairs have the flag; as the OS does, an empty write succeeds without a reader.
    #[cfg_attr(windows, allow(unused_variables))]
    fn check_reader(&self, bytes: &[u8]) -> Result<(), HostError> {
        #[cfg(unix)]
        if !bytes.is_empty() && self.1.as_ref().is_some_and(|closed| closed.get()) {
            let err = io::Error::from_raw_os_error(libc::EPIPE);
            return Err(HostError::from_io(&err));
        }
        Ok(())
    }
}

/// [`write_all`] of a copy of `bytes`.
fn write_copied<S: Source + 'static>(endpoint: &Endpoint<S>, bytes: &[u8]) -> HostFuture<()>
where
    for<'a> &'a S: Write,
{
    match copied(bytes) {
        Ok(bytes) => write_all(endpoint, bytes),
        Err(err) => puy_host::ready(Err(err)),
    }
}

/// Writes all of `bytes`, copied or shared, to a pipe end or a Windows named pipe. On Windows mio
/// copies each part it submits, so nothing in flight refers to `bytes`.
fn write_all<S: Source + 'static>(
    endpoint: &Endpoint<S>,
    bytes: impl Deref<Target = [u8]> + 'static,
) -> HostFuture<()>
where
    for<'a> &'a S: Write,
{
    let mut offset = 0;
    endpoint.operation(Interest::WRITABLE, move |registration, cx| {
        if bytes.is_empty() {
            return Poll::Ready(Ok(()));
        }
        loop {
            // On Windows mio announces initial writability on registration, then
            // announces it again when each submitted write completes.
            #[cfg(windows)]
            ready!(registration.poll_ready(cx, Interest::WRITABLE));

            if offset == bytes.len() {
                return Poll::Ready(Ok(()));
            }
            let remaining = &bytes[offset..];
            #[cfg(windows)]
            let remaining = &remaining[..remaining.len().min(64 * 1024)];

            match registration.source().write(remaining) {
                Ok(0) => {
                    let err = io::Error::from(io::ErrorKind::WriteZero);
                    return Poll::Ready(Err(HostError::from_io(&err)));
                }
                Ok(n) => {
                    offset += n;
                    #[cfg(windows)]
                    registration.clear_ready(Interest::WRITABLE);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    ready!(wait_after_block(registration, cx, Interest::WRITABLE));
                }
                Err(err) => {
                    #[cfg(windows)]
                    return Poll::Ready(Err(windows::write_error(err)));
                    #[cfg(unix)]
                    return Poll::Ready(Err(HostError::from_io(&err)));
                }
            }
        }
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn unix_pipe_ends_hand_over_before_and_after_use() {
        // An end registers on its first use; on Unix it can be handed over either way, and the
        // handle stays nonblocking as `take_os_handle` promises.
        let reactor = Reactor::new().unwrap();
        let (mut reader, mut writer) = open(&reactor).unwrap();
        assert!(writer.os_handle().is_some());
        for (idx, end) in [&mut reader, &mut writer].into_iter().enumerate() {
            let OwnedOsHandle::Fd(fd) = end.take_os_handle().unwrap();
            // SAFETY: fcntl on an open descriptor with integer arguments only.
            let flags = unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&fd), libc::F_GETFL) };
            assert_ne!(flags & libc::O_NONBLOCK, 0, "{idx}");
            assert!(end.take_os_handle().is_err(), "{idx}");
        }
    }

    /// Polls a write that the pipe's empty buffer takes at once.
    fn write_now(writer: &mut Box<dyn ByteStream>, bytes: &[u8]) -> Result<(), HostError> {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match writer.write(bytes).as_mut().poll(&mut cx) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("the write waits"),
        }
    }

    #[test]
    fn write_after_closing_the_reader_is_a_broken_pipe_while_children_start() {
        // A child between fork and exec holds a copy of the read end, so the OS would accept
        // the write; the writer knows that its reader in the same isolate has closed. The
        // children dawdle before exec to widen the window.
        use std::os::unix::process::CommandExt;
        use std::sync::atomic::{AtomicUsize, Ordering};

        const CHILDREN: usize = 20;
        let started = std::sync::Arc::new(AtomicUsize::new(0));
        let spawner = std::thread::spawn({
            let started = std::sync::Arc::clone(&started);
            move || {
                for _ in 0..CHILDREN {
                    let mut command = std::process::Command::new("true");
                    // SAFETY: usleep is async-signal-safe.
                    unsafe {
                        command.pre_exec(|| {
                            libc::usleep(1000);
                            Ok(())
                        });
                    }
                    let mut child = command.spawn().unwrap();
                    started.fetch_add(1, Ordering::Relaxed);
                    child.wait().unwrap();
                }
            }
        });
        let reactor = Reactor::new().unwrap();
        let mut written = 0;
        while started.load(Ordering::Relaxed) < CHILDREN {
            let (reader, mut writer) = open(&reactor).unwrap();
            drop(reader);
            match write_now(&mut writer, b"x") {
                Ok(()) => written += 1,
                Err(err) => {
                    assert_eq!(err.kind, puy_host::HostErrorKind::BrokenPipe);
                    assert_eq!(err.os_code, Some(libc::EPIPE));
                }
            }
        }
        spawner.join().unwrap();
        assert_eq!(written, 0);
    }

    #[test]
    fn empty_write_after_closing_the_reader_succeeds() {
        // As the OS does for a pipe without a reader, writing nothing succeeds.
        let reactor = Reactor::new().unwrap();
        let (reader, mut writer) = open(&reactor).unwrap();
        drop(reader);
        assert_eq!(write_now(&mut writer, b""), Ok(()));
        let err = write_now(&mut writer, b"x").unwrap_err();
        assert_eq!(err.kind, puy_host::HostErrorKind::BrokenPipe);
    }

    #[test]
    fn write_after_handing_the_reader_over_reaches_it() {
        // A reader whose handle was taken is not closed: its new owner reads what is written.
        let reactor = Reactor::new().unwrap();
        let (mut reader, mut writer) = open(&reactor).unwrap();
        let OwnedOsHandle::Fd(fd) = reader.take_os_handle().unwrap();
        drop(reader);
        write_now(&mut writer, b"x").unwrap();
        let mut byte = [0];
        assert_eq!(
            io::Read::read(&mut std::fs::File::from(fd), &mut byte).unwrap(),
            1
        );
        assert_eq!(&byte, b"x");
    }

    #[test]
    fn shared_bytes_are_let_go_of_when_the_write_ends() {
        // The owner of the bytes takes them back without a copy once nothing else holds them: when
        // the write is ready (even before its future is dropped), is abandoned after a part, or
        // fails as the pipe is closed.
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let bytes: std::sync::Arc<Vec<u8>> = std::sync::Arc::new(vec![7; 4 << 20]);
        let holders = || std::sync::Arc::strong_count(&bytes);
        for end in ["read", "dropped", "closed"] {
            let reactor = Reactor::new().unwrap();
            let (mut reader, mut writer) = open(&reactor).unwrap();
            let shared = SharedBytes::new(bytes.clone(), 0..bytes.len()).unwrap();
            let mut write = writer.write_shared(shared);
            assert!(write.as_mut().poll(&mut cx).is_pending(), "{end}");
            assert_eq!(holders(), 2, "{end}");
            match end {
                "read" => {
                    let mut received = 0;
                    while received < bytes.len() {
                        match reader.read(64 * 1024).as_mut().poll(&mut cx) {
                            Poll::Ready(read) => received += read.unwrap().len(),
                            Poll::Pending => reactor.wait(None).unwrap(),
                        }
                        if holders() == 2 {
                            let _ = write.as_mut().poll(&mut cx);
                        }
                    }
                }
                "dropped" => drop(write),
                _ => {
                    drop(writer);
                    assert!(matches!(write.as_mut().poll(&mut cx), Poll::Ready(Err(_))));
                }
            }
            assert_eq!(holders(), 1, "{end}");
        }
    }

    #[test]
    fn named_pipe_directory_order() {
        // XDG_RUNTIME_DIR wins over TMPDIR, an empty value is skipped, and /tmp is the last
        // resort; the trailing slash goes so that the socket path has a single separator.
        let cases: [(&[(&str, &str)], &str); 5] = [
            (
                &[
                    ("XDG_RUNTIME_DIR", "/run/user/1000"),
                    ("TMPDIR", "/var/tmp"),
                ],
                "/run/user/1000",
            ),
            (
                &[("XDG_RUNTIME_DIR", ""), ("TMPDIR", "/var/tmp/")],
                "/var/tmp",
            ),
            (&[], "/tmp"),
            (&[("TMPDIR", "/")], ""),
            (&[("TMPDIR", "relative//")], "relative"),
        ];
        for (idx, (vars, expected)) in cases.into_iter().enumerate() {
            let dir = named_pipe_directory(|name| {
                vars.iter()
                    .find(|(var, _)| *var == name)
                    .map(|(_, value)| (*value).to_owned())
            });
            assert_eq!(dir, expected, "{idx}");
        }
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use puy_host::HostErrorKind;

    use super::*;

    #[test]
    fn windows_pipe_ends_hand_over_only_before_use() {
        // mio keeps a read in flight on a registered Windows pipe, so only an end that was
        // never used can be handed over. Detaching asks for the lending source first, as
        // `detach_os_handle` does, which must not count as a use; a pin does. A used end is
        // `Unsupported` and stays open and still lending (`docs/spec/stdlib/Puy.IO.Pipes/README.md` 8).
        let reactor = Reactor::new().unwrap();
        assert_eq!(reactor.io_backend(), puy_host::IoBackend::Iocp);
        let (mut reader, mut writer) = open(&reactor).unwrap();
        for (idx, end) in [&mut reader, &mut writer].into_iter().enumerate() {
            let source = end
                .os_handle()
                .expect("a Windows pipe end lends its handle");
            assert!(!source.is_pinned() && !source.is_closed(), "{idx}");
            let taken = end.take_os_handle().unwrap();
            assert!(matches!(taken, OwnedOsHandle::Handle(_)), "{idx}");
            assert!(source.is_closed(), "{idx}");
        }
        let (mut reader, mut writer) = open(&reactor).unwrap();
        for (idx, end) in [&mut reader, &mut writer].into_iter().enumerate() {
            let lent = end
                .os_handle()
                .expect("a Windows pipe end lends its handle");
            drop(lent.pin().expect("an open end can be pinned"));
            let err = end.take_os_handle().unwrap_err();
            assert_eq!(err.kind, HostErrorKind::Unsupported, "{idx}");
            assert!(!lent.is_closed(), "{idx}");
            assert!(lent.pin().is_some(), "{idx}");
        }
    }
}
