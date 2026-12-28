//! A registered I/O object shared by the futures of its operations: pipe ends and sockets.
//!
//! Each direction serves one operation at a time, in the order the operations were first
//! polled. A write keeps its turn across partial writes so another write cannot split its
//! bytes. Dropping the endpoint deregisters and closes the object, even while futures of its
//! operations are alive; those futures then fail with "the stream is closed".
//!
//! An extension can borrow the OS handle (a pin keeps it open: closing the endpoint then
//! deregisters the object and parks it until the last pin goes) or take it (the object leaves
//! the reactor open and the endpoint is closed). `docs/design/net.md` 10.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::poll_fn;
use std::io::{self, Read, Write};
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker, ready};

use puy_host::{
    HostError, HostFuture, OsHandlePin, OsHandleSource, OwnedOsHandle, PollHandle, PollSource,
    Readiness,
};

use crate::reactor::{Detach, raw_os_handle};
use crate::{Interest, Registration, Source};

type Ticket = Rc<RefCell<Option<Waker>>>;

pub(crate) struct Endpoint<S: Source> {
    shared: Rc<Shared<S>>,
}

struct Shared<S: Source> {
    registration: RefCell<Option<Registration<S>>>,
    read: RefCell<VecDeque<Ticket>>,
    write: RefCell<VecDeque<Ticket>>,
    /// The pins of the OS handle that an extension holds.
    pins: Cell<usize>,
    /// The object of an endpoint closed while pinned: open until the last pin goes.
    parked: RefCell<Option<S>>,
}

impl<S: Source> Shared<S> {
    fn queue(&self, interest: Interest) -> &RefCell<VecDeque<Ticket>> {
        if interest.is_readable() {
            &self.read
        } else {
            &self.write
        }
    }
}

impl<S: Source> Endpoint<S> {
    pub(crate) fn new(registration: Registration<S>) -> Self {
        Self {
            shared: Rc::new(Shared {
                registration: RefCell::new(Some(registration)),
                read: RefCell::default(),
                write: RefCell::default(),
                pins: Cell::new(0),
                parked: RefCell::new(None),
            }),
        }
    }

    /// Whether dropping the endpoint closes the OS handle now: it was neither taken nor is it
    /// pinned (a pinned handle stays open until the last pin goes).
    pub(crate) fn closes_on_drop(&self) -> bool {
        self.shared.registration.borrow().is_some() && self.shared.pins.get() == 0
    }

    /// Runs `f` on the registered object, or fails if the endpoint is closed.
    pub(crate) fn with_source<T>(
        &self,
        f: impl FnOnce(&S) -> io::Result<T>,
    ) -> Result<T, HostError> {
        // An operation on the source (shutting a direction down, for one) is I/O too
        crate::pool::stir();
        let registration = self.shared.registration.borrow();
        let registration = registration
            .as_ref()
            .ok_or_else(|| HostError::other("the stream is closed"))?;
        f(registration.source()).map_err(|err| HostError::from_io(&err))
    }

    /// An operation in one direction (`Interest::READABLE` or `Interest::WRITABLE`). `poll` runs
    /// only during the operation's turn, and is dropped, with what it holds, before the operation
    /// is ready.
    pub(crate) fn operation<T: 'static>(
        &self,
        interest: Interest,
        poll: impl FnMut(&mut Registration<S>, &mut Context<'_>) -> Poll<Result<T, HostError>> + 'static,
    ) -> HostFuture<T>
    where
        S: 'static,
    {
        let operation = Operation {
            shared: Rc::clone(&self.shared),
            interest,
            ticket: Rc::default(),
        };
        // Starting and ending an operation is I/O of the isolate, which may end a wait of
        // another of its tasks soon (`Waiter::last_io_while_waiting`)
        crate::pool::stir();
        let mut poll = Some(poll);
        Box::pin(poll_fn(move |cx| {
            let result = {
                let mut registration = operation.shared.registration.borrow_mut();
                let Some(registration) = registration.as_mut() else {
                    poll = None;
                    return Poll::Ready(Err(HostError::other("the stream is closed")));
                };
                ready!(operation.poll_turn(cx));
                let poll = poll.as_mut().expect("a future is not polled once ready");
                poll(registration, cx)
            };
            if result.is_ready() {
                poll = None;
                crate::pool::stir();
                operation.leave();
            }
            result
        }))
    }
}

impl<S: Source> Endpoint<S> {
    /// The number of wakers kept for the closing of the registration.
    #[cfg(test)]
    pub(crate) fn closing_watchers(&self) -> usize {
        let registration = self.shared.registration.borrow();
        registration
            .as_ref()
            .expect("the endpoint is open")
            .closing_watchers()
    }
}

impl<S: Source + 'static> Endpoint<S> {
    /// What `TPoll` waits on: the readiness of the registration, without keeping it open.
    pub(crate) fn poll_source(&self) -> Rc<dyn PollSource> {
        Rc::new(Watch(Rc::downgrade(&self.shared)))
    }
}

/// The poll source of an endpoint.
struct Watch<S: Source>(Weak<Shared<S>>);

impl<S: Source> PollSource for Watch<S> {
    fn is_closed(&self) -> bool {
        self.0
            .upgrade()
            .is_none_or(|shared| shared.registration.borrow().is_none())
    }

    fn poll_ready(&self, cx: &mut Context<'_>, wanted: Readiness) -> Poll<Readiness> {
        let Some(shared) = self.0.upgrade() else {
            return Poll::Ready(wanted);
        };
        // Operations borrow the registration only while they are polled, never across a poll
        // of another future.
        let mut registration = shared.registration.borrow_mut();
        match registration.as_mut() {
            Some(registration) => registration.poll_readiness(cx, wanted),
            None => Poll::Ready(wanted),
        }
    }

    fn poll_handle(&self) -> Option<PollHandle> {
        let shared = self.0.upgrade()?;
        let registration = shared.registration.borrow();
        registration.as_ref()?.poll_handle()
    }

    fn poll_closed(&self, cx: &mut Context<'_>) -> Poll<()> {
        let Some(shared) = self.0.upgrade() else {
            return Poll::Ready(());
        };
        match shared.registration.borrow().as_ref() {
            Some(registration) => {
                registration.watch_closing(cx.waker());
                Poll::Pending
            }
            None => Poll::Ready(()),
        }
    }

    fn forget_closed(&self, waker: &Waker) {
        if let Some(shared) = self.0.upgrade()
            && let Some(registration) = shared.registration.borrow().as_ref()
        {
            registration.unwatch_closing(waker);
        }
    }
}

impl<S: Source + 'static> Endpoint<S> {
    /// The OS handle, to lend to an extension: it refers to the endpoint without keeping it
    /// open.
    pub(crate) fn os_handle(&self) -> Rc<dyn OsHandleSource> {
        Rc::new(Lend(Rc::downgrade(&self.shared)))
    }
}

impl<S: Detach> Endpoint<S> {
    /// Hands the OS handle over: the object leaves the reactor open and the endpoint is closed.
    /// The caller checks the pins first (`puy_host::OsHandleSource::is_pinned`); refusing here
    /// only keeps a pinned handle from being given away by a caller that did not.
    pub(crate) fn take_os_handle(&self) -> Result<OwnedOsHandle, HostError> {
        if self.shared.pins.get() > 0 {
            return Err(HostError::other(
                "the OS handle is borrowed by an extension",
            ));
        }
        let registration = self.shared.registration.borrow_mut().take();
        let registration = registration.ok_or_else(|| HostError::other("the stream is closed"))?;
        let source = registration.into_source();
        self.shared.wake_operations();
        Ok(source.into_os_handle())
    }
}

impl<S: Source> Shared<S> {
    /// Wakes the operations of a closed endpoint, which then fail.
    fn wake_operations(&self) {
        for queue in [&self.read, &self.write] {
            let queue = queue.take();
            for ticket in queue {
                wake_ticket(&ticket);
            }
        }
    }
}

/// The OS handle of an endpoint, lent to an extension.
struct Lend<S: Source>(Weak<Shared<S>>);

impl<S: Source + 'static> OsHandleSource for Lend<S> {
    fn is_closed(&self) -> bool {
        self.0
            .upgrade()
            .is_none_or(|shared| shared.registration.borrow().is_none())
    }

    fn is_pinned(&self) -> bool {
        self.0.upgrade().is_some_and(|shared| shared.pins.get() > 0)
    }

    fn pin(&self) -> Option<OsHandlePin> {
        let shared = self.0.upgrade()?;
        let raw = {
            let registration = shared.registration.borrow();
            raw_os_handle(registration.as_ref()?.source())?
        };
        shared.pins.set(shared.pins.get() + 1);
        // SAFETY: the handle is open, and while the guard lives the endpoint neither closes it
        // (`Drop` parks the object) nor hands it over (`take_os_handle` refuses).
        Some(unsafe { OsHandlePin::new(raw, Box::new(PinGuard(shared))) })
    }
}

/// Holds a pin of an endpoint's OS handle.
struct PinGuard<S: Source>(Rc<Shared<S>>);

impl<S: Source> Drop for PinGuard<S> {
    fn drop(&mut self) {
        let pins = self.0.pins.get() - 1;
        self.0.pins.set(pins);
        if pins == 0 {
            drop(self.0.parked.borrow_mut().take());
        }
    }
}

impl<S: Source> Drop for Endpoint<S> {
    fn drop(&mut self) {
        let registration = self.shared.registration.borrow_mut().take();
        if let Some(registration) = registration
            && self.shared.pins.get() > 0
        {
            *self.shared.parked.borrow_mut() = Some(registration.into_source());
        }
        self.shared.wake_operations();
    }
}

struct Operation<S: Source> {
    shared: Rc<Shared<S>>,
    interest: Interest,
    ticket: Ticket,
}

impl<S: Source> Operation<S> {
    fn poll_turn(&self, cx: &Context<'_>) -> Poll<()> {
        let queue = self.shared.queue(self.interest);
        let mut waker = self.ticket.borrow_mut();
        if waker.is_none() {
            queue.borrow_mut().push_back(Rc::clone(&self.ticket));
        }
        *waker = Some(cx.waker().clone());
        if queue
            .borrow()
            .front()
            .is_some_and(|first| Rc::ptr_eq(first, &self.ticket))
        {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }

    fn leave(&self) {
        if self.ticket.borrow_mut().take().is_none() {
            return;
        }
        let mut queue = self.shared.queue(self.interest).borrow_mut();
        let Some(index) = queue
            .iter()
            .position(|ticket| Rc::ptr_eq(ticket, &self.ticket))
        else {
            return;
        };
        queue.remove(index);
        if index == 0 {
            let next = queue.front().cloned();
            drop(queue);
            if let Some(registration) = self.shared.registration.borrow().as_ref() {
                registration.clear_waiter(self.interest);
            }
            if let Some(next) = next {
                wake_ticket(&next);
            }
        }
    }
}

impl<S: Source> Drop for Operation<S> {
    fn drop(&mut self) {
        self.leave();
    }
}

fn wake_ticket(ticket: &Ticket) {
    let waker = ticket.borrow().clone();
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Forgets the readiness an operation found stale and waits for the next event.
pub(crate) fn wait_after_block<S: Source>(
    registration: &Registration<S>,
    cx: &Context<'_>,
    interest: Interest,
) -> Poll<()> {
    registration.clear_ready(interest);
    registration.poll_ready(cx, interest)
}

/// Reads at most `max` bytes from a stream-like object. An empty result means the end.
pub(crate) fn read<S: Source + 'static>(endpoint: &Endpoint<S>, max: usize) -> HostFuture<Vec<u8>>
where
    for<'a> &'a S: Read,
{
    // A stream read can return a prefix. Bound the temporary buffer independently of the size
    // of the Pascal buffer.
    let mut buffer = vec![0; max.min(64 * 1024)];
    endpoint.operation(Interest::READABLE, move |registration, cx| {
        loop {
            match registration.source().read(&mut buffer) {
                Ok(n) => {
                    buffer.truncate(n);
                    return Poll::Ready(Ok(std::mem::take(&mut buffer)));
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    ready!(wait_after_block(registration, cx, Interest::READABLE));
                }
                Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
            }
        }
    })
}

/// Writes all of `bytes`, copied or shared, to a socket.
pub(crate) fn write_all<S: Source + 'static>(
    endpoint: &Endpoint<S>,
    bytes: impl Deref<Target = [u8]> + 'static,
) -> HostFuture<()>
where
    for<'a> &'a S: Write,
{
    let mut offset = 0;
    endpoint.operation(Interest::WRITABLE, move |registration, cx| {
        while offset < bytes.len() {
            match registration.source().write(&bytes[offset..]) {
                Ok(0) => {
                    let err = io::Error::from(io::ErrorKind::WriteZero);
                    return Poll::Ready(Err(HostError::from_io(&err)));
                }
                Ok(count) => offset += count,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    ready!(wait_after_block(registration, cx, Interest::WRITABLE));
                }
                Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
            }
        }
        Poll::Ready(Ok(()))
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::File;
    use std::io::{ErrorKind, Read, Write};

    use mio::unix::pipe::{self, Receiver};
    use puy_host::BorrowedOsHandle;

    use super::*;
    use crate::Reactor;

    /// A pipe whose writing end is an endpoint of `reactor`.
    fn pipe_endpoint(reactor: &Rc<Reactor>) -> (Endpoint<pipe::Sender>, Receiver) {
        let (sender, receiver) = pipe::new().unwrap();
        let endpoint = Endpoint::new(reactor.register(sender, Interest::WRITABLE).unwrap());
        (endpoint, receiver)
    }

    /// What the reading end has now: the bytes, or `None` at the end of the stream.
    fn available(receiver: &mut Receiver) -> Option<Vec<u8>> {
        let mut buffer = [0; 64];
        match receiver.read(&mut buffer) {
            Ok(0) => None,
            Ok(n) => Some(buffer[..n].to_vec()),
            Err(err) if err.kind() == ErrorKind::WouldBlock => Some(Vec::new()),
            Err(err) => panic!("{err}"),
        }
    }

    /// Waits until the reading end reaches the end of the stream and returns what it then reads
    /// (`None` there). A child of another test, between fork and exec, holds a copy of every
    /// descriptor of the process until exec closes it (they are close-on-exec), so the end can
    /// come some time after the last copy in this test closes. Gives up after ten seconds.
    fn at_end(receiver: &mut Receiver) -> Option<Vec<u8>> {
        let mut poll_fd = libc::pollfd {
            fd: std::os::fd::AsRawFd::as_raw_fd(receiver),
            events: libc::POLLIN,
            revents: 0,
        };
        loop {
            // SAFETY: poll on one pollfd that lives across the call.
            match unsafe { libc::poll(&mut poll_fd, 1, 10_000) } {
                0 => panic!("the reading end does not reach the end of the stream"),
                -1 if std::io::Error::last_os_error().kind() == ErrorKind::Interrupted => {}
                -1 => panic!("{}", std::io::Error::last_os_error()),
                _ => return available(receiver),
            }
        }
    }

    // Closing an endpoint while an extension holds a pin of its handle deregisters it but
    // leaves the OS handle open until the pin goes (`docs/design/net.md` 10).
    #[test]
    fn pin_keeps_the_handle_open_past_close() {
        let reactor = Reactor::new().unwrap();
        let (endpoint, mut receiver) = pipe_endpoint(&reactor);
        let lent = endpoint.os_handle();
        let pin = lent.pin().expect("an open endpoint lends its handle");
        assert!(lent.is_pinned());
        drop(endpoint);
        assert!(lent.is_closed());
        assert!(lent.pin().is_none(), "a closed endpoint lends nothing");

        let BorrowedOsHandle::Fd(fd) = pin.get();
        File::from(fd.try_clone_to_owned().unwrap())
            .write_all(b"held")
            .unwrap();
        assert_eq!(available(&mut receiver), Some(b"held".to_vec()));
        drop(pin);
        assert_eq!(at_end(&mut receiver), None, "the last pin closes the pipe");
    }

    // Taking the handle is refused while it is pinned; afterwards the handle leaves the endpoint
    // open, and the endpoint is closed.
    #[test]
    fn take_waits_for_no_pin_and_closes_the_endpoint() {
        let reactor = Reactor::new().unwrap();
        let (endpoint, mut receiver) = pipe_endpoint(&reactor);
        let lent = endpoint.os_handle();
        let pin = lent.pin().unwrap();
        let refused = endpoint.take_os_handle().unwrap_err();
        assert_eq!(refused.message, "the OS handle is borrowed by an extension");
        drop(pin);

        let OwnedOsHandle::Fd(fd) = endpoint.take_os_handle().unwrap();
        assert!(lent.is_closed());
        let closed = endpoint.with_source(|_| Ok(())).unwrap_err();
        assert_eq!(closed.message, "the stream is closed");
        let again = endpoint.take_os_handle().unwrap_err();
        assert_eq!(again.message, "the stream is closed");
        drop(endpoint);

        let mut file = File::from(fd);
        file.write_all(b"taken").unwrap();
        assert_eq!(available(&mut receiver), Some(b"taken".to_vec()));
        drop(file);
        assert_eq!(at_end(&mut receiver), None);
    }
}
