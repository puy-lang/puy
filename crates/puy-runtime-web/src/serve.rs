//! The section `serve` (M6-109): the receiver of the requests the page sends to the listeners of
//! the network inside the page with `run.network.fetch(port, request)` (`docs/design/wasm.md`
//! 4.13.4, `docs/spec/web.md` 3.7; [`receiver`]).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `serve` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! The receiver goes into the `HostSet` only when the run has the network inside the page (the
//! glue's `network.loopback`; `crate::sockets`): its queues are opened on the ports of the
//! virtual listeners.

pub mod receiver;

/// Adds the section's capabilities to the `HostSet` of an isolate: the receiver, if the run has
/// the network inside the page.
pub(crate) fn install(host: &mut puy_host::HostSet) {
    if crate::sockets::has_loopback() {
        host.extras
            .insert(puy_stdlib_ext::puy_net_http_server::HttpReceiver(Box::new(
                receiver::GlueReceiver,
            )));
    }
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}
