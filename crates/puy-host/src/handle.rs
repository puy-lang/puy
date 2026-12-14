//! OS handles that a host lends or hands over to a Rust extension (`docs/design/net.md` 10).
//!
//! A stream, a listener or a socket of the host can lend its handle ([`OsHandleSource`]: the
//! handle stays the host's, and a [`OsHandlePin`] keeps it open while the extension uses it) or
//! hand it over ([`OwnedOsHandle`]: the host forgets it). wasm32 targets have no OS handles; the
//! types exist there without values, so that the traits are the same on every target.

use std::any::Any;
#[cfg(not(any(unix, windows)))]
use std::marker::PhantomData;

#[cfg(unix)]
use std::os::fd::{AsFd, BorrowedFd, OwnedFd, RawFd};
#[cfg(windows)]
use std::os::windows::io::{
    BorrowedHandle, BorrowedSocket, OwnedHandle, OwnedSocket, RawHandle, RawSocket,
};

/// An OS handle by its number, as the host lends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawOsHandle {
    /// A Unix file descriptor.
    #[cfg(unix)]
    Fd(RawFd),
    /// A Windows socket.
    #[cfg(windows)]
    Socket(RawSocket),
    /// A Windows handle that is not a socket (a pipe).
    #[cfg(windows)]
    Handle(RawHandle),
}

/// An OS handle lent for the lifetime `'a`.
#[derive(Clone, Copy, Debug)]
pub enum BorrowedOsHandle<'a> {
    /// A Unix file descriptor.
    #[cfg(unix)]
    Fd(BorrowedFd<'a>),
    /// A Windows socket.
    #[cfg(windows)]
    Socket(BorrowedSocket<'a>),
    /// A Windows handle that is not a socket (a pipe).
    #[cfg(windows)]
    Handle(BorrowedHandle<'a>),
    /// No value: wasm32 targets have no OS handles.
    #[cfg(not(any(unix, windows)))]
    #[doc(hidden)]
    None(PhantomData<&'a ()>, std::convert::Infallible),
}

impl BorrowedOsHandle<'_> {
    /// A new handle to the same OS object (`dup`, or a duplicate of the Windows handle or
    /// socket), which the caller owns. It is not inherited by children.
    pub fn try_clone_to_owned(&self) -> std::io::Result<OwnedOsHandle> {
        match *self {
            #[cfg(unix)]
            Self::Fd(fd) => fd.try_clone_to_owned().map(OwnedOsHandle::Fd),
            #[cfg(windows)]
            Self::Socket(socket) => socket.try_clone_to_owned().map(OwnedOsHandle::Socket),
            #[cfg(windows)]
            Self::Handle(handle) => handle.try_clone_to_owned().map(OwnedOsHandle::Handle),
            #[cfg(not(any(unix, windows)))]
            Self::None(_, never) => match never {},
        }
    }
}

/// An OS handle handed over: dropping it closes it.
#[derive(Debug)]
pub enum OwnedOsHandle {
    /// A Unix file descriptor.
    #[cfg(unix)]
    Fd(OwnedFd),
    /// A Windows socket.
    #[cfg(windows)]
    Socket(OwnedSocket),
    /// A Windows handle that is not a socket (a pipe).
    #[cfg(windows)]
    Handle(OwnedHandle),
}

impl OwnedOsHandle {
    /// The handle, lent for as long as `self` is borrowed.
    pub fn as_borrowed(&self) -> BorrowedOsHandle<'_> {
        match *self {
            #[cfg(unix)]
            Self::Fd(ref fd) => BorrowedOsHandle::Fd(fd.as_fd()),
            #[cfg(windows)]
            Self::Socket(ref socket) => {
                use std::os::windows::io::AsSocket;
                BorrowedOsHandle::Socket(socket.as_socket())
            }
            #[cfg(windows)]
            Self::Handle(ref handle) => {
                use std::os::windows::io::AsHandle;
                BorrowedOsHandle::Handle(handle.as_handle())
            }
        }
    }
}

/// Keeps a lent OS handle open: while a pin lives, closing the host's stream deregisters it
/// but leaves the OS handle open until the last pin is dropped, and the stream refuses to hand
/// the handle over.
pub struct OsHandlePin {
    raw: RawOsHandle,
    _keep: Box<dyn Any>,
}

impl OsHandlePin {
    /// A pin of `raw`, kept open by `keep` until it is dropped.
    ///
    /// # Safety
    ///
    /// `raw` must be an open handle, and stay open (not be closed or handed over) until `keep`
    /// is dropped.
    pub unsafe fn new(raw: RawOsHandle, keep: Box<dyn Any>) -> OsHandlePin {
        OsHandlePin { raw, _keep: keep }
    }

    /// The handle, lent for as long as the pin is borrowed.
    pub fn get(&self) -> BorrowedOsHandle<'_> {
        // SAFETY (each arm): the creator of the pin promised that the handle stays open while
        // `_keep` lives, which is at least as long as `self` is borrowed.
        match self.raw {
            #[cfg(unix)]
            RawOsHandle::Fd(fd) => BorrowedOsHandle::Fd(unsafe { BorrowedFd::borrow_raw(fd) }),
            #[cfg(windows)]
            RawOsHandle::Socket(socket) => {
                BorrowedOsHandle::Socket(unsafe { BorrowedSocket::borrow_raw(socket) })
            }
            #[cfg(windows)]
            RawOsHandle::Handle(handle) => {
                BorrowedOsHandle::Handle(unsafe { BorrowedHandle::borrow_raw(handle) })
            }
        }
    }
}

impl std::fmt::Debug for OsHandlePin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OsHandlePin")
            .field("raw", &self.raw)
            .finish()
    }
}

/// The handle of a stream, a listener or a socket of the host, lent to an extension
/// (`docs/design/net.md` 10). It refers to the handle without keeping it open.
pub trait OsHandleSource {
    /// Whether the handle is closed (or handed over).
    fn is_closed(&self) -> bool;

    /// Whether a pin of the handle lives.
    fn is_pinned(&self) -> bool;

    /// A pin of the handle; `None` when the handle is closed.
    fn pin(&self) -> Option<OsHandlePin>;
}

/// The error of a handle that this host cannot lend or hand over.
pub(crate) fn os_handle_unsupported() -> crate::HostError {
    crate::HostError::unsupported("this host cannot hand its OS handle to an extension")
}
