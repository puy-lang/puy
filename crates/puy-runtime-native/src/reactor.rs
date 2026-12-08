use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

pub use mio::Interest;
use mio::Token;
use puy_host::{IoBackend, PollHandle, Readiness};

use crate::io_backend::{IoBackendSetting, current_setting, selected_backend};

#[cfg(any(unix, windows))]
pub(crate) mod level;

/// A source that can be registered with the reactor. On Unix, both the mio registration and
/// the file descriptor refer to the same nonblocking I/O object.
#[cfg(unix)]
pub trait Source: mio::event::Source + std::os::fd::AsRawFd {}

#[cfg(unix)]
impl<S: mio::event::Source + std::os::fd::AsRawFd> Source for S {}

/// A source that can be registered with the reactor. A raw socket is available for socket-only
/// backends. Other I/O objects, such as named pipes, have no socket.
#[cfg(windows)]
pub trait Source: mio::event::Source {
    fn socket(&self) -> Option<std::os::windows::io::RawSocket>;

    /// The socket or the handle, to lend to an extension (`docs/design/net.md` 10).
    fn raw_os_handle(&self) -> puy_host::RawOsHandle;
}

#[cfg(windows)]
mod windows_sources {
    use std::os::windows::io::{AsRawSocket, RawSocket};

    use mio::net::{TcpListener, TcpStream, UdpSocket};

    use super::Source;

    macro_rules! socket_source {
        ($($ty:ty),+ $(,)?) => {
            $(impl Source for $ty {
                fn socket(&self) -> Option<RawSocket> {
                    Some(self.as_raw_socket())
                }

                fn raw_os_handle(&self) -> puy_host::RawOsHandle {
                    puy_host::RawOsHandle::Socket(self.as_raw_socket())
                }
            })+
        };
    }

    socket_source!(TcpListener, TcpStream, UdpSocket);

    impl Source for mio::windows::NamedPipe {
        fn socket(&self) -> Option<RawSocket> {
            None
        }

        fn raw_os_handle(&self) -> puy_host::RawOsHandle {
            use std::os::windows::io::AsRawHandle;
            puy_host::RawOsHandle::Handle(self.as_raw_handle())
        }
    }
}

/// The OS handle of a source, to lend to an extension (`docs/design/net.md` 10).
#[cfg(unix)]
pub(crate) fn raw_os_handle(source: &dyn Source) -> Option<puy_host::RawOsHandle> {
    Some(puy_host::RawOsHandle::Fd(source.as_raw_fd()))
}

/// The OS handle of a source, to lend to an extension (`docs/design/net.md` 10).
#[cfg(windows)]
pub(crate) fn raw_os_handle(source: &dyn Source) -> Option<puy_host::RawOsHandle> {
    Some(source.raw_os_handle())
}

/// The OS handle of a source: none where the OS has no handles to lend.
#[cfg(not(any(unix, windows)))]
pub(crate) fn raw_os_handle(_source: &dyn Source) -> Option<puy_host::RawOsHandle> {
    None
}

/// A source that can hand its OS handle over to an extension (`docs/design/net.md` 10). mio's
/// Windows named pipes cannot: they keep the data they read ahead and have no way to let go
/// of their handle.
pub(crate) trait Detach: Source {
    fn into_os_handle(self) -> puy_host::OwnedOsHandle;
}

macro_rules! detach {
    ($variant:ident, $owned:ty: $($ty:ty),+ $(,)?) => {
        $(impl Detach for $ty {
            fn into_os_handle(self) -> puy_host::OwnedOsHandle {
                puy_host::OwnedOsHandle::$variant(<$owned>::from(self))
            }
        })+
    };
}

#[cfg(unix)]
detach!(
    Fd, std::os::fd::OwnedFd:
    mio::net::TcpStream,
    mio::net::TcpListener,
    mio::net::UdpSocket,
    mio::net::UnixStream,
    mio::net::UnixListener,
    mio::unix::pipe::Receiver,
    mio::unix::pipe::Sender,
);

#[cfg(windows)]
detach!(
    Socket, std::os::windows::io::OwnedSocket:
    mio::net::TcpStream,
    mio::net::TcpListener,
    mio::net::UdpSocket,
);

#[cfg(not(any(unix, windows)))]
pub use mio::event::Source;

/// A notifier can be called outside the isolate thread by the VM's wake queue.
pub(crate) type Notifier = Box<dyn Fn() + Send + Sync>;

const WAKE: Token = Token(0);

struct Event {
    token: Token,
    readable: bool,
    writable: bool,
}

trait Backend {
    fn register(
        &mut self,
        source: &mut dyn Source,
        token: Token,
        interest: Interest,
    ) -> io::Result<()>;
    fn reregister(
        &mut self,
        source: &mut dyn Source,
        token: Token,
        interest: Interest,
    ) -> io::Result<()>;
    fn deregister(&mut self, source: &mut dyn Source, token: Token) -> io::Result<()>;
    fn wait(&mut self, limit: Option<Duration>, state: &mut WaitState<'_>) -> io::Result<()>;
    fn notifier(&self) -> Notifier;
}

struct Mio {
    poll: mio::Poll,
    events: mio::Events,
    waker: Arc<mio::Waker>,
}

impl Mio {
    fn new() -> io::Result<Self> {
        let poll = mio::Poll::new()?;
        let waker = Arc::new(mio::Waker::new(poll.registry(), WAKE)?);
        Ok(Self {
            poll,
            events: mio::Events::with_capacity(128),
            waker,
        })
    }
}

impl Backend for Mio {
    fn register(
        &mut self,
        source: &mut dyn Source,
        token: Token,
        interest: Interest,
    ) -> io::Result<()> {
        self.poll.registry().register(source, token, interest)
    }

    fn reregister(
        &mut self,
        source: &mut dyn Source,
        token: Token,
        interest: Interest,
    ) -> io::Result<()> {
        self.poll.registry().reregister(source, token, interest)
    }

    fn deregister(&mut self, source: &mut dyn Source, _token: Token) -> io::Result<()> {
        self.poll.registry().deregister(source)
    }

    fn wait(&mut self, limit: Option<Duration>, state: &mut WaitState<'_>) -> io::Result<()> {
        match self.poll.poll(&mut self.events, limit) {
            Ok(()) => {}
            // Let the run loop check its deadlines again before retrying the wait.
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(()),
            Err(e) => return Err(e),
        }
        for event in &self.events {
            if event.token() != WAKE {
                state.signal(Event {
                    token: event.token(),
                    readable: event.is_readable() || event.is_read_closed() || event.is_error(),
                    writable: event.is_writable() || event.is_write_closed() || event.is_error(),
                });
            }
        }
        Ok(())
    }

    fn notifier(&self) -> Notifier {
        let waker = Arc::clone(&self.waker);
        Box::new(move || {
            let _ = waker.wake();
        })
    }
}

#[derive(Default)]
struct Direction {
    ready: bool,
    /// The operation waiting in this direction.
    waker: Option<Waker>,
    /// The tasks watching this direction without an operation (`TPoll`).
    watchers: Vec<Waker>,
}

impl Direction {
    fn signal(&mut self, wakers: &mut Vec<Waker>) {
        self.ready = true;
        if let Some(waker) = self.waker.take() {
            wakers.push(waker);
        }
        wakers.append(&mut self.watchers);
    }

    /// Whether a task waits for this direction.
    fn waited(&self) -> bool {
        self.waker.is_some() || !self.watchers.is_empty()
    }

    /// An operation waits in this direction. A wait that was not there yet is I/O the isolate
    /// starts ([`crate::pool::stir`]); polling it again is not.
    fn wait(&mut self, waker: &Waker) {
        if !self.waker.as_ref().is_some_and(|w| w.will_wake(waker)) {
            crate::pool::stir();
        }
        self.waker = Some(waker.clone());
    }

    fn watch(&mut self, waker: &Waker) {
        if !self.watchers.iter().any(|w| w.will_wake(waker)) {
            crate::pool::stir();
            self.watchers.push(waker.clone());
        }
    }
}

struct Entry {
    interest: Interest,
    read: Direction,
    write: Direction,
    /// The watchers of directions the source is not registered for, which only its
    /// deregistration wakes.
    closing: Vec<Waker>,
}

struct WaitState<'a> {
    readiness: &'a mut HashMap<Token, Entry>,
    wakers: &'a mut Vec<Waker>,
}

impl WaitState<'_> {
    fn signal(&mut self, event: Event) {
        let Some(state) = self.readiness.get_mut(&event.token) else {
            return;
        };
        if event.readable && state.interest.is_readable() {
            state.read.signal(self.wakers);
        }
        if event.writable && state.interest.is_writable() {
            state.write.signal(self.wakers);
        }
    }
}

/// The readiness reactor of an isolate's thread. The waiter and I/O hosts share it with `Rc`.
pub struct Reactor {
    kind: IoBackend,
    backend: RefCell<Box<dyn Backend>>,
    readiness: RefCell<HashMap<Token, Entry>>,
    next_token: Cell<usize>,
}

impl Reactor {
    /// Creates a reactor with the current setting (automatic unless set by the embedder).
    pub fn new() -> io::Result<Rc<Self>> {
        Self::with_backend(current_setting())
    }

    fn with_backend(setting: IoBackendSetting) -> io::Result<Rc<Self>> {
        #[cfg(unix)]
        crate::signals::ignore_sigpipe();
        let kind = selected_backend(setting)
            .map_err(|message| io::Error::new(io::ErrorKind::Unsupported, message))?;
        let backend: Box<dyn Backend> = match setting {
            #[cfg(any(unix, windows))]
            IoBackendSetting::Backend(IoBackend::Poll | IoBackend::Select) => {
                Box::new(level::Level::new(kind)?)
            }
            _ => Box::new(Mio::new()?),
        };
        Ok(Rc::new(Self {
            kind,
            backend: RefCell::new(backend),
            readiness: RefCell::new(HashMap::new()),
            next_token: Cell::new(1),
        }))
    }

    /// The actual backend in use.
    pub fn io_backend(&self) -> IoBackend {
        self.kind
    }

    /// Registers a source and takes ownership of it until the registration is dropped.
    pub fn register<S: Source>(
        self: &Rc<Self>,
        mut source: S,
        interest: Interest,
    ) -> io::Result<Registration<S>> {
        let next = self.next_token.get();
        let token = Token(next);
        // Never reuse a token: the backend may still deliver an event for a removed source.
        self.next_token.set(
            next.checked_add(1)
                .ok_or_else(|| io::Error::other("reactor tokens exhausted"))?,
        );
        self.backend
            .borrow_mut()
            .register(&mut source, token, interest)?;
        self.readiness.borrow_mut().insert(
            token,
            Entry {
                interest,
                read: Direction::default(),
                write: Direction::default(),
                closing: Vec::new(),
            },
        );
        Ok(Registration {
            reactor: Rc::clone(self),
            source,
            token,
        })
    }

    /// Waits for readiness, a notification, or the given time limit.
    pub fn wait(&self, limit: Option<Duration>) -> io::Result<()> {
        let mut wakers = Vec::new();
        let result = self.backend.borrow_mut().wait(
            limit,
            &mut WaitState {
                readiness: &mut self.readiness.borrow_mut(),
                wakers: &mut wakers,
            },
        );
        // Wake only once the borrows are released: a waker can run arbitrary code.
        for waker in wakers {
            waker.wake();
        }
        result
    }

    /// Whether a task waits for the readiness of a registered source (an operation or a
    /// watcher), which only the outside (a peer, a child, the OS) can bring.
    pub(crate) fn has_waits(&self) -> bool {
        self.readiness
            .borrow()
            .values()
            .any(|entry| entry.read.waited() || entry.write.waited())
    }

    pub(crate) fn notifier(&self) -> Notifier {
        self.backend.borrow().notifier()
    }
}

/// Owns a registered source and deregisters it before closing it.
pub struct Registration<S: Source> {
    reactor: Rc<Reactor>,
    source: S,
    token: Token,
}

impl<S: Source> Registration<S> {
    /// The registered source to perform nonblocking I/O on.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// Changes the registered directions and forgets readiness for removed directions.
    pub fn reregister(&mut self, interest: Interest) -> io::Result<()> {
        self.reactor
            .backend
            .borrow_mut()
            .reregister(&mut self.source, self.token, interest)?;
        let mut table = self.reactor.readiness.borrow_mut();
        let state = table
            .get_mut(&self.token)
            .expect("the registration owns its entry");
        state.interest = interest;
        let mut removed = Vec::new();
        if !interest.is_readable() {
            removed.append(&mut std::mem::take(&mut state.read).watchers);
        }
        if !interest.is_writable() {
            removed.append(&mut std::mem::take(&mut state.write).watchers);
        }
        drop(table);
        // Watchers look again at what the registration now has.
        for waker in removed {
            waker.wake();
        }
        Ok(())
    }

    /// Ready when any requested direction is ready. An idle direction holds one waker.
    /// Poll only directions in the current registration.
    pub fn poll_ready(&self, cx: &Context<'_>, interest: Interest) -> Poll<()> {
        let mut table = self.reactor.readiness.borrow_mut();
        let state = table
            .get_mut(&self.token)
            .expect("the registration owns its entry");
        let read = interest.is_readable() && state.interest.is_readable();
        let write = interest.is_writable() && state.interest.is_writable();
        debug_assert!(read || write, "poll_ready needs a registered direction");
        if (read && state.read.ready) || (write && state.write.ready) {
            crate::pool::stir();
            return Poll::Ready(());
        }
        if read {
            state.read.wait(cx.waker());
        }
        if write {
            state.write.wait(cx.waker());
        }
        Poll::Pending
    }

    /// Clears the directions for which an operation returned `WouldBlock`.
    pub fn clear_ready(&self, interest: Interest) {
        let mut table = self.reactor.readiness.borrow_mut();
        let state = table
            .get_mut(&self.token)
            .expect("the registration owns its entry");
        if interest.is_readable() {
            state.read.ready = false;
        }
        if interest.is_writable() {
            state.write.ready = false;
        }
    }

    /// The registered directions of `wanted` that are ready (`docs/design/net.md` 9.3). Where the
    /// OS can say without waiting, it decides and its answer becomes the readiness (a direction
    /// found not ready waits for the next event, as after `WouldBlock`); elsewhere the readiness
    /// of the last events decides. `Pending` keeps the waker of `cx` next to the waker of an
    /// operation in each direction, until an event in one of them or the deregistration.
    pub fn poll_readiness(&mut self, cx: &Context<'_>, wanted: Readiness) -> Poll<Readiness> {
        let mut table = self.reactor.readiness.borrow_mut();
        let state = table
            .get_mut(&self.token)
            .expect("the registration owns its entry");
        let interest = state.interest;
        let unregistered = !wanted
            .and(Readiness {
                read: !interest.is_readable(),
                write: !interest.is_writable(),
            })
            .is_empty();
        let wanted = wanted.and(Readiness {
            read: interest.is_readable(),
            write: interest.is_writable(),
        });
        let probed = if wanted.is_empty() {
            None
        } else {
            probe(&self.source, wanted)
        };
        let ready = match probed {
            Some(ready) => {
                if wanted.read {
                    state.read.ready = ready.read;
                }
                if wanted.write {
                    state.write.ready = ready.write;
                }
                ready
            }
            None => Readiness {
                read: wanted.read && state.read.ready,
                write: wanted.write && state.write.ready,
            },
        };
        if !ready.is_empty() {
            crate::pool::stir();
            return Poll::Ready(ready);
        }
        if wanted.read {
            state.read.watch(cx.waker());
        }
        if wanted.write {
            state.write.watch(cx.waker());
        }
        if unregistered && !state.closing.iter().any(|w| w.will_wake(cx.waker())) {
            state.closing.push(cx.waker().clone());
        }
        drop(table);
        if probed.is_some() {
            self.rearm(interest);
        }
        Poll::Pending
    }

    /// After the OS said a direction is not ready, makes sure the next readiness gives an event.
    /// mio on Windows stops watching a direction once it delivered an event, until an operation
    /// meets `WouldBlock` and registers the source again; the probe performed no operation.
    #[cfg(windows)]
    fn rearm(&mut self, interest: Interest) {
        let _ =
            self.reactor
                .backend
                .borrow_mut()
                .reregister(&mut self.source, self.token, interest);
    }

    /// Elsewhere a new readiness always gives an event.
    #[cfg(not(windows))]
    fn rearm(&mut self, _interest: Interest) {}

    /// The OS handle of the source, for a wait set of another backend (`docs/design/net.md` 9.3).
    pub(crate) fn poll_handle(&self) -> Option<PollHandle> {
        handle_of(&self.source)
    }

    /// Keeps `waker` until the registration is dropped (the source is closed).
    pub(crate) fn watch_closing(&self, waker: &Waker) {
        let mut table = self.reactor.readiness.borrow_mut();
        let state = table
            .get_mut(&self.token)
            .expect("the registration owns its entry");
        if !state.closing.iter().any(|w| w.will_wake(waker)) {
            state.closing.push(waker.clone());
        }
    }

    /// Drops a waker [`Registration::watch_closing`] kept that wakes `waker`'s task.
    pub(crate) fn unwatch_closing(&self, waker: &Waker) {
        let mut table = self.reactor.readiness.borrow_mut();
        let state = table
            .get_mut(&self.token)
            .expect("the registration owns its entry");
        state.closing.retain(|w| !w.will_wake(waker));
    }

    /// The number of wakers kept for the closing of the source.
    #[cfg(test)]
    pub(crate) fn closing_watchers(&self) -> usize {
        self.reactor.readiness.borrow()[&self.token].closing.len()
    }

    /// Forgets a suspended operation without changing the readiness of the source.
    pub(crate) fn clear_waiter(&self, interest: Interest) {
        let mut table = self.reactor.readiness.borrow_mut();
        let state = table
            .get_mut(&self.token)
            .expect("the registration owns its entry");
        if interest.is_readable() {
            state.read.waker = None;
        }
        if interest.is_writable() {
            state.write.waker = None;
        }
    }
}

impl<S: Source> Registration<S> {
    /// Deregisters the source and gives it back open (`docs/design/net.md` 10): watchers learn
    /// that the registration is gone, as when it is dropped.
    pub(crate) fn into_source(self) -> S {
        let mut this = std::mem::ManuallyDrop::new(self);
        this.release();
        // SAFETY: `this` is never dropped or used again, so each field is moved out once.
        unsafe {
            drop(std::ptr::read(&this.reactor));
            std::ptr::read(&this.source)
        }
    }

    fn release(&mut self) {
        // Closing a source is I/O of the isolate: its peer may answer soon
        crate::pool::stir();
        let _ = self
            .reactor
            .backend
            .borrow_mut()
            .deregister(&mut self.source, self.token);
        let entry = self.reactor.readiness.borrow_mut().remove(&self.token);
        // Watchers learn that the source is gone; the endpoint wakes its own operations.
        if let Some(entry) = entry {
            let watchers = entry.read.watchers.into_iter().chain(entry.write.watchers);
            for waker in watchers.chain(entry.closing) {
                waker.wake();
            }
        }
    }
}

impl<S: Source> Drop for Registration<S> {
    fn drop(&mut self) {
        self.release();
    }
}

/// The OS handle of a source.
#[cfg(unix)]
fn handle_of(source: &dyn Source) -> Option<PollHandle> {
    Some(PollHandle::Fd(source.as_raw_fd()))
}

/// The OS handle of a source: a socket, or a handle only the reactor waits on (a pipe).
#[cfg(windows)]
fn handle_of(source: &dyn Source) -> Option<PollHandle> {
    Some(
        source
            .socket()
            .map_or(PollHandle::WindowsHandle, PollHandle::Socket),
    )
}

#[cfg(not(any(unix, windows)))]
fn handle_of(_source: &dyn Source) -> Option<PollHandle> {
    None
}

/// The directions of `wanted` the OS reports ready now for a source, without waiting; `None`
/// when it cannot say (mio holds the data of a Windows named pipe itself).
fn probe(source: &dyn Source, wanted: Readiness) -> Option<Readiness> {
    probe_handle(handle_of(source)?, wanted)
}

/// The directions of `wanted` the OS reports ready now, without waiting; `None` when it cannot
/// say. A hang-up or an error reports all of `wanted`, for the next operation to see it.
#[cfg(unix)]
pub(crate) fn probe_handle(handle: PollHandle, wanted: Readiness) -> Option<Readiness> {
    let PollHandle::Fd(fd) = handle else {
        return None;
    };
    let mut events = 0;
    if wanted.read {
        events |= libc::POLLIN;
    }
    if wanted.write {
        events |= libc::POLLOUT;
    }
    let mut fd = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    let n = loop {
        // SAFETY: one valid pollfd, and a zero timeout never blocks.
        let n = unsafe { libc::poll(&mut fd, 1, 0) };
        if n >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            break n;
        }
    };
    if n < 0 {
        // The next operation meets the failure.
        return Some(wanted);
    }
    if fd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
        return Some(wanted);
    }
    Some(Readiness {
        read: wanted.read && fd.revents & libc::POLLIN != 0,
        write: wanted.write && fd.revents & libc::POLLOUT != 0,
    })
}

/// The directions of `wanted` the OS reports ready now, without waiting, for a socket; `None`
/// for other handles. A hang-up or an error reports all of `wanted`.
#[cfg(windows)]
pub(crate) fn probe_handle(handle: PollHandle, wanted: Readiness) -> Option<Readiness> {
    use windows_sys::Win32::Networking::WinSock::{
        POLLERR, POLLHUP, POLLNVAL, POLLRDNORM, POLLWRNORM, WSAPOLLFD, WSAPoll,
    };

    let PollHandle::Socket(socket) = handle else {
        return None;
    };
    let mut events = 0;
    if wanted.read {
        events |= POLLRDNORM;
    }
    if wanted.write {
        events |= POLLWRNORM;
    }
    let mut fd = WSAPOLLFD {
        fd: socket as _,
        events,
        revents: 0,
    };
    // SAFETY: one valid WSAPOLLFD, and a zero timeout never blocks.
    let n = unsafe { WSAPoll(&mut fd, 1, 0) };
    if n < 0 || fd.revents & (POLLHUP | POLLERR | POLLNVAL) != 0 {
        return Some(wanted);
    }
    Some(Readiness {
        read: wanted.read && fd.revents & POLLRDNORM != 0,
        write: wanted.write && fd.revents & POLLWRNORM != 0,
    })
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn probe_handle(_handle: PollHandle, _wanted: Readiness) -> Option<Readiness> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io_backend_setting;
    use std::ffi::OsStr;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::Wake;
    use std::time::Instant;

    fn backends() -> impl Iterator<Item = IoBackendSetting> {
        [
            IoBackendSetting::Auto,
            #[cfg(unix)]
            IoBackendSetting::Backend(IoBackend::Poll),
            #[cfg(any(unix, windows))]
            IoBackendSetting::Backend(IoBackend::Select),
        ]
        .into_iter()
    }

    // Auto reports the OS backend, and naming that backend explicitly selects the same one.
    #[test]
    fn auto_uses_the_os_backend() {
        let (name, expected) = if cfg!(any(target_os = "linux", target_os = "android")) {
            ("epoll", IoBackend::Epoll)
        } else if cfg!(any(
            target_vendor = "apple",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd"
        )) {
            ("kqueue", IoBackend::Kqueue)
        } else if cfg!(windows) {
            ("iocp", IoBackend::Iocp)
        } else {
            return;
        };
        assert_eq!(
            Reactor::with_backend(IoBackendSetting::Auto)
                .unwrap()
                .io_backend(),
            expected
        );
        let explicit = io_backend_setting(Some(OsStr::new(name))).unwrap().unwrap();
        assert_eq!(
            Reactor::with_backend(explicit).unwrap().io_backend(),
            expected
        );
    }

    // A backend of another OS and names outside the accepted list fail with F0006's text.
    #[test]
    fn backend_setting_rejects_invalid_values() {
        let unavailable: &[&str] = if cfg!(windows) {
            &["epoll", "poll"]
        } else {
            &["iocp"]
        };
        assert_eq!(io_backend_setting(None), Ok(None));
        assert_eq!(
            io_backend_setting(Some(OsStr::new("auto"))),
            Ok(Some(IoBackendSetting::Auto))
        );
        for name in unavailable {
            assert_eq!(
                io_backend_setting(Some(OsStr::new(name))),
                Err(format!(
                    "invalid runtime setting `PUY_IO_BACKEND`: `{name}` is not available on this OS"
                ))
            );
        }
        for name in ["bogus", "AUTO", "POLL", "SELECT"] {
            assert_eq!(
                io_backend_setting(Some(OsStr::new(name))),
                Err(format!(
                    "invalid runtime setting `PUY_IO_BACKEND`: unknown backend `{name}` (expected auto, epoll, kqueue, iocp, poll or select)"
                ))
            );
        }
    }

    // Both explicit level-triggered names select the backend they identify.
    #[test]
    fn explicit_level_backends_report_their_kind() {
        let available: &[(&str, IoBackend)] = &[
            #[cfg(unix)]
            ("poll", IoBackend::Poll),
            #[cfg(any(unix, windows))]
            ("select", IoBackend::Select),
        ];
        for &(name, kind) in available {
            let setting = IoBackendSetting::Backend(kind);
            assert_eq!(
                io_backend_setting(Some(OsStr::new(name))),
                Ok(Some(setting))
            );
            assert_eq!(Reactor::with_backend(setting).unwrap().io_backend(), kind);
        }
    }

    #[derive(Default)]
    struct Awoken(AtomicBool);

    impl Wake for Awoken {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    // Incoming loopback data wakes a pending read. A WouldBlock clears the cached readiness.
    #[test]
    fn loopback_data_wakes_pending_read() {
        for setting in backends() {
            check_loopback_data_wakes_pending_read(setting);
        }
    }

    fn check_loopback_data_wakes_pending_read(setting: IoBackendSetting) {
        use mio::net::TcpListener;

        let reactor = Reactor::with_backend(setting).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = listener.local_addr().unwrap();
        let listener = reactor.register(listener, Interest::READABLE).unwrap();
        let mut peer = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(5))
            .expect("connect to the loopback listener");
        let awoken = Arc::new(Awoken::default());
        let waker = Waker::from(Arc::clone(&awoken));
        let cx = Context::from_waker(&waker);
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match listener.source().accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    listener.clear_ready(Interest::READABLE);
                    assert_eq!(
                        listener.poll_ready(&cx, Interest::READABLE),
                        Poll::Pending,
                        "{setting:?}"
                    );
                    let left = deadline.saturating_duration_since(Instant::now());
                    assert!(!left.is_zero(), "{setting:?}: connection was not accepted");
                    reactor.wait(Some(left)).unwrap();
                }
                Err(e) => panic!("accept the loopback connection: {e}"),
            }
        };
        drop(listener);
        let stream = reactor.register(stream, Interest::READABLE).unwrap();
        awoken.0.store(false, Ordering::Relaxed);

        let mut buf = [0; 1];
        assert_eq!(
            stream.source().read(&mut buf).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(stream.poll_ready(&cx, Interest::READABLE), Poll::Pending);

        peer.write_all(b"x").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !awoken.0.load(Ordering::Relaxed) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "{setting:?}: loopback readiness did not wake the reader"
            );
            reactor.wait(Some(left)).unwrap();
        }
        assert_eq!(stream.poll_ready(&cx, Interest::READABLE), Poll::Ready(()));
        // The readiness stays set until an operation says it would block.
        assert_eq!(stream.poll_ready(&cx, Interest::READABLE), Poll::Ready(()));
        stream.source().read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"x");
        assert_eq!(
            stream.source().read(&mut buf).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        stream.clear_ready(Interest::READABLE);
        assert_eq!(stream.poll_ready(&cx, Interest::READABLE), Poll::Pending);
    }

    // The WakeQueue notifier can interrupt a wait with no deadline from another thread.
    #[test]
    fn notifier_wakes_an_unbounded_wait() {
        for setting in backends() {
            check_notifier_wakes_an_unbounded_wait(setting);
        }
    }

    fn check_notifier_wakes_an_unbounded_wait(setting: IoBackendSetting) {
        use std::sync::mpsc;

        let (send_notifier, recv_notifier) = mpsc::channel::<Notifier>();
        let (send_result, recv_result) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            let reactor = Reactor::with_backend(setting).unwrap();
            send_notifier.send(reactor.notifier()).unwrap();
            send_result.send(reactor.wait(None)).unwrap();
        });
        let notify = recv_notifier
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|e| panic!("{setting:?}: waiting for notifier: {e}"));
        notify();
        recv_result
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|e| panic!("{setting:?}: waiting for wake: {e}"))
            .unwrap_or_else(|e| panic!("{setting:?}: reactor wait: {e}"));
        waiter.join().unwrap();
    }

    // An idle writable direction on the same socket must not take part in a level wait.
    #[test]
    fn level_backends_watch_only_pending_directions() {
        for setting in backends().filter(|setting| *setting != IoBackendSetting::Auto) {
            let reactor = Reactor::with_backend(setting).unwrap();
            let socket = mio::net::UdpSocket::bind("127.0.0.1:0".parse().unwrap()).unwrap();
            let addr = socket.local_addr().unwrap();
            let socket = reactor
                .register(socket, Interest::READABLE | Interest::WRITABLE)
                .unwrap();
            let cx = Context::from_waker(Waker::noop());
            assert_eq!(socket.poll_ready(&cx, Interest::READABLE), Poll::Pending);
            socket.source().send_to(b"x", addr).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(!remaining.is_zero(), "{setting:?}: datagram not received");
                reactor.wait(Some(remaining)).unwrap();
                if socket.poll_ready(&cx, Interest::READABLE).is_ready() {
                    break;
                }
            }
            assert_eq!(
                socket.poll_ready(&cx, Interest::WRITABLE),
                Poll::Pending,
                "{setting:?}: idle writable direction was reported"
            );
            reactor.wait(Some(Duration::ZERO)).unwrap();
            assert_eq!(
                socket.poll_ready(&cx, Interest::WRITABLE),
                Poll::Ready(()),
                "{setting:?}: pending writable direction was not reported"
            );
        }
    }

    // A watcher sees data only once it is there: readiness left from a read that did not reach
    // WouldBlock is checked with the OS. Data and the deregistration both wake it, also when it
    // watches a direction the source is not registered for.
    #[test]
    fn readiness_watchers_wake_on_data_and_deregistration() {
        for setting in backends() {
            check_readiness_watchers(setting);
        }
    }

    fn check_readiness_watchers(setting: IoBackendSetting) {
        let read = Readiness {
            read: true,
            write: false,
        };
        let reactor = Reactor::with_backend(setting).unwrap();
        let socket = mio::net::UdpSocket::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = socket.local_addr().unwrap();
        let mut socket = reactor.register(socket, Interest::READABLE).unwrap();
        let awoken = Arc::new(Awoken::default());
        let waker = Waker::from(Arc::clone(&awoken));
        let cx = Context::from_waker(&waker);
        assert_eq!(
            socket.poll_readiness(&cx, read),
            Poll::Pending,
            "{setting:?}"
        );

        socket.source().send_to(b"x", addr).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !awoken.0.load(Ordering::Relaxed) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "{setting:?}: the datagram did not wake the watcher"
            );
            reactor.wait(Some(left)).unwrap();
        }
        assert_eq!(
            socket.poll_readiness(&cx, read),
            Poll::Ready(read),
            "{setting:?}"
        );
        // Reading the only datagram leaves the readiness set; the OS says it is gone.
        socket.source().recv_from(&mut [0; 4]).unwrap();
        assert_eq!(
            socket.poll_readiness(&cx, read),
            Poll::Pending,
            "{setting:?}"
        );

        // A direction the source is not registered for is never ready; only the
        // deregistration wakes its watcher.
        let closing = Arc::new(Awoken::default());
        let closing_waker = Waker::from(Arc::clone(&closing));
        let write = Readiness {
            read: false,
            write: true,
        };
        assert_eq!(
            socket.poll_readiness(&Context::from_waker(&closing_waker), write),
            Poll::Pending,
            "{setting:?}"
        );
        awoken.0.store(false, Ordering::Relaxed);
        drop(socket);
        assert!(
            awoken.0.load(Ordering::Relaxed),
            "{setting:?}: the deregistration did not wake the watcher"
        );
        assert!(
            closing.0.load(Ordering::Relaxed),
            "{setting:?}: the deregistration did not wake the watcher of an unregistered direction"
        );
    }

    // Reject descriptors outside the bitset before invoking select's fd macros.
    #[cfg(unix)]
    #[test]
    fn select_rejects_descriptors_at_or_above_fd_setsize() {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

        struct TestSource(RawFd);
        impl AsRawFd for TestSource {
            fn as_raw_fd(&self) -> RawFd {
                self.0
            }
        }
        impl mio::event::Source for TestSource {
            fn register(&mut self, _: &mio::Registry, _: Token, _: Interest) -> io::Result<()> {
                unreachable!("select checks the handle directly")
            }
            fn reregister(&mut self, _: &mio::Registry, _: Token, _: Interest) -> io::Result<()> {
                unreachable!("select checks the handle directly")
            }
            fn deregister(&mut self, _: &mio::Registry) -> io::Result<()> {
                unreachable!("select checks the handle directly")
            }
        }

        let reactor = Reactor::with_backend(IoBackendSetting::Backend(IoBackend::Select)).unwrap();
        let (_, reader) = mio::unix::pipe::new().unwrap();
        let boundary = libc::FD_SETSIZE as RawFd;
        // SAFETY: reader is open. F_DUPFD_CLOEXEC reserves a free descriptor atomically.
        let fd = unsafe { libc::fcntl(reader.as_raw_fd(), libc::F_DUPFD_CLOEXEC, boundary) };
        let duplicate = if fd >= 0 {
            // SAFETY: fcntl returned a newly owned descriptor.
            Some(unsafe { OwnedFd::from_raw_fd(fd) })
        } else {
            let error = io::Error::last_os_error();
            assert!(matches!(
                error.raw_os_error(),
                Some(libc::EINVAL | libc::EMFILE)
            ));
            // A low per-process limit can prevent making a real descriptor at the boundary.
            None
        };
        let fd = duplicate.as_ref().map_or(boundary, AsRawFd::as_raw_fd);
        let error = reactor
            .register(TestSource(fd), Interest::READABLE)
            .err()
            .expect("select must reject the descriptor at registration");
        let host_error = puy_host::HostError::from_io(&error);
        assert_eq!(host_error.kind, puy_host::HostErrorKind::Other);
        assert_eq!(
            host_error.message,
            format!("the handle number {fd} is too large for select")
        );
    }
}
