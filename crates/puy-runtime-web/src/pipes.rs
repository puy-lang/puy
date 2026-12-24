//! The section `pipes` (M7-81): the pipes between the children of a run (`TPipe`,
//! `TStdio.FromChild`, `TStdio.FromStream`; `docs/design/web-processes.md` 6).
//!
//! A section of the runtime (`docs/spec/web.md` 2). There are no such pipes yet. The section
//! `process` asks [`encode`] for the record of a stream handed to a child, whose tags start at
//! [`TAG_FIRST`]; the glue's section of the same name reads it (`record`).

use puy_host::{HostError, HostSet, OwnedOsHandle, PipeEnds};

/// The first tag of the section's records in the request of a child (32 to 47).
#[allow(dead_code)]
pub(crate) const TAG_FIRST: u8 = 32;

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut HostSet) {
    let _ = host;
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

fn unsupported() -> HostError {
    HostError::unsupported("a pipe between processes is not available in the browser")
}

/// The two ends of a new pipe (`TPipe.Create`).
pub(crate) fn open() -> Result<PipeEnds, HostError> {
    Err(unsupported())
}

/// Appends the record of the pipe end `handle`, handed to a child as its standard stream `index`
/// (0 to 2).
pub(crate) fn encode(
    index: usize,
    handle: &OwnedOsHandle,
    out: &mut Vec<u8>,
) -> Result<(), HostError> {
    let _ = (index, handle, out);
    Err(unsupported())
}
