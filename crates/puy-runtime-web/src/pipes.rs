//! The section `pipes` (M7-81): the ends of the anonymous pipes, and those handed to the children
//! of a run (`TPipe`, `TStdio.FromChild`, `TStdio.FromStream`; `docs/spec/web.md` 3.12,
//! `docs/design/web-processes.md` 6).
//!
//! A section of the runtime (`docs/spec/web.md` 2). An end is a stream in the glue's table of
//! values: one of a pipe inside the page (`puy_pipe_open`), or the parent's end of a standard
//! stream of a child. Handing it over gives a handle of the host with its number, and the section
//! `process` asks [`encode`] for its record in the request of the child, whose tags start at
//! [`TAG_FIRST`]; the glue's section of the same name takes the stream (`record`) and relays its
//! bytes.

use std::cell::{Cell, RefCell};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

use puy_host::{
    ByteStream, HostError, HostErrorKind, HostFuture, HostSet, OsHandleSource, OwnedOsHandle,
    PipeEnds, ready,
};

use crate::sockets::GlueStream;
use crate::value::JsValue;

/// The first tag of the section's records in the request of a child (32 to 47): the end of a pipe
/// that is a standard stream of the child ([`encode`]).
#[cfg_attr(any(unix, windows), allow(dead_code))]
pub(crate) const TAG_FIRST: u8 = 32;

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut HostSet) {
    let _ = host;
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The two ends of a new pipe (`TPipe.Create`).
pub(crate) fn open() -> PipeEnds {
    let mut numbers = [0u32; 2];
    // SAFETY: the glue writes two numbers of 4 bytes at the pointer
    unsafe { crate::imports::puy_pipe_open(numbers.as_mut_ptr()) };
    let [reader, writer] = numbers
        .map(|number| Box::new(PipeEnd::new(JsValue::from_handle(number))) as Box<dyn ByteStream>);
    (reader, writer)
}

/// An end of a pipe: a stream of the glue whose reads and writes in progress end with it, so that
/// what a read has not given yet stays in the pipe for a child the end is handed to.
pub(crate) struct PipeEnd {
    /// `None` once it was handed over. Each pin of the handle has a clone.
    stream: Option<Rc<RefCell<GlueStream>>>,
    closed: Rc<Cell<bool>>,
    /// The reads and the writes that have not ended.
    calls: Rc<RefCell<Vec<Weak<dyn InProgress>>>>,
}

impl PipeEnd {
    /// The end that is the stream `value` of the glue's table.
    pub(crate) fn new(value: JsValue) -> PipeEnd {
        // A pipe has no addresses
        let none = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
        PipeEnd {
            stream: Some(Rc::new(RefCell::new(GlueStream::new(value, none, none)))),
            closed: Rc::default(),
            calls: Rc::default(),
        }
    }

    /// Starts a read or a write of the stream, which ends as `closed` when the end does.
    fn call<T: 'static>(
        &mut self,
        start: impl FnOnce(&mut GlueStream) -> HostFuture<T>,
    ) -> HostFuture<T> {
        let Some(stream) = &self.stream else {
            return ready(Err(closed()));
        };
        let call = Rc::new(Call {
            future: RefCell::new(Some(start(&mut stream.borrow_mut()))),
            waker: RefCell::default(),
        });
        let mut calls = self.calls.borrow_mut();
        calls.retain(|call| call.strong_count() > 0);
        calls.push(Rc::downgrade(&call) as Weak<dyn InProgress>);
        Box::pin(std::future::poll_fn(move |cx| call.poll(cx)))
    }

    fn close(&mut self) {
        self.closed.set(true);
        let calls = self.calls.take();
        calls
            .iter()
            .filter_map(Weak::upgrade)
            .for_each(|c| c.give_up());
    }
}

fn closed() -> HostError {
    HostError::new(HostErrorKind::InvalidOperation, "the stream is closed")
}

/// A read or a write in progress.
struct Call<T> {
    /// `None` once it ended or was given up.
    future: RefCell<Option<HostFuture<T>>>,
    waker: RefCell<Option<Waker>>,
}

impl<T> Call<T> {
    fn poll(&self, cx: &mut Context<'_>) -> Poll<Result<T, HostError>> {
        let mut future = self.future.borrow_mut();
        let Some(running) = future.as_mut() else {
            return Poll::Ready(Err(closed()));
        };
        let result = Pin::new(running).poll(cx);
        if result.is_ready() {
            *future = None;
        } else {
            self.waker.replace(Some(cx.waker().clone()));
        }
        result
    }
}

trait InProgress {
    /// Tells the glue, which keeps what a read would have given, and wakes the task that waits.
    fn give_up(&self);
    fn wake(&self);
}

impl<T> InProgress for Call<T> {
    fn give_up(&self) {
        drop(self.future.take());
        self.wake();
    }

    fn wake(&self) {
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

impl ByteStream for PipeEnd {
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        #[cfg(any(unix, windows))]
        // Only the unit tests run there, where the host has no handles of its own
        return None;
        #[cfg(not(any(unix, windows)))]
        self.stream
            .as_ref()
            .map(|stream| handle::source_of(stream, &self.closed))
    }

    #[cfg(not(any(unix, windows)))]
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        let stream = self.stream.take().ok_or_else(closed)?;
        match Rc::try_unwrap(stream) {
            Ok(stream) => {
                self.close();
                Ok(handle::hand_over(stream.into_inner()))
            }
            // Borrowed by an extension, which the caller refuses first
            Err(stream) => {
                self.stream = Some(stream);
                Err(HostError::new(
                    HostErrorKind::InvalidOperation,
                    "the handle is borrowed",
                ))
            }
        }
    }

    /// Of several reads that wait, one gets the next piece of the glue, and the others what that
    /// one left.
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        // Not a clone, which would be a pin
        let stream = self.stream.as_ref().map(Rc::downgrade);
        let calls = Rc::clone(&self.calls);
        let mut read = self.call(|stream| stream.read(max));
        Box::pin(std::future::poll_fn(move |cx| {
            let mut result = read.as_mut().poll(cx);
            let Some(stream) = stream.as_ref().and_then(Weak::upgrade) else {
                return result;
            };
            let stream = stream.borrow();
            if result.is_pending()
                && let Some(bytes) = stream.unread(max)
            {
                result = Poll::Ready(Ok(bytes));
            }
            if result.is_ready() && stream.has_unread() {
                let waiting: Vec<_> = calls.borrow().iter().filter_map(Weak::upgrade).collect();
                waiting.iter().for_each(|call| call.wake());
            }
            result
        }))
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        self.call(|stream| stream.write(bytes))
    }
}

impl Drop for PipeEnd {
    fn drop(&mut self) {
        self.close();
    }
}

/// Appends the record of the pipe end `handle`, handed to a child as its standard stream `index`
/// (0 to 2): the index in a byte, the number of the stream (4 bytes, little-endian), and what the
/// parent took from the glue and has not read.
pub(crate) fn encode(
    index: usize,
    handle: &OwnedOsHandle,
    out: &mut Vec<u8>,
) -> Result<(), HostError> {
    #[cfg(any(unix, windows))]
    let taken = {
        // Only the unit tests run there
        let _ = (index, handle, out);
        None::<()>
    };
    #[cfg(not(any(unix, windows)))]
    let taken = handle::taken(handle).map(|(number, unread)| {
        let mut record = vec![index as u8];
        record.extend(number.to_le_bytes());
        record.extend(unread);
        crate::config::write_record(out, TAG_FIRST, &record);
    });
    taken.ok_or_else(|| HostError::unsupported("the handle is not that of a pipe"))
}

/// The handles of the ends: the numbers of their streams in the glue.
#[cfg(not(any(unix, windows)))]
mod handle {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::{Rc, Weak};

    use puy_host::{
        HostHandle, HostHandleOps, OsHandlePin, OsHandleSource, OwnedHostHandle, OwnedOsHandle,
        RawOsHandle,
    };

    use crate::sockets::GlueStream;

    static OPS: HostHandleOps = HostHandleOps { duplicate, close };

    thread_local! {
        /// The streams handed over, until their handles are closed.
        static HANDED: RefCell<HashMap<u32, GlueStream>> = RefCell::default();
    }

    /// Each end has one holder: a pipe of the glue has one reader and one writer.
    fn duplicate(_number: u32) -> std::io::Result<u32> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    /// Closes the stream, unless the glue has taken it for a child.
    fn close(number: u32) {
        let stream = HANDED.with_borrow_mut(|handed| handed.remove(&number));
        drop(stream);
    }

    pub(super) fn hand_over(stream: GlueStream) -> OwnedOsHandle {
        let number = stream.number();
        HANDED.with_borrow_mut(|handed| handed.insert(number, stream));
        OwnedOsHandle::Host(OwnedHostHandle::new(HostHandle { number, ops: &OPS }))
    }

    /// The number of the stream handed over as `handle`, and what was read from the glue and not
    /// by the program; `None` for another handle of the host.
    pub(super) fn taken(handle: &OwnedOsHandle) -> Option<(u32, Vec<u8>)> {
        let OwnedOsHandle::Host(handle) = handle;
        let HostHandle { number, ops } = handle.get();
        if !std::ptr::eq(ops, &OPS) {
            return None;
        }
        HANDED.with_borrow(|handed| handed.get(&number).map(|s| (number, s.take_unread())))
    }

    struct Source {
        number: u32,
        stream: Weak<RefCell<GlueStream>>,
        closed: Rc<Cell<bool>>,
    }

    /// The handle that the end with `stream` lends, until `closed` is set.
    pub(super) fn source_of(
        stream: &Rc<RefCell<GlueStream>>,
        closed: &Rc<Cell<bool>>,
    ) -> Rc<dyn OsHandleSource> {
        Rc::new(Source {
            number: stream.borrow().number(),
            stream: Rc::downgrade(stream),
            closed: Rc::clone(closed),
        })
    }

    impl OsHandleSource for Source {
        fn is_closed(&self) -> bool {
            self.closed.get()
        }

        fn is_pinned(&self) -> bool {
            // Those of every source of the end
            Weak::strong_count(&self.stream) > 1
        }

        fn pin(&self) -> Option<OsHandlePin> {
            if self.is_closed() {
                return None;
            }
            let raw = RawOsHandle::Host(HostHandle {
                number: self.number,
                ops: &OPS,
            });
            let keep = Box::new(self.stream.upgrade()?);
            // SAFETY: the stream of the glue closes when the last clone of `keep` is dropped
            Some(unsafe { OsHandlePin::new(raw, keep) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::RELEASED;

    fn poll<T>(call: &mut HostFuture<T>) -> Poll<Result<T, HostError>> {
        call.as_mut().poll(&mut Context::from_waker(Waker::noop()))
    }

    // Closing an end ends the read of another task that waits, and releases the stream at once
    // instead of when that task runs.
    #[test]
    fn closing_an_end_ends_its_reads() {
        let mut end = PipeEnd::new(JsValue::from_handle(5));
        let mut read = end.read(10);
        assert!(poll(&mut read).is_pending());
        drop(end);
        assert_eq!(RELEASED.with_borrow(Vec::clone), [5]);
        let Poll::Ready(Err(e)) = poll(&mut read) else {
            panic!("the read still waits");
        };
        assert_eq!(e.message, "the stream is closed");
    }
}
