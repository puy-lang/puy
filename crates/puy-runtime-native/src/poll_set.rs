//! The wait sets of a `TPoll` that names a backend other than the reactor's
//! (`docs/design/net.md` 9.3).
//!
//! A set is made for each wait, with the handles and directions the wait was given, and waits on
//! a thread of the pool without a limit (not the pool of the file operations, which it could fill
//! up), so that the OS's wait does not hold up the isolate's thread. The set
//! only says that something may have changed: the readiness is asked of the OS without waiting
//! on the isolate's thread, before and after each wait of the set. Closing a source wakes the
//! wait through its registration; dropping the wait wakes the set and discards it.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Poll, Waker};

use puy_host::{HostError, HostFuture, IoBackend, PollHandle, PollSets, PollSource, Readiness};

use crate::io_backend::{IoBackendSetting, selected_backend};
use crate::pool::Work;
use crate::reactor::{Notifier, level, probe_handle};

/// The wait sets of the native runtime, beside a reactor of `reactor`.
pub(crate) struct NativePollSets {
    reactor: IoBackend,
}

impl NativePollSets {
    pub(crate) fn new(reactor: IoBackend) -> Self {
        Self { reactor }
    }
}

impl PollSets for NativePollSets {
    fn check_backend(&self, backend: IoBackend) -> Result<(), HostError> {
        if selected_backend(IoBackendSetting::Backend(backend)).is_err() {
            return Err(HostError::unsupported("is not available on this OS"));
        }
        // A handle is associated with one completion port, and mio cannot register a socket
        // it does not own in another one.
        if backend == IoBackend::Iocp && self.reactor != IoBackend::Iocp {
            return Err(HostError::unsupported(format!(
                "cannot wait on the handles of the runtime's ({})",
                self.reactor.name()
            )));
        }
        Ok(())
    }

    fn check(
        &self,
        backend: IoBackend,
        entries: &[(PollHandle, Readiness)],
    ) -> Result<(), HostError> {
        match backend {
            IoBackend::Poll | IoBackend::Select => {
                level::check(backend, entries).map_err(|err| HostError::from_io(&err))
            }
            _ => Ok(()),
        }
    }

    fn wait(
        &mut self,
        backend: IoBackend,
        entries: Vec<(Rc<dyn PollSource>, Readiness)>,
        block: bool,
    ) -> HostFuture<Vec<Readiness>> {
        let mut waiting: Option<Waiting> = None;
        let mut closing = Closing {
            entries: entries.clone(),
            waker: None,
        };
        Box::pin(std::future::poll_fn(move |cx| {
            loop {
                let ready: Vec<_> = entries
                    .iter()
                    .map(|(source, wanted)| now(&**source, *wanted))
                    .collect();
                if !block || ready.iter().any(|ready| !ready.is_empty()) {
                    waiting = None;
                    return Poll::Ready(Ok(ready));
                }
                // A source closed from now on wakes this task.
                closing.watch(cx.waker());
                if entries
                    .iter()
                    .filter(|(_, wanted)| !wanted.is_empty())
                    .any(|(source, _)| source.poll_closed(cx).is_ready())
                {
                    continue;
                }
                let current = match &mut waiting {
                    Some(current) => current,
                    None => {
                        let handles: Vec<_> = entries
                            .iter()
                            .filter(|(_, wanted)| !wanted.is_empty())
                            .filter_map(|(source, wanted)| {
                                source.poll_handle().map(|handle| (handle, *wanted))
                            })
                            .collect();
                        match Waiting::start(backend, &handles) {
                            Ok(started) => waiting.insert(started),
                            Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
                        }
                    }
                };
                let result = std::task::ready!(Pin::new(&mut current.done).poll(cx));
                waiting = None;
                match result {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                    Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
                }
            }
        }))
    }
}

/// The waker a wait left with its sources for their closing, taken back when the wait ends.
struct Closing {
    entries: Vec<(Rc<dyn PollSource>, Readiness)>,
    waker: Option<Waker>,
}

impl Closing {
    /// Remembers the waker the sources keep from now on, forgetting a previous one.
    fn watch(&mut self, waker: &Waker) {
        if self.waker.as_ref().is_some_and(|old| old.will_wake(waker)) {
            return;
        }
        self.forget();
        self.waker = Some(waker.clone());
    }

    fn forget(&mut self) {
        if let Some(waker) = self.waker.take() {
            for (source, _) in &self.entries {
                source.forget_closed(&waker);
            }
        }
    }
}

impl Drop for Closing {
    fn drop(&mut self) {
        self.forget();
    }
}

/// The ready directions of `wanted` now: all of them for a closed source (and for a handle the
/// OS cannot say about, for the next operation to find out), none without a direction.
fn now(source: &dyn PollSource, wanted: Readiness) -> Readiness {
    if wanted.is_empty() {
        return Readiness::NONE;
    }
    match source.poll_handle() {
        Some(handle) => probe_handle(handle, wanted).unwrap_or(wanted),
        None => wanted,
    }
}

/// A set waiting on a thread of the pool.
struct Waiting {
    done: Work<io::Result<()>>,
    wake: Notifier,
}

impl Waiting {
    fn start(backend: IoBackend, handles: &[(PollHandle, Readiness)]) -> io::Result<Waiting> {
        match backend {
            IoBackend::Poll | IoBackend::Select => {
                let set = level::OneWait::new(backend, handles)?;
                let wake = set.notifier();
                Ok(Waiting {
                    done: crate::pool::waiting(move || set.wait())?,
                    wake,
                })
            }
            #[cfg(unix)]
            IoBackend::Epoll | IoBackend::Kqueue => {
                let set = MioWait::new(handles)?;
                let waker = std::sync::Arc::clone(&set.waker);
                Ok(Waiting {
                    done: crate::pool::waiting(move || set.wait())?,
                    wake: Box::new(move || {
                        let _ = waker.wake();
                    }),
                })
            }
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the backend has no wait sets here",
            )),
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        // The thread leaves the OS's wait; its result is discarded.
        (self.wake)();
    }
}

/// A set of epoll or kqueue (mio, on the descriptors without owning them) for one wait.
#[cfg(unix)]
struct MioWait {
    poll: mio::Poll,
    waker: std::sync::Arc<mio::Waker>,
}

#[cfg(unix)]
impl MioWait {
    const WAKE: mio::Token = mio::Token(usize::MAX);

    fn new(handles: &[(PollHandle, Readiness)]) -> io::Result<Self> {
        use mio::{Interest, Token, unix::SourceFd};

        let poll = mio::Poll::new()?;
        for (index, (handle, wanted)) in handles.iter().enumerate() {
            let PollHandle::Fd(fd) = handle else {
                continue;
            };
            let interest = match (wanted.read, wanted.write) {
                (true, true) => Interest::READABLE | Interest::WRITABLE,
                (true, false) => Interest::READABLE,
                (false, true) => Interest::WRITABLE,
                (false, false) => continue,
            };
            poll.registry()
                .register(&mut SourceFd(fd), Token(index), interest)?;
        }
        let waker = std::sync::Arc::new(mio::Waker::new(poll.registry(), Self::WAKE)?);
        Ok(Self { poll, waker })
    }

    /// Waits until a descriptor may be ready or the waker is called.
    fn wait(mut self) -> io::Result<()> {
        let mut events = mio::Events::with_capacity(16);
        self.poll.poll(&mut events, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::endpoint::Endpoint;
    use crate::reactor::{Interest, Reactor};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::{Context, Wake, Waker};
    use std::time::{Duration, Instant};

    const READ: Readiness = Readiness {
        read: true,
        write: false,
    };

    /// The backends other than the reactor's a set can be made of on this OS.
    fn backends() -> Vec<IoBackend> {
        let mut backends = vec![IoBackend::Select];
        if cfg!(unix) {
            backends.push(IoBackend::Poll);
        }
        if cfg!(any(target_os = "linux", target_os = "android")) {
            backends.push(IoBackend::Epoll);
        }
        if cfg!(target_vendor = "apple") {
            backends.push(IoBackend::Kqueue);
        }
        backends
    }

    #[derive(Default)]
    struct Awoken(AtomicBool);

    impl Wake for Awoken {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// Polls `future` until it is ready, waiting for its waker up to five seconds.
    fn finish(future: &mut HostFuture<Vec<Readiness>>, what: &str) -> Vec<Readiness> {
        let awoken = Arc::new(Awoken::default());
        let waker = Waker::from(Arc::clone(&awoken));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            awoken.0.store(false, Ordering::SeqCst);
            if let Poll::Ready(result) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
                return result.unwrap_or_else(|e| panic!("{what}: {}", e.message));
            }
            while !awoken.0.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "{what}: the wait was not woken");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    // A set of another backend wakes the wait for a datagram without the reactor waiting at
    // all, and closing an idle socket ends a wait with all its directions.
    #[test]
    fn sets_wake_without_the_reactor() {
        for backend in backends() {
            let reactor = Reactor::new().unwrap();
            let socket = mio::net::UdpSocket::bind("127.0.0.1:0".parse().unwrap()).unwrap();
            let addr = socket.local_addr().unwrap();
            let endpoint = Endpoint::new(reactor.register(socket, Interest::READABLE).unwrap());
            let source = endpoint.poll_source();
            let mut sets = NativePollSets::new(reactor.io_backend());

            let mut idle = sets.wait(backend, vec![(Rc::clone(&source), READ)], false);
            assert_eq!(finish(&mut idle, "idle"), [Readiness::NONE], "{backend:?}");

            let mut waiting = sets.wait(backend, vec![(Rc::clone(&source), READ)], true);
            let cx = &mut Context::from_waker(Waker::noop());
            assert!(waiting.as_mut().poll(cx).is_pending(), "{backend:?}");
            endpoint
                .with_source(|socket| socket.send_to(b"x", addr))
                .unwrap();
            assert_eq!(finish(&mut waiting, "datagram"), [READ], "{backend:?}");

            let idle = mio::net::UdpSocket::bind("127.0.0.1:0".parse().unwrap()).unwrap();
            let idle = Endpoint::new(reactor.register(idle, Interest::READABLE).unwrap());
            let mut closing = sets.wait(backend, vec![(idle.poll_source(), READ)], true);
            assert!(closing.as_mut().poll(cx).is_pending(), "{backend:?}");
            drop(idle);
            assert_eq!(finish(&mut closing, "closed"), [READ], "{backend:?}");
        }
    }

    // A wait leaves no waker with its sources once it ends: a source that many tasks wait on
    // in turn does not gather them for as long as it lives.
    #[test]
    fn finished_waits_take_back_their_closing_wakers() {
        for backend in backends() {
            let reactor = Reactor::new().unwrap();
            let socket = mio::net::UdpSocket::bind("127.0.0.1:0".parse().unwrap()).unwrap();
            let addr = socket.local_addr().unwrap();
            let endpoint = Endpoint::new(reactor.register(socket, Interest::READABLE).unwrap());
            let mut sets = NativePollSets::new(reactor.io_backend());

            let mut waiting = sets.wait(backend, vec![(endpoint.poll_source(), READ)], true);
            let cx = &mut Context::from_waker(Waker::noop());
            assert!(waiting.as_mut().poll(cx).is_pending(), "{backend:?}");
            assert_eq!(endpoint.closing_watchers(), 1, "{backend:?}");
            endpoint
                .with_source(|socket| socket.send_to(b"x", addr))
                .unwrap();
            assert_eq!(finish(&mut waiting, "datagram"), [READ], "{backend:?}");
            drop(waiting);
            assert_eq!(endpoint.closing_watchers(), 0, "{backend:?}");

            // An abandoned wait takes its waker back too.
            endpoint
                .with_source(|socket| socket.recv_from(&mut [0; 4]))
                .unwrap();
            let mut abandoned = sets.wait(backend, vec![(endpoint.poll_source(), READ)], true);
            assert!(abandoned.as_mut().poll(cx).is_pending(), "{backend:?}");
            drop(abandoned);
            assert_eq!(endpoint.closing_watchers(), 0, "{backend:?}");
        }
    }

    // A set's notifier ends its wait from another thread (what dropping a wait relies on).
    #[test]
    fn notifier_ends_a_set_wait() {
        for backend in backends() {
            let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let mut waiting =
                Waiting::start(backend, &[(handle_of_socket(&socket), READ)]).unwrap();
            let cx = &mut Context::from_waker(Waker::noop());
            assert!(
                Pin::new(&mut waiting.done).poll(cx).is_pending(),
                "{backend:?}"
            );
            (waiting.wake)();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Poll::Ready(result) = Pin::new(&mut waiting.done).poll(cx) {
                    result.unwrap_or_else(|e| panic!("{backend:?}: {e}"));
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "{backend:?}: the notifier did not end the wait"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[cfg(unix)]
    fn handle_of_socket(socket: &std::net::UdpSocket) -> PollHandle {
        use std::os::fd::AsRawFd;
        PollHandle::Fd(socket.as_raw_fd())
    }

    #[cfg(windows)]
    fn handle_of_socket(socket: &std::net::UdpSocket) -> PollHandle {
        use std::os::windows::io::AsRawSocket;
        PollHandle::Socket(socket.as_raw_socket())
    }

    // Backends of another OS are refused at creation, and select refuses what it cannot hold.
    #[test]
    fn checks_refuse_what_a_set_cannot_wait_on() {
        let sets = NativePollSets::new(IoBackend::Select);
        let other_os = if cfg!(windows) {
            IoBackend::Poll
        } else {
            IoBackend::Iocp
        };
        assert_eq!(
            sets.check_backend(other_os).unwrap_err().message,
            "is not available on this OS"
        );
        if cfg!(windows) {
            assert_eq!(
                sets.check_backend(IoBackend::Iocp).unwrap_err().message,
                "cannot wait on the handles of the runtime's (Select)"
            );
            let err = sets
                .check(IoBackend::Select, &[(PollHandle::WindowsHandle, READ)])
                .unwrap_err();
            assert_eq!(err.kind, puy_host::HostErrorKind::Unsupported);
            assert_eq!(err.message, "select on Windows supports only sockets");
        } else {
            #[cfg(unix)]
            {
                let fd = libc::FD_SETSIZE as i32;
                let entries = [(PollHandle::Fd(fd), READ)];
                assert_eq!(
                    sets.check(IoBackend::Select, &entries).unwrap_err().message,
                    format!("the handle number {fd} is too large for select")
                );
                assert!(sets.check(IoBackend::Poll, &entries).is_ok());
            }
        }
    }
}
