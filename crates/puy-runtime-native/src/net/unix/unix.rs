//! Unix implementation of filesystem-backed domain sockets.

use std::fs;
use std::io;
use std::mem::offset_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixListener as StdListener;
use std::path::Path;

use mio::net::{UnixListener as MioListener, UnixStream as MioStream};
use puy_host::{HostError, HostErrorKind};

use super::super::sys::{check, socket_in_family};
use super::{SocketFile, path_bytes};
use crate::Registration;

pub(super) fn connect(path: &str) -> Result<MioStream, HostError> {
    // SAFETY: sockaddr_un consists of integer fields.
    let address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    path_bytes(path, address.sun_path.len()).map_err(|err| HostError::from_io(&err))?;
    MioStream::connect(path).map_err(|err| connect_error(err, path))
}

pub(super) fn check_peer(stream: &MioStream) -> io::Result<()> {
    stream.peer_addr().map(|_| ())
}

pub(super) fn accept(listener: &mut Registration<MioListener>) -> io::Result<MioStream> {
    listener.source().accept().map(|(stream, _)| stream)
}

pub(super) fn connect_error(err: io::Error, _path: &str) -> HostError {
    let code = err.raw_os_error();
    if matches!(code, Some(libc::ENOTSOCK | libc::EPROTOTYPE))
        || (cfg!(any(target_os = "linux", target_os = "android")) && code == Some(libc::EAGAIN))
    {
        // Linux returns EAGAIN when a nonblocking connect finds a full accept queue.
        HostError::new(HostErrorKind::ConnectionRefused, err.to_string()).with_os_code(code)
    } else {
        HostError::from_io(&err)
    }
}

pub(super) fn bind_listener(
    path: &str,
    backlog: u32,
) -> Result<(MioListener, SocketFile), HostError> {
    bind(path, backlog).map_err(|err| HostError::from_io(&err))
}

fn bind(path: &str, backlog: u32) -> io::Result<(MioListener, SocketFile)> {
    // SAFETY: sockaddr_un consists of integer fields; zero fills the terminating NUL too.
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    let bytes = path_bytes(path, address.sun_path.len())?;
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (slot, &byte) in address.sun_path.iter_mut().zip(bytes) {
        *slot = byte as libc::c_char;
    }
    let length = offset_of!(libc::sockaddr_un, sun_path) + path.len() + 1;
    #[cfg(any(
        target_vendor = "apple",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
    ))]
    {
        address.sun_len = length as u8;
    }

    let absolute = std::path::absolute(path)?;
    let socket = socket_in_family(libc::AF_UNIX, libc::SOCK_STREAM)?;
    let listener = StdListener::from(socket);
    listener.set_nonblocking(true)?;
    let fd = listener.as_raw_fd();
    #[cfg(target_vendor = "apple")]
    {
        let value: libc::c_int = 1;
        // SAFETY: the listener is open and value is a c_int, as SO_NOSIGPIPE requires.
        check(unsafe {
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_NOSIGPIPE,
                (&raw const value).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        })?;
    }
    // SAFETY: address is initialized and length includes its family, path and terminator.
    check(unsafe { libc::bind(fd, (&raw const address).cast(), length as libc::socklen_t) })?;
    let file = SocketFile::new(absolute)?;
    let backlog = libc::c_int::try_from(backlog).unwrap_or(libc::c_int::MAX);
    // SAFETY: fd is the open, bound socket.
    check(unsafe { libc::listen(fd, backlog) })?;
    Ok((MioListener::from_std(listener), file))
}

#[derive(PartialEq, Eq)]
pub(super) struct FileIdentity {
    dev: u64,
    ino: u64,
}

pub(super) fn file_identity(path: &Path) -> io::Result<Option<FileIdentity>> {
    let metadata = fs::symlink_metadata(path)?;
    Ok(metadata.file_type().is_socket().then(|| FileIdentity {
        dev: metadata.dev(),
        ino: metadata.ino(),
    }))
}
