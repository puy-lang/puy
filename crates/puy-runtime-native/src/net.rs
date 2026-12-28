use std::collections::HashSet;
#[cfg(any(unix, windows))]
use std::io;
#[cfg(any(unix, windows))]
use std::net::Ipv4Addr;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::rc::Rc;

use puy_host::{
    HostError, HostErrorKind, HostFuture, InlineHint, Net, TcpListener, TcpStream, UdpSocket,
};
#[cfg(any(unix, windows))]
use puy_host::{NetworkInterface, UnixListener, UnixStream};

use crate::Reactor;

#[cfg(any(unix, windows))]
mod interfaces;
#[cfg(any(unix, windows))]
pub(crate) mod passed;
#[cfg(any(unix, windows))]
mod sys;
#[cfg(any(unix, windows))]
mod tcp;
#[cfg(any(unix, windows))]
mod udp;
#[cfg(any(unix, windows))]
pub(crate) mod unix;

pub(crate) struct NativeNet {
    inline: InlineHint,
    /// Sockets wait in the reactor of the isolate's thread; without one only names resolve.
    reactor: Option<Rc<Reactor>>,
}

impl NativeNet {
    pub(crate) fn new(inline: InlineHint, reactor: Option<&Rc<Reactor>>) -> Self {
        // Before any child starts: the listeners a parent passed are not for the children.
        #[cfg(any(unix, windows))]
        passed::claim();
        Self {
            inline,
            reactor: reactor.cloned(),
        }
    }

    fn reactor(&self) -> Result<&Rc<Reactor>, HostError> {
        self.reactor
            .as_ref()
            .ok_or_else(|| HostError::unsupported("sockets need the I/O reactor of the runtime"))
    }
}

impl Net for NativeNet {
    native_tls_method!();

    fn resolve(&mut self, host: &str) -> HostFuture<Vec<IpAddr>> {
        if let Ok(addr) = host.parse::<IpAddr>() {
            return puy_host::ready(Ok(vec![addr]));
        }
        let host = host.to_owned();
        Box::pin(crate::pool::blocking(self.inline.get(), move || {
            resolve(&host)
        }))
    }

    #[cfg(any(unix, windows))]
    fn tcp_connect(&mut self, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
        match self.reactor() {
            Ok(reactor) => tcp::connect(reactor, to),
            Err(err) => puy_host::ready(Err(err)),
        }
    }

    #[cfg(any(unix, windows))]
    fn tcp_listen(&mut self, at: SocketAddr, backlog: u32) -> HostFuture<Box<dyn TcpListener>> {
        puy_host::ready(
            self.reactor()
                .and_then(|reactor| tcp::listen(reactor, at, backlog)),
        )
    }

    #[cfg(any(unix, windows))]
    fn take_passed_tcp_listeners(&mut self) -> Result<Vec<Box<dyn TcpListener>>, HostError> {
        let reactor = self.reactor()?;
        passed::take()?
            .into_iter()
            .map(|listener| tcp::adopt(reactor, listener))
            .collect()
    }

    #[cfg(any(unix, windows))]
    fn udp_bind(&mut self, at: SocketAddr) -> Result<Box<dyn UdpSocket>, HostError> {
        udp::bind(self.reactor()?, at)
    }

    #[cfg(any(unix, windows))]
    fn unix_connect(&mut self, path: &str) -> HostFuture<Box<dyn UnixStream>> {
        match self.reactor() {
            Ok(reactor) => unix::connect(reactor, path),
            Err(err) => puy_host::ready(Err(err)),
        }
    }

    #[cfg(any(unix, windows))]
    fn unix_listen(
        &mut self,
        path: &str,
        backlog: u32,
    ) -> Result<Box<dyn UnixListener>, HostError> {
        unix::listen(self.reactor()?, path, backlog)
    }

    #[cfg(any(unix, windows))]
    fn interfaces(&mut self) -> HostFuture<Vec<NetworkInterface>> {
        Box::pin(crate::pool::blocking(self.inline.get(), || {
            interfaces::list().map_err(|err| HostError::from_io(&err))
        }))
    }
}

/// Binds a socket with `bind(address, dual_stack)`. The unspecified IPv6 address (`[::]`)
/// takes IPv4 too, or binds `0.0.0.0` where the OS has no IPv6.
#[cfg(any(unix, windows))]
fn bind_dual_stack<T>(
    at: SocketAddr,
    bind: impl Fn(SocketAddr, bool) -> io::Result<T>,
) -> io::Result<T> {
    let dual_stack = matches!(at, SocketAddr::V6(v6) if v6.ip().is_unspecified());
    match bind(at, dual_stack) {
        Err(err) if dual_stack && err.raw_os_error() == Some(sys::ADDRESS_FAMILY_NOT_SUPPORTED) => {
            bind(
                SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), at.port()),
                false,
            )
        }
        result => result,
    }
}

/// A dual-stack socket reports IPv4 peers as IPv4-mapped IPv6 addresses; show them as IPv4.
#[cfg(any(unix, windows))]
fn unmap(addr: SocketAddr) -> SocketAddr {
    match addr {
        SocketAddr::V6(v6) => match v6.ip().to_ipv4_mapped() {
            Some(ip) => SocketAddr::new(ip.into(), v6.port()),
            None => addr,
        },
        SocketAddr::V4(_) => addr,
    }
}

fn resolve(host: &str) -> Result<Vec<IpAddr>, HostError> {
    let addresses = (host, 0).to_socket_addrs().map_err(|err| {
        HostError::new(HostErrorKind::HostNotFound, err.to_string())
            .with_os_code(err.raw_os_error())
    })?;
    let mut seen = HashSet::new();
    let addresses: Vec<_> = addresses
        .map(|addr| addr.ip())
        .filter(|&addr| seen.insert(addr))
        .collect();
    if addresses.is_empty() {
        return Err(HostError::new(HostErrorKind::HostNotFound, "no addresses"));
    }
    Ok(addresses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::task::{Context, Poll, Waker};

    // Literals need no pool job even when other tasks prevent inline DNS lookups.
    #[test]
    fn ip_literals_resolve_on_first_poll_without_offloading() {
        let inline = InlineHint::default();
        inline.set(false);
        let mut net = NativeNet::new(inline, None);
        let mut cx = Context::from_waker(Waker::noop());
        for (host, expected) in [
            ("127.0.0.1", IpAddr::V4(Ipv4Addr::LOCALHOST)),
            ("::1", IpAddr::V6(Ipv6Addr::LOCALHOST)),
            (
                "::ffff:192.0.2.1",
                IpAddr::V6(Ipv4Addr::new(192, 0, 2, 1).to_ipv6_mapped()),
            ),
        ] {
            let pending = crate::pool::pending();
            let mut result = net.resolve(host);
            let pending_after_resolve = crate::pool::pending();
            assert_eq!(
                result.as_mut().poll(&mut cx),
                Poll::Ready(Ok(vec![expected])),
                "{host}"
            );
            assert_eq!(pending_after_resolve, pending, "{host}");
        }
    }
}
