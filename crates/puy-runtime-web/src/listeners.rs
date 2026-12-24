//! The section `listeners` (M7-80): the listeners and the names of pipes the processes of a tree
//! share, and the listeners a parent passes to its children (`docs/design/web-processes.md` 5).
//!
//! A section of the runtime (`docs/spec/web.md` 2). Nothing is shared yet: no listener has a
//! handle to pass. The section `process` asks [`encode`] for the records of the listeners of a
//! child, whose tags start at [`TAG_FIRST`]; the glue's section of the same name reads them
//! (`record`).

use std::sync::Arc;

use puy_host::{HostError, HostSet, OwnedOsHandle};

/// The first tag of the section's records in the request of a child (16 to 31).
#[allow(dead_code)]
pub(crate) const TAG_FIRST: u8 = 16;

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut HostSet) {
    let _ = host;
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// Appends the records of the listeners passed to a child (`TCommand.PassListener`).
pub(crate) fn encode(listeners: &[Arc<OwnedOsHandle>], out: &mut Vec<u8>) -> Result<(), HostError> {
    let _ = out;
    if listeners.is_empty() {
        return Ok(());
    }
    Err(HostError::unsupported(
        "passing a listener is not available in the browser",
    ))
}
