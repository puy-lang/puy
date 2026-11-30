//! Windows implementation of filesystem-backed domain sockets.

use std::fs;
use std::io;
use std::mem::size_of;
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::{AsRawHandle, OwnedSocket};
use std::path::Path;

use mio::net::{TcpListener as MioListener, TcpStream as MioStream};
use puy_host::{HostError, HostErrorKind};
use windows_sys::Win32::Networking::WinSock::{
    AF_UNIX, SOCK_STREAM, SOCKADDR_UN, WSAEAFNOSUPPORT, WSAECONNREFUSED, WSAENETDOWN, WSAENOBUFS,
    WSAEPROTONOSUPPORT, WSAESOCKTNOSUPPORT, WSAEWOULDBLOCK, bind, connect as winsock_connect,
    getpeername, listen,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
};

use super::super::sys::{accept_socket, check, raw, socket_in_family};
use super::{SocketFile, path_bytes};
use crate::fs::open_unix_socket_file;
use crate::{Interest, Registration};

fn address(path: &str) -> io::Result<SOCKADDR_UN> {
    let mut address = SOCKADDR_UN {
        sun_family: AF_UNIX,
        ..SOCKADDR_UN::default()
    };
    let bytes = path_bytes(path, address.sun_path.len())?;
    for (slot, &byte) in address.sun_path.iter_mut().zip(bytes) {
        *slot = byte as i8;
    }
    Ok(address)
}

fn new_socket() -> Result<OwnedSocket, HostError> {
    socket_in_family(AF_UNIX, SOCK_STREAM, 0).map_err(creation_error)
}

fn creation_error(err: io::Error) -> HostError {
    match err.raw_os_error() {
        Some(WSAEAFNOSUPPORT | WSAEPROTONOSUPPORT | WSAESOCKTNOSUPPORT) => {
            HostError::unsupported("Unix domain sockets are not available on this system")
        }
        _ => HostError::from_io(&err),
    }
}

pub(super) fn connect(path: &str) -> Result<MioStream, HostError> {
    let address = address(path).map_err(|err| HostError::from_io(&err))?;
    let stream = TcpStream::from(new_socket()?);
    stream
        .set_nonblocking(true)
        .map_err(|err| HostError::from_io(&err))?;
    // SAFETY: the socket is open and address is a valid SOCKADDR_UN of the supplied size.
    let result = check(unsafe {
        winsock_connect(
            raw(&stream),
            (&raw const address).cast(),
            size_of::<SOCKADDR_UN>() as i32,
        )
    });
    match result {
        Ok(()) => {}
        Err(err) if err.raw_os_error() == Some(WSAEWOULDBLOCK) => {}
        Err(err) => return Err(connect_error(err, path)),
    }
    Ok(MioStream::from_std(stream))
}

pub(super) fn connect_error(err: io::Error, path: &str) -> HostError {
    let mut error = HostError::from_io(&err);
    match err.raw_os_error() {
        Some(WSAECONNREFUSED | WSAENETDOWN)
            if fs::symlink_metadata(path)
                .is_err_and(|err| err.kind() == io::ErrorKind::NotFound) =>
        {
            error.kind = HostErrorKind::NotFound;
        }
        // WinSock reports a full AF_UNIX accept queue as WSAENOBUFS.
        Some(WSAENOBUFS) => error.kind = HostErrorKind::ConnectionRefused,
        _ => {}
    }
    error
}

pub(super) fn check_peer(stream: &MioStream) -> io::Result<()> {
    stream.try_io(|| {
        let mut peer = SOCKADDR_UN::default();
        let mut length = size_of::<SOCKADDR_UN>() as i32;
        // SAFETY: peer and length are writable, and length holds the size of peer.
        let result =
            check(unsafe { getpeername(raw(stream), (&raw mut peer).cast(), &raw mut length) });
        match result {
            // Re-arm mio's writable event if the connect is still pending.
            Err(err) if err.kind() == io::ErrorKind::NotConnected => {
                Err(io::ErrorKind::WouldBlock.into())
            }
            result => result,
        }
    })
}

pub(super) fn bind_listener(
    path: &str,
    backlog: u32,
) -> Result<(MioListener, SocketFile), HostError> {
    let address = address(path).map_err(|err| HostError::from_io(&err))?;
    let absolute = std::path::absolute(path).map_err(|err| HostError::from_io(&err))?;
    let listener = TcpListener::from(new_socket()?);
    listener
        .set_nonblocking(true)
        .map_err(|err| HostError::from_io(&err))?;
    let socket = raw(&listener);
    // SAFETY: socket is open and address is a valid SOCKADDR_UN of the supplied size.
    check(unsafe {
        bind(
            socket,
            (&raw const address).cast(),
            size_of::<SOCKADDR_UN>() as i32,
        )
    })
    .map_err(|err| {
        let mut error = HostError::from_io(&err);
        // WinSock can report WSAENETDOWN when the socket's parent does not exist.
        if err.raw_os_error() == Some(WSAENETDOWN)
            && absolute.parent().is_some_and(|parent| {
                fs::metadata(parent).is_err_and(|err| err.kind() == io::ErrorKind::NotFound)
            })
        {
            error.kind = HostErrorKind::NotFound;
        }
        error
    })?;
    let file = SocketFile::new(absolute).map_err(|err| HostError::from_io(&err))?;
    let backlog = i32::try_from(backlog).unwrap_or(i32::MAX);
    // SAFETY: socket is open and bound.
    check(unsafe { listen(socket, backlog) }).map_err(|err| HostError::from_io(&err))?;
    Ok((MioListener::from_std(listener), file))
}

pub(super) fn accept(listener: &mut Registration<MioListener>) -> io::Result<MioStream> {
    let socket = match accept_socket(listener.source()) {
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
            // Raw accept bypasses mio's I/O methods, so re-arm its readable event here.
            listener.reregister(Interest::READABLE)?;
            return Err(err);
        }
        result => result?,
    };
    let stream = TcpStream::from(socket);
    stream.set_nonblocking(true)?;
    Ok(MioStream::from_std(stream))
}

#[derive(PartialEq, Eq)]
pub(super) struct FileIdentity {
    volume: u32,
    index: u64,
}

pub(super) fn file_identity(path: &Path) -> io::Result<Option<FileIdentity>> {
    let Some(file) = open_unix_socket_file(path)? else {
        return Ok(None);
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file is open and info has space for the result.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Some(FileIdentity {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_socket_creation() {
        // Older Windows can report any of these three errors for an unsupported AF_UNIX.
        for code in [WSAEAFNOSUPPORT, WSAEPROTONOSUPPORT, WSAESOCKTNOSUPPORT] {
            let error = creation_error(io::Error::from_raw_os_error(code));
            assert_eq!(error.kind, HostErrorKind::Unsupported, "{code}");
            assert_eq!(
                error.message, "Unix domain sockets are not available on this system",
                "{code}"
            );
        }
    }
}
