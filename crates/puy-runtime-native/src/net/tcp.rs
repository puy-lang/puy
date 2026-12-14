//! TCP streams and listeners over the isolate's I/O reactor.

use std::io::{self, Write};
use std::net::{Shutdown, SocketAddr};
use std::rc::Rc;
use std::task::{Poll, ready};

use mio::net::{TcpListener as MioListener, TcpStream as MioStream};
use puy_host::{
    ByteStream, DEFAULT_TCP_OPTIONS, HostError, HostFuture, OsHandleSource, OwnedOsHandle,
    PollSource, SocketOption, SocketOptionValue, TcpListener, TcpStream,
};

use super::sys::{bind_listener, set_stream_option, stream_option};
use super::{bind_dual_stack, unmap};
use crate::endpoint::{self, Endpoint, wait_after_block};
use crate::{Interest, Reactor};

pub(super) fn connect(reactor: &Rc<Reactor>, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
    let registration = MioStream::connect(to)
        .and_then(|stream| reactor.register(stream, Interest::READABLE | Interest::WRITABLE));
    let endpoint = match registration {
        Ok(registration) => Endpoint::new(registration),
        Err(err) => return puy_host::ready(Err(HostError::from_io(&err))),
    };
    // The socket becomes writable once the attempt ends, whether it connected or failed. Check
    // only after that: Windows reports the peer of an attempt still in progress.
    let established = endpoint.operation(Interest::WRITABLE, |registration, cx| {
        loop {
            ready!(registration.poll_ready(cx, Interest::WRITABLE));
            let stream = registration.source();
            match stream.take_error() {
                Ok(Some(err)) | Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
                Ok(None) => {}
            }
            match stream.peer_addr() {
                // With no listener on a local port, the OS may hand that same port to the
                // connecting socket, which then connects to itself.
                Ok(peer)
                    if stream
                        .local_addr()
                        .is_ok_and(|local| unmap(local) == unmap(peer)) =>
                {
                    let err = io::Error::from(io::ErrorKind::ConnectionRefused);
                    return Poll::Ready(Err(HostError::from_io(&err)));
                }
                Ok(_) => return Poll::Ready(Ok(())),
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::NotConnected | io::ErrorKind::WouldBlock
                    ) =>
                {
                    registration.clear_ready(Interest::WRITABLE);
                }
                Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
            }
        }
    });
    Box::pin(async move {
        established.await?;
        Ok(Tcp::boxed(endpoint, None))
    })
}

pub(super) fn listen(
    reactor: &Rc<Reactor>,
    at: SocketAddr,
    backlog: u32,
) -> Result<Box<dyn TcpListener>, HostError> {
    let listener = bind_dual_stack(at, |at, dual_stack| bind_listener(at, backlog, dual_stack))
        .and_then(|listener| reactor.register(MioListener::from_std(listener), Interest::READABLE))
        .map_err(|err| HostError::from_io(&err))?;
    Ok(Box::new(Listener {
        endpoint: Endpoint::new(listener),
        reactor: Rc::clone(reactor),
    }))
}

/// A listener this process took over (a parent passed it), already nonblocking.
pub(super) fn adopt(
    reactor: &Rc<Reactor>,
    listener: std::net::TcpListener,
) -> Result<Box<dyn TcpListener>, HostError> {
    let listener = reactor
        .register(MioListener::from_std(listener), Interest::READABLE)
        .map_err(|err| HostError::from_io(&err))?;
    Ok(Box::new(Listener {
        endpoint: Endpoint::new(listener),
        reactor: Rc::clone(reactor),
    }))
}

struct Tcp {
    endpoint: Endpoint<MioStream>,
    /// The peer `accept` reported: `getpeername` fails once the peer has reset.
    peer: Option<SocketAddr>,
}

impl Tcp {
    /// A connected or accepted stream with the default options.
    fn boxed(endpoint: Endpoint<MioStream>, peer: Option<SocketAddr>) -> Box<dyn TcpStream> {
        let mut tcp = Tcp { endpoint, peer };
        for value in DEFAULT_TCP_OPTIONS {
            // Best effort: an OS without an option keeps its own default.
            let _ = tcp.set_option(value);
        }
        Box::new(tcp)
    }
}

impl ByteStream for Tcp {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.endpoint.poll_source())
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.endpoint.os_handle())
    }

    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        self.endpoint.take_os_handle()
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        endpoint::read(&self.endpoint, max)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let bytes = bytes.to_vec();
        let mut offset = 0;
        self.endpoint
            .operation(Interest::WRITABLE, move |registration, cx| {
                loop {
                    if offset == bytes.len() {
                        return Poll::Ready(Ok(()));
                    }
                    match registration.source().write(&bytes[offset..]) {
                        Ok(0) => {
                            let err = io::Error::from(io::ErrorKind::WriteZero);
                            return Poll::Ready(Err(HostError::from_io(&err)));
                        }
                        Ok(n) => offset += n,
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            ready!(wait_after_block(registration, cx, Interest::WRITABLE));
                        }
                        Err(err) => return Poll::Ready(Err(HostError::from_io(&err))),
                    }
                }
            })
    }
}

impl TcpStream for Tcp {
    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        self.endpoint.with_source(MioStream::local_addr).map(unmap)
    }

    fn peer_addr(&self) -> Result<SocketAddr, HostError> {
        match self.peer {
            Some(peer) => Ok(peer),
            None => self.endpoint.with_source(MioStream::peer_addr).map(unmap),
        }
    }

    fn shutdown_write(&mut self) -> Result<(), HostError> {
        self.endpoint
            .with_source(|stream| stream.shutdown(Shutdown::Write))
    }

    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        self.endpoint
            .with_source(|stream| stream_option(stream, option))
    }

    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        self.endpoint
            .with_source(|stream| set_stream_option(stream, value))
    }
}

struct Listener {
    endpoint: Endpoint<MioListener>,
    reactor: Rc<Reactor>,
}

impl TcpListener for Listener {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.endpoint.poll_source())
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.endpoint.os_handle())
    }

    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        self.endpoint.take_os_handle()
    }

    fn accept(&mut self) -> HostFuture<Box<dyn TcpStream>> {
        let reactor = Rc::clone(&self.reactor);
        self.endpoint
            .operation(Interest::READABLE, move |registration, cx| {
                loop {
                    match registration.source().accept() {
                        Ok((stream, peer)) => {
                            let stream = reactor
                                .register(stream, Interest::READABLE | Interest::WRITABLE)
                                .map(|stream| Tcp::boxed(Endpoint::new(stream), Some(unmap(peer))))
                                .map_err(|err| HostError::from_io(&err));
                            return Poll::Ready(stream);
                        }
                        // A connection the peer gave up before it was accepted is skipped.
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

    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        self.endpoint.with_source(MioListener::local_addr)
    }
}
