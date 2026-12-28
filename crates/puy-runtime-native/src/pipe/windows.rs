use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle, RawSocket};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Poll, ready};

use mio::{Interest, Registry, Token, windows::NamedPipe};
use puy_host::{
    ByteStream, HostError, HostErrorKind, HostFuture, NamedPipeListener, OsHandleSource,
    PollSource, SharedBytes,
};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY,
    ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::IO::CancelIoEx;
use windows_sys::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

use crate::Reactor;
use crate::endpoint::{self, Endpoint};

pub(super) struct Reader(NamedPipe);
pub(super) struct Writer(NamedPipe);

/// The registrable reader of an overlapped pipe handle.
pub(super) fn reader(handle: OwnedHandle) -> Reader {
    // SAFETY: the owned handle is an overlapped pipe and is transferred to mio once.
    Reader(unsafe { NamedPipe::from_raw_handle(handle.into_raw_handle()) })
}

/// The registrable writer of an overlapped pipe handle.
pub(super) fn writer(handle: OwnedHandle) -> Writer {
    // SAFETY: the owned handle is an overlapped pipe and is transferred to mio once.
    Writer(unsafe { NamedPipe::from_raw_handle(handle.into_raw_handle()) })
}

pub(crate) fn child_pipe(input: bool) -> io::Result<(super::ChildPipe, OwnedHandle)> {
    let (parent, child) = pipe_handles(input, true)?;
    let parent = if input {
        super::RawEnd::Write(parent)
    } else {
        super::RawEnd::Read(parent)
    };
    Ok((super::ChildPipe(parent), child))
}

/// Creates the overlapped server and its client. A child's client is inheritable
/// and uses synchronous I/O, while the two ends of a regular pipe are overlapped.
pub(super) fn pipe_handles(
    server_writes: bool,
    for_child: bool,
) -> io::Result<(OwnedHandle, OwnedHandle)> {
    static NEXT_PIPE: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        r"\\.\pipe\puy-{}-{}",
        std::process::id(),
        NEXT_PIPE.fetch_add(1, Ordering::Relaxed),
    );
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let (server_access, client_access) = if server_writes {
        (PIPE_ACCESS_OUTBOUND, GENERIC_READ)
    } else {
        (PIPE_ACCESS_INBOUND, GENERIC_WRITE)
    };
    let inheritable = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (attributes, flags) = if for_child {
        (&raw const inheritable, 0)
    } else {
        (null(), FILE_FLAG_OVERLAPPED)
    };

    // SAFETY: the name has a trailing NUL, attributes are valid for the call, and
    // each returned valid handle is transferred once. Creating the client connects it.
    unsafe {
        let server = CreateNamedPipeW(
            name.as_ptr(),
            server_access | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            if server_writes { 4096 } else { 0 },
            if server_writes { 0 } else { 4096 },
            0,
            null(),
        );
        if server == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let server = OwnedHandle::from_raw_handle(server);
        let client = CreateFileW(
            name.as_ptr(),
            client_access,
            0,
            attributes,
            OPEN_EXISTING,
            flags,
            null_mut(),
        );
        if client == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok((server, OwnedHandle::from_raw_handle(client)))
    }
}

fn peer_closed(err: &io::Error) -> bool {
    matches!(
        err.raw_os_error().map(|code| code as u32),
        Some(ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED)
    )
}

impl Read for &Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match (&self.0).read(buf) {
            Err(err) if peer_closed(&err) => Ok(0),
            result => result,
        }
    }
}

impl Write for &Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&self.0).flush()
    }
}

pub(super) fn write_error(err: io::Error) -> puy_host::HostError {
    let mut error = puy_host::HostError::from_io(&err);
    if peer_closed(&err) {
        error.kind = puy_host::HostErrorKind::BrokenPipe;
    }
    error
}

impl Drop for Reader {
    fn drop(&mut self) {
        // The server handle can outlive this object until mio has drained an IOCP
        // read. Disconnect now so a subsequent write sees the peer's closure.
        let _ = self.0.disconnect();
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // mio leaves submitted writes in flight on drop. Closing this endpoint
        // must also release a write that is waiting for buffer space.
        // SAFETY: the named pipe still owns the handle and null selects every
        // in-flight operation on this handle. mio owns the completion buffers.
        unsafe {
            CancelIoEx(self.0.as_raw_handle(), null());
        }
    }
}

macro_rules! pipe_source {
    ($($end:ty),+ $(,)?) => {
        $(
            impl mio::event::Source for $end {
                fn register(&mut self, registry: &Registry, token: Token, interest: Interest) -> io::Result<()> {
                    self.0.register(registry, token, interest)
                }

                fn reregister(&mut self, registry: &Registry, token: Token, interest: Interest) -> io::Result<()> {
                    self.0.reregister(registry, token, interest)
                }

                fn deregister(&mut self, registry: &Registry) -> io::Result<()> {
                    self.0.deregister(registry)
                }
            }

            impl crate::Source for $end {
                fn socket(&self) -> Option<RawSocket> {
                    None
                }

                fn raw_os_handle(&self) -> puy_host::RawOsHandle {
                    puy_host::RawOsHandle::Handle(self.0.as_raw_handle())
                }
            }
        )+
    };
}

pipe_source!(Reader, Writer, Duplex);

/// The bytes each direction of a named pipe instance buffers.
const NAMED_PIPE_BUFFER: u32 = 64 * 1024;

/// FIFOs are Unix files; Windows programs use named pipes (`docs/design/net.md` 7).
pub(super) fn fifos_unsupported() -> HostError {
    HostError::unsupported("FIFOs are not available on Windows; use TNamedPipe instead")
}

/// Either end of a connected named pipe. Dropping it lets mio flush its writes and cancel
/// its read, so the peer reads what was written and then the end of the stream.
pub(super) struct Duplex(NamedPipe);

impl Read for &Duplex {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match (&self.0).read(buf) {
            Err(err) if peer_closed(&err) => Ok(0),
            result => result,
        }
    }
}

impl Write for &Duplex {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&self.0).flush()
    }
}

struct NamedStream(Endpoint<Duplex>);

impl ByteStream for NamedStream {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.0.poll_source())
    }

    /// Lent only: mio's Windows pipes cannot hand their handle over.
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.0.os_handle())
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        endpoint::read(&self.0, max)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        super::write_copied(&self.0, bytes)
    }

    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        super::write_all(&self.0, bytes)
    }
}

fn wide(path: &str) -> Vec<u16> {
    path.encode_utf16().chain([0]).collect()
}

fn register(reactor: &Rc<Reactor>, handle: HANDLE) -> io::Result<Endpoint<Duplex>> {
    // SAFETY: the caller transfers a new overlapped pipe handle that nothing else owns.
    let pipe = Duplex(unsafe { NamedPipe::from_raw_handle(handle) });
    let registration = reactor.register(pipe, Interest::READABLE.add(Interest::WRITABLE))?;
    Ok(Endpoint::new(registration))
}

pub(super) fn named_connect(
    reactor: &Rc<Reactor>,
    path: &str,
) -> Result<Option<Box<dyn ByteStream>>, HostError> {
    let name = wide(path);
    // SAFETY: the name is NUL-terminated and the security attributes are absent (the handle
    // is not inheritable). Identification only lets the server learn who the client is.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) {
            return Ok(None);
        }
        return Err(HostError::from_io(&err));
    }
    let stream = register(reactor, handle).map_err(|err| HostError::from_io(&err))?;
    Ok(Some(Box::new(NamedStream(stream))))
}

/// Creates an instance of the pipe. The first one claims the name.
fn create_instance(
    reactor: &Rc<Reactor>,
    name: &[u16],
    first: bool,
) -> Result<Endpoint<Duplex>, HostError> {
    let first_flag = if first {
        FILE_FLAG_FIRST_PIPE_INSTANCE
    } else {
        0
    };
    // SAFETY: the name is NUL-terminated and the security attributes are absent (the handle
    // is not inheritable and the pipe has the default security).
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | first_flag,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            NAMED_PIPE_BUFFER,
            NAMED_PIPE_BUFFER,
            0,
            null(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(listen_error(io::Error::last_os_error(), first));
    }
    register(reactor, handle).map_err(|err| HostError::from_io(&err))
}

/// The first instance fails with `ERROR_ACCESS_DENIED` when another server holds the name,
/// and with `ERROR_PIPE_BUSY` when that server allows no more instances.
fn listen_error(err: io::Error, first: bool) -> HostError {
    let mut error = HostError::from_io(&err);
    if first
        && matches!(
            err.raw_os_error().map(|code| code as u32),
            Some(ERROR_ACCESS_DENIED | ERROR_PIPE_BUSY)
        )
    {
        error.kind = HostErrorKind::AddrInUse;
    }
    error
}

pub(super) fn named_listen(
    reactor: &Rc<Reactor>,
    path: &str,
) -> Result<Box<dyn NamedPipeListener>, HostError> {
    let name = wide(path);
    let waiting = create_instance(reactor, &name, true)?;
    Ok(Box::new(NamedListener {
        name,
        reactor: Rc::clone(reactor),
        waiting: Rc::new(RefCell::new(Some(waiting))),
    }))
}

/// A named pipe server. One instance always waits for the next client, so that clients
/// that come between two accepts connect instead of finding the pipe busy.
struct NamedListener {
    name: Vec<u16>,
    reactor: Rc<Reactor>,
    waiting: Rc<RefCell<Option<Endpoint<Duplex>>>>,
}

impl NamedPipeListener for NamedListener {
    fn accept(&mut self) -> HostFuture<Box<dyn ByteStream>> {
        if self.waiting.borrow().is_none() {
            // Creating the instance after the previous accept failed.
            match create_instance(&self.reactor, &self.name, false) {
                Ok(instance) => *self.waiting.borrow_mut() = Some(instance),
                Err(err) => return puy_host::ready(Err(err)),
            }
        }
        let connected = self
            .waiting
            .borrow()
            .as_ref()
            .expect("an instance waits for the next client")
            .operation(Interest::WRITABLE, |registration, cx| {
                loop {
                    let pipe = &registration.source().0;
                    // A connect already in flight (from an abandoned accept) reports
                    // `WouldBlock` and completes with the writable event.
                    match pipe.connect() {
                        Ok(()) => return Poll::Ready(Ok(())),
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                        Err(err) if err.raw_os_error() == Some(ERROR_NO_DATA as i32) => {
                            // A client came and went before the connect: wait for the next.
                            pipe.disconnect().map_err(|err| HostError::from_io(&err))?;
                            continue;
                        }
                        Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
                    }
                    ready!(registration.poll_ready(cx, Interest::WRITABLE));
                    match pipe.take_error() {
                        Ok(None) => return Poll::Ready(Ok(())),
                        Ok(Some(err)) | Err(err) => {
                            return Poll::Ready(Err(HostError::from_io(&err)));
                        }
                    }
                }
            });
        let waiting = Rc::clone(&self.waiting);
        let reactor = Rc::clone(&self.reactor);
        let name = self.name.clone();
        Box::pin(async move {
            connected.await?;
            let next = create_instance(&reactor, &name, false).ok();
            let stream = std::mem::replace(&mut *waiting.borrow_mut(), next)
                .expect("the connected instance is still waiting");
            Ok(Box::new(NamedStream(stream)) as Box<dyn ByteStream>)
        })
    }
}
