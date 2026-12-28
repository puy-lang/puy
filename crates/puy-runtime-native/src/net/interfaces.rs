//! The network interfaces of the machine (`TNetworkInterface.All`).

use std::io;

use puy_host::NetworkInterface;

#[cfg_attr(unix, path = "interfaces/unix.rs")]
#[cfg_attr(windows, path = "interfaces/windows.rs")]
mod platform;

/// The interfaces in the order of their indexes.
pub(super) fn list() -> io::Result<Vec<NetworkInterface>> {
    let mut interfaces = platform::list()?;
    interfaces.sort_by_key(|interface| interface.index);
    Ok(interfaces)
}
