//! Unix domain sockets over the isolate's I/O reactor.

use std::fs;
use std::io::{self, Write};
use std::net::Shutdown;
use std::path::PathBuf;
use std::rc::Rc;
use std::task::{Poll, ready};

#[cfg(windows)]
use mio::net::{TcpListener as MioListener, TcpStream as MioStream};
#[cfg(unix)]
use mio::net::{UnixListener as MioListener, UnixStream as MioStream};
use puy_host::{
    ByteStream, HostError, HostFuture, OsHandleSource, OwnedOsHandle, PollSource, UnixListener,
    UnixStream,
};

#[cfg_attr(unix, path = "unix/unix.rs")]
#[cfg_attr(windows, path = "unix/windows.rs")]
mod platform;

use crate::endpoint::{self, Endpoint, wait_after_block};
use crate::{Interest, Reactor};

const STREAM_INTEREST: Interest = Interest::READABLE.add(Interest::WRITABLE);

pub(crate) fn connect(reactor: &Rc<Reactor>, path: &str) -> HostFuture<Box<dyn UnixStream>> {
    let registration = platform::connect(path).and_then(|stream| {
        reactor
            .register(stream, STREAM_INTEREST)
            .map_err(|err| HostError::from_io(&err))
    });
    let endpoint = match registration {
        Ok(registration) => Endpoint::new(registration),
        Err(err) => return puy_host::ready(Err(err)),
    };
    // Writable signals completion, including failures of a pending connect.
    let path = path.to_owned();
    let established = endpoint.operation(Interest::WRITABLE, move |registration, cx| {
        loop {
            ready!(registration.poll_ready(cx, Interest::WRITABLE));
            let stream = registration.source();
            match stream.take_error() {
                Ok(Some(err)) | Err(err) => {
                    return Poll::Ready(Err(platform::connect_error(err, &path)));
                }
                Ok(None) => {}
            }
            match platform::check_peer(stream) {
                Ok(()) => return Poll::Ready(Ok(())),
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::NotConnected | io::ErrorKind::WouldBlock
                    ) =>
                {
                    registration.clear_ready(Interest::WRITABLE);
                }
                Err(err) => return Poll::Ready(Err(platform::connect_error(err, &path))),
            }
        }
    });
    Box::pin(async move {
        established.await?;
        Ok(Box::new(Stream(endpoint)) as Box<dyn UnixStream>)
    })
}

pub(crate) fn listen(
    reactor: &Rc<Reactor>,
    path: &str,
    backlog: u32,
) -> Result<Box<dyn UnixListener>, HostError> {
    let (listener, file) = platform::bind_listener(path, backlog)?;
    let listener = reactor
        .register(listener, Interest::READABLE)
        .map_err(|err| HostError::from_io(&err))?;
    Ok(Box::new(Listener {
        file,
        endpoint: Endpoint::new(listener),
        reactor: Rc::clone(reactor),
    }))
}

// The Pascal API reports argument errors before calling the host. Direct Net callers
// still need a pathname that fits the OS structure and cannot become an abstract address.
fn path_bytes(path: &str, capacity: usize) -> io::Result<&[u8]> {
    let bytes = path.as_bytes();
    if bytes.is_empty() || bytes.contains(&0) || bytes.len() >= capacity {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid Unix socket path",
        ));
    }
    Ok(bytes)
}

/// The filesystem entry created by bind, used to clean up even if setup later fails.
struct SocketFile {
    path: PathBuf,
    identity: platform::FileIdentity,
    /// Whether dropping it removes the file.
    remove: bool,
}

impl SocketFile {
    fn new(path: PathBuf) -> io::Result<Self> {
        let identity = platform::file_identity(&path)?
            .ok_or_else(|| io::Error::other("the socket file was replaced"))?;
        Ok(Self {
            path,
            identity,
            remove: true,
        })
    }

    /// Leaves the file in place when dropped.
    fn keep(&mut self) {
        self.remove = false;
    }
}

impl Drop for SocketFile {
    fn drop(&mut self) {
        if self.remove
            && platform::file_identity(&self.path)
                .is_ok_and(|identity| identity.as_ref() == Some(&self.identity))
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct Stream(Endpoint<MioStream>);

impl ByteStream for Stream {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.0.poll_source())
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.0.os_handle())
    }

    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        self.0.take_os_handle()
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        endpoint::read(&self.0, max)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let bytes = bytes.to_vec();
        let mut offset = 0;
        self.0
            .operation(Interest::WRITABLE, move |registration, cx| {
                while offset < bytes.len() {
                    match registration.source().write(&bytes[offset..]) {
                        Ok(0) => {
                            let err = io::Error::from(io::ErrorKind::WriteZero);
                            return Poll::Ready(Err(HostError::from_io(&err)));
                        }
                        Ok(count) => offset += count,
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            ready!(wait_after_block(registration, cx, Interest::WRITABLE));
                        }
                        Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
                    }
                }
                Poll::Ready(Ok(()))
            })
    }
}

impl UnixStream for Stream {
    fn shutdown_write(&mut self) -> Result<(), HostError> {
        self.0
            .with_source(|stream| stream.shutdown(Shutdown::Write))
    }
}

struct Listener {
    // Unlink while the bound socket is still open.
    file: SocketFile,
    endpoint: Endpoint<MioListener>,
    reactor: Rc<Reactor>,
}

impl UnixListener for Listener {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.endpoint.poll_source())
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.endpoint.os_handle())
    }

    /// The socket file stays: the extension that takes the socket serves on it.
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        let handle = self.endpoint.take_os_handle()?;
        self.file.keep();
        Ok(handle)
    }

    fn accept(&mut self) -> HostFuture<Box<dyn UnixStream>> {
        let reactor = Rc::clone(&self.reactor);
        self.endpoint
            .operation(Interest::READABLE, move |registration, cx| {
                loop {
                    match platform::accept(registration) {
                        Ok(stream) => {
                            let stream = reactor
                                .register(stream, STREAM_INTEREST)
                                .map(|stream| {
                                    Box::new(Stream(Endpoint::new(stream))) as Box<dyn UnixStream>
                                })
                                .map_err(|err| HostError::from_io(&err));
                            return Poll::Ready(stream);
                        }
                        Err(err)
                            if matches!(
                                err.kind(),
                                io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
                            ) => {}
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            ready!(wait_after_block(registration, cx, Interest::READABLE));
                        }
                        Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
                    }
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Waker};
    use std::time::{Duration, Instant};

    use puy_host::HostErrorKind;

    use super::*;

    #[test]
    fn full_unix_backlog_refuses_connect() {
        // A full accept queue refuses another connection instead of leaving it pending.
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let path =
            std::env::temp_dir().join(format!("puy-{:016x}.sock", u64::from_ne_bytes(nonce)));
        let path = path.to_str().expect("the test socket path is UTF-8");
        let reactor = Reactor::new().unwrap();
        let _listener = listen(&reactor, path, 1).unwrap_or_else(|err| panic!("{err:?}"));
        let mut connections = Vec::new();
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..8 {
            let mut attempt = connect(&reactor, path);
            let deadline = Instant::now() + Duration::from_secs(2);
            let result = loop {
                if let Poll::Ready(result) = attempt.as_mut().poll(&mut cx) {
                    break result;
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(
                    !remaining.is_zero(),
                    "connect stayed pending with no accept"
                );
                reactor.wait(Some(remaining)).unwrap();
            };
            match result {
                Ok(stream) => connections.push(stream),
                Err(err) => {
                    assert!(
                        !connections.is_empty(),
                        "the first connection should succeed"
                    );
                    assert_eq!(err.kind, HostErrorKind::ConnectionRefused, "{err:?}");
                    return;
                }
            }
        }
        panic!("the listener accepted eight pending connections with a backlog of one");
    }

    #[test]
    fn taken_listener_keeps_its_socket_file() {
        // The extension that takes a listening socket serves on it, so dropping the listener
        // afterwards leaves the socket file (`docs/design/net.md` 10).
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let path =
            std::env::temp_dir().join(format!("puy-{:016x}.sock", u64::from_ne_bytes(nonce)));
        let path = path.to_str().expect("the test socket path is UTF-8");
        let reactor = Reactor::new().unwrap();
        let mut listener = listen(&reactor, path, 1).unwrap_or_else(|err| panic!("{err:?}"));
        let handle = listener.take_os_handle().unwrap();
        drop(listener);
        assert!(std::path::Path::new(path).exists());
        drop(handle);
        fs::remove_file(path).unwrap();
    }
}
