//! FIFOs made with `mkfifo` (`docs/design/net.md` 7). Both ends open without blocking: the
//! reading end waits in the reactor for the first bytes, and the writing end reports that no
//! reader is there yet for the caller to try again.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileTypeExt;
use std::rc::Rc;
use std::task::{Poll, ready};

use mio::unix::pipe::{Receiver, Sender};
use puy_host::{ByteStream, HostError, HostFuture};

use super::{PipeReader, PipeWriter};
use crate::endpoint::{Endpoint, wait_after_block};
use crate::{Interest, Reactor};

pub(super) fn create(path: &str) -> Result<(), HostError> {
    let path = c_path(path)?;
    // SAFETY: path is a NUL-terminated string.
    if unsafe { libc::mkfifo(path.as_ptr(), 0o666) } == -1 {
        return Err(HostError::from_io(&io::Error::last_os_error()));
    }
    Ok(())
}

pub(super) fn open_writer(
    reactor: &Rc<Reactor>,
    path: &str,
) -> Result<Option<Box<dyn ByteStream>>, HostError> {
    let fd = match open(path, libc::O_WRONLY) {
        Ok(fd) => fd,
        // A FIFO without a reader refuses a nonblocking writer.
        Err(err) if err.raw_os_error() == Some(libc::ENXIO) => return Ok(None),
        Err(err) => return Err(HostError::from_io(&err)),
    };
    let writer = reactor
        .register(Sender::from(fd), Interest::WRITABLE)
        .map_err(|err| HostError::from_io(&err))?;
    Ok(Some(Box::new(PipeWriter(Endpoint::new(writer), None))))
}

pub(super) fn open_reader(reactor: &Rc<Reactor>, path: &str) -> HostFuture<Box<dyn ByteStream>> {
    let opened = open(path, libc::O_RDONLY).and_then(|reader| {
        // Until a writer has written, reads would see the end of the stream for want of a
        // writer. Holding a writing end of our own avoids that while waiting.
        let holder = open(path, libc::O_WRONLY)?;
        let reader = reactor.register(Receiver::from(reader), Interest::READABLE)?;
        Ok((Endpoint::new(reader), holder))
    });
    let (endpoint, holder) = match opened {
        Ok(opened) => opened,
        Err(err) => return puy_host::ready(Err(HostError::from_io(&err))),
    };
    let written = endpoint.operation(Interest::READABLE, |registration, cx| {
        loop {
            match pending_bytes(registration.source()) {
                Ok(0) => ready!(wait_after_block(registration, cx, Interest::READABLE)),
                Ok(_) => return Poll::Ready(Ok(())),
                Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
            }
        }
    });
    Box::pin(async move {
        written.await?;
        // From now on the end of the stream comes once the writers have closed.
        drop(holder);
        Ok(Box::new(PipeReader(endpoint, None)) as Box<dyn ByteStream>)
    })
}

/// The bytes waiting in the FIFO.
fn pending_bytes(reader: &Receiver) -> io::Result<usize> {
    let mut count: libc::c_int = 0;
    // SAFETY: the reader is open and FIONREAD stores a c_int into count.
    if unsafe { libc::ioctl(reader.as_raw_fd(), libc::FIONREAD, &raw mut count) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(usize::try_from(count).unwrap_or(0))
}

/// Opens an existing FIFO without blocking. Anything other than a FIFO is refused before it
/// is opened (opening a device can have effects) and again after (it may have been replaced).
fn open(path: &str, access: libc::c_int) -> io::Result<OwnedFd> {
    if !std::fs::metadata(path)?.file_type().is_fifo() {
        return Err(not_a_fifo());
    }
    let c_path = c_path(path).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let flags = access | libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOCTTY;
    let fd = loop {
        // SAFETY: c_path is a NUL-terminated string.
        let fd = unsafe { libc::open(c_path.as_ptr(), flags) };
        if fd != -1 {
            // SAFETY: open returned a new descriptor that nothing else owns.
            break unsafe { OwnedFd::from_raw_fd(fd) };
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    };
    // SAFETY: stat consists of integer fields.
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: fd is open and stat has room for the result.
    if unsafe { libc::fstat(fd.as_raw_fd(), &raw mut stat) } == -1 {
        return Err(io::Error::last_os_error());
    }
    if stat.st_mode & libc::S_IFMT != libc::S_IFIFO {
        return Err(not_a_fifo());
    }
    Ok(fd)
}

fn not_a_fifo() -> io::Error {
    io::Error::other("not a FIFO")
}

fn c_path(path: &str) -> Result<CString, HostError> {
    CString::new(path).map_err(|_| HostError::other("the path contains a NUL character"))
}
