//! Service notifications over the systemd datagram protocol.

use std::borrow::Cow;
use std::io;
use std::mem::MaybeUninit;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};

pub(crate) fn notify(socket: &str, state: &str) -> io::Result<bool> {
    if state.is_empty() {
        return Ok(true);
    }

    let state = if state.split('\n').any(|line| line == "RELOADING=1") {
        Cow::Owned(format!("{state}\nMONOTONIC_USEC={}", monotonic_usec()?))
    } else {
        Cow::Borrowed(state)
    };
    let sender = UnixDatagram::unbound()?;
    // A full receive queue must not stall the isolate for a best-effort notification.
    sender.set_nonblocking(true)?;
    if let Some(name) = socket.strip_prefix('@') {
        let address = SocketAddr::from_abstract_name(name)?;
        sender.send_to_addr(state.as_bytes(), &address)?;
    } else {
        sender.send_to(state.as_bytes(), socket)?;
    }
    Ok(true)
}

fn monotonic_usec() -> io::Result<i128> {
    let mut time = MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: the pointer is writable and clock_gettime initializes it on success.
    let time = unsafe {
        if libc::clock_gettime(libc::CLOCK_MONOTONIC, time.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        time.assume_init()
    };
    Ok(i128::from(time.tv_sec) * 1_000_000 + i128::from(time.tv_nsec) / 1_000)
}
