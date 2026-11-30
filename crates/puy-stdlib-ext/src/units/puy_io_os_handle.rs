//! `Puy.IO.OSHandle`: the unit of `TOSHandle`, which `Puy.IO` names. The class lives in
//! `puy-ext` (`puy_ext::OsHandle`) so that an extension receives it without depending on the
//! standard library (`docs/design/net.md` 10).

pub mod native {
    pub use puy_ext::os_handle::native::*;
}

use std::rc::Rc;

use puy_ext::{HostError, OsHandle, OsHandleSource, OwnedOsHandle, PasError};

/// The handle that `what` (`the TCP stream`) lends (`OSHandle`), or
/// `ENotSupportedException` where this host has none.
pub fn lend(source: Option<Rc<dyn OsHandleSource>>, what: &str) -> Result<OsHandle, PasError> {
    source.map(OsHandle::lent).ok_or_else(|| no_handle(what))
}

/// The handle that `what` hands over (`DetachOSHandle`) by `take`: `EInvalidOperation` while an
/// extension borrows it, and `ENotSupportedException` where this host cannot hand it over.
/// The caller closes its object after a success. This is the one place that refuses a pinned
/// handle (`docs/spec/stdlib/Puy.IO/README.md` 4): `take` is called only when no pin lives.
pub fn detach(
    source: Option<Rc<dyn OsHandleSource>>,
    take: impl FnOnce() -> Result<OwnedOsHandle, HostError>,
    what: &str,
) -> Result<OsHandle, PasError> {
    let source = source.ok_or_else(|| no_handle(what))?;
    if source.is_pinned() {
        return Err(PasError::invalid_operation(format!(
            "the OS handle of {what} is borrowed by an extension"
        )));
    }
    let handle = take().map_err(|err| {
        let message = if err.kind == puy_ext::HostErrorKind::Unsupported {
            format!("{what} cannot hand its OS handle over on this host")
        } else {
            format!("cannot detach the OS handle of {what}: {}", err.fixed_text())
        };
        PasError::host(&err, message)
    })?;
    Ok(OsHandle::detached(handle))
}

fn no_handle(what: &str) -> PasError {
    let err = HostError::unsupported(format!("{what} has no OS handle on this host"));
    PasError::host(&err, err.message.clone())
}
