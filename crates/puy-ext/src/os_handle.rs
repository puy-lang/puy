//! `TOSHandle`: the OS handle of a stream, a listener or a socket, lent to a Rust extension or
//! handed over to it (`docs/design/net.md` 10; `docs/spec/stdlib/Puy.IO/README.md`).
//!
//! The class is declared in the internal unit `Puy.IO.OSHandle`, which the standard library
//! registers; `Puy.IO` names it `TOSHandle`. An extension receives it as a class of another
//! extension (`docs/spec/extensions.md` 7.2):
//!
//! ```
//! #[puy_ext::pascal_module(unit = "Demo.Sockets")]
//! mod sockets {
//!     use puy_ext::prelude::*;
//!
//!     #[pascal_class(name = "TOSHandle", unit = "Puy.IO")]
//!     pub type OsHandle = puy_ext::OsHandle;
//!
//!     /// Whether the handle is still open.
//!     #[pascal_function]
//!     pub fn is_open(handle: PasObj<OsHandle>) -> Result<bool, PasError> {
//!         Ok(handle.borrow()?.raw().is_ok())
//!     }
//! }
//!
//! assert!(sockets::SOURCE.contains("uses\n  Puy.IO;"));
//! ```

#[crate::pascal_module(unit = "Puy.IO.OSHandle")]
pub mod native {
    use std::rc::Rc;

    use crate::prelude::*;
    use crate::{BorrowedOsHandle, OsHandlePin, OsHandleSource, OwnedOsHandle};

    /// The OS handle of a stream, a listener or a socket, for a Rust extension.
    #[pascal_class(name = "TOSHandle")]
    pub struct OsHandle {
        state: State,
    }

    enum State {
        /// Lent: the handle stays the stream's.
        Lent(Rc<dyn OsHandleSource>),
        /// Handed over: the handle until the extension takes it.
        Detached(Option<OwnedOsHandle>),
    }

    #[pascal_methods]
    impl OsHandle {
        /// Whether the handle can no longer be used: the stream that lent it is closed, or the
        /// extension took the handle that was handed over.
        #[pascal_function(getter = "Closed")]
        pub fn is_closed(&self) -> bool {
            match &self.state {
                State::Lent(source) => source.is_closed(),
                State::Detached(handle) => handle.is_none(),
            }
        }

        /// Whether the handle was handed over (`DetachOSHandle`) rather than lent (`OSHandle`).
        #[pascal_function(getter = "Detached")]
        pub fn is_detached(&self) -> bool {
            matches!(self.state, State::Detached(_))
        }
    }

    impl OsHandle {
        /// The handle a stream lends (`OSHandle`).
        pub fn lent(source: Rc<dyn OsHandleSource>) -> OsHandle {
            OsHandle {
                state: State::Lent(source),
            }
        }

        /// The handle a stream hands over (`DetachOSHandle`).
        pub fn detached(handle: OwnedOsHandle) -> OsHandle {
            OsHandle {
                state: State::Detached(Some(handle)),
            }
        }

        /// Borrows the handle, for options and queries: reading or writing through it bypasses
        /// the readiness the runtime keeps (take the handle to do I/O). While the returned
        /// value lives the handle stays open, even if Pascal closes the stream, and the stream
        /// refuses `DetachOSHandle`. `EInOutError` when the handle is closed (`Closed`).
        pub fn raw(&self) -> Result<OsHandleRef<'_>, PasError> {
            let held = match &self.state {
                State::Lent(source) => source.pin().map(Held::Pin),
                State::Detached(handle) => handle.as_ref().map(Held::Owned),
            };
            held.map(|held| OsHandleRef { held })
                .ok_or_else(|| PasError::in_out("the handle is closed", 0))
        }

        /// Takes the handle that was handed over, nonblocking and out of the runtime's reactor.
        /// `None` for a lent handle and once it was taken.
        pub fn take(&mut self) -> Option<OwnedOsHandle> {
            match &mut self.state {
                State::Lent(_) => None,
                State::Detached(handle) => handle.take(),
            }
        }
    }

    /// A borrowed OS handle ([`OsHandle::raw`]).
    pub struct OsHandleRef<'a> {
        held: Held<'a>,
    }

    enum Held<'a> {
        Pin(OsHandlePin),
        Owned(&'a OwnedOsHandle),
    }

    impl OsHandleRef<'_> {
        /// The handle.
        pub fn get(&self) -> BorrowedOsHandle<'_> {
            match &self.held {
                Held::Pin(pin) => pin.get(),
                Held::Owned(handle) => handle.as_borrowed(),
            }
        }
    }

    #[cfg(unix)]
    impl std::os::fd::AsFd for OsHandleRef<'_> {
        fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
            match self.get() {
                BorrowedOsHandle::Fd(fd) => fd,
            }
        }
    }
}

pub use native::{OsHandle, OsHandleRef};
