//! UDP sockets over the isolate's I/O reactor.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::task::{Poll, ready};

use mio::net::UdpSocket as MioUdp;
use puy_host::{
    HostError, HostErrorKind, HostFuture, OsHandleSource, OwnedOsHandle, PollSource, SocketOption,
    SocketOptionValue, UdpSocket,
};

use super::{bind_dual_stack, sys, unmap};
use crate::endpoint::{Endpoint, wait_after_block};
use crate::{Interest, Reactor};

/// The longest datagram: an IPv6 payload without jumbograms.
const MAX_DATAGRAM: usize = 65535;

pub(super) fn bind(reactor: &Rc<Reactor>, at: SocketAddr) -> Result<Box<dyn UdpSocket>, HostError> {
    let socket = bind_dual_stack(at, sys::bind_datagram)
        .map(MioUdp::from_std)
        .and_then(|socket| {
            // Until it connects, a peer's closed port must not fail the socket's receives.
            sys::report_closed_ports(&socket, false)?;
            reactor.register(socket, Interest::READABLE | Interest::WRITABLE)
        })
        .map_err(|err| HostError::from_io(&err))?;
    Ok(Box::new(Udp {
        endpoint: Endpoint::new(socket),
    }))
}

struct Udp {
    endpoint: Endpoint<MioUdp>,
}

impl Udp {
    fn is_ipv6(&self) -> Result<bool, HostError> {
        Ok(self.endpoint.with_source(MioUdp::local_addr)?.is_ipv6())
    }

    /// The address to give the OS for `to`: a dual-stack socket (bound to `[::]`) takes IPv4
    /// addresses mapped. Other sockets reach their own family only.
    fn target(&self, to: SocketAddr) -> Result<SocketAddr, HostError> {
        let local = self.endpoint.with_source(MioUdp::local_addr)?;
        match (local, to) {
            (SocketAddr::V6(v6), SocketAddr::V4(v4)) if v6.ip().is_unspecified() => {
                Ok(SocketAddr::new(v4.ip().to_ipv6_mapped().into(), v4.port()))
            }
            (SocketAddr::V6(_), SocketAddr::V4(_)) => Err(HostError::new(
                HostErrorKind::AddrNotAvailable,
                "an IPv6 socket bound to an address cannot reach an IPv4 address",
            )),
            (SocketAddr::V4(_), SocketAddr::V6(_)) => Err(HostError::new(
                HostErrorKind::AddrNotAvailable,
                "an IPv4 socket cannot reach an IPv6 address",
            )),
            _ => Ok(to),
        }
    }

    /// Sends one datagram to `to`, or to the peer.
    fn send_datagram(&self, bytes: &[u8], to: Option<SocketAddr>) -> HostFuture<()> {
        let to = match to.map(|to| self.target(to)).transpose() {
            Ok(to) => to,
            Err(err) => return puy_host::ready(Err(err)),
        };
        let bytes = bytes.to_vec();
        self.endpoint
            .operation(Interest::WRITABLE, move |registration, cx| {
                loop {
                    let socket = registration.source();
                    let sent = match to {
                        Some(to) => socket.send_to(&bytes, to),
                        None => socket.send(&bytes),
                    };
                    match sent {
                        Ok(_) => return Poll::Ready(Ok(())),
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            ready!(wait_after_block(registration, cx, Interest::WRITABLE));
                        }
                        Err(err) => return Poll::Ready(Err(datagram_error(&err))),
                    }
                }
            })
    }

    fn change_group(&self, group: IpAddr, interface: u32, join: bool) -> Result<(), HostError> {
        self.endpoint.with_source(|socket| match (group, join) {
            (IpAddr::V4(group), true) if interface == 0 => {
                socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)
            }
            (IpAddr::V4(group), false) if interface == 0 => {
                socket.leave_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)
            }
            // std takes an interface address for IPv4; an index needs RFC 3678.
            (IpAddr::V4(_), _) => sys::change_group_by_index(socket, group, interface, join),
            (IpAddr::V6(group), true) => socket.join_multicast_v6(&group, interface),
            (IpAddr::V6(group), false) => socket.leave_multicast_v6(&group, interface),
        })
    }
}

/// A peer's closed port is `ConnectionRefused` on every OS (Windows reports a reset).
fn datagram_error(err: &io::Error) -> HostError {
    if err.kind() == io::ErrorKind::ConnectionReset {
        HostError::from_io(&io::Error::from(io::ErrorKind::ConnectionRefused))
            .with_os_code(err.raw_os_error())
    } else {
        HostError::from_io(err)
    }
}

impl UdpSocket for Udp {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.endpoint.poll_source())
    }

    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        Some(self.endpoint.os_handle())
    }

    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        self.endpoint.take_os_handle()
    }

    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        self.endpoint.with_source(MioUdp::local_addr)
    }

    fn connect(&mut self, to: SocketAddr) -> Result<(), HostError> {
        let to = self.target(to)?;
        self.endpoint.with_source(|socket| {
            socket.connect(to)?;
            sys::report_closed_ports(socket, true)
        })
    }

    fn send_to(&mut self, bytes: &[u8], to: SocketAddr) -> HostFuture<()> {
        self.send_datagram(bytes, Some(to))
    }

    fn send(&mut self, bytes: &[u8]) -> HostFuture<()> {
        self.send_datagram(bytes, None)
    }

    fn recv_from(&mut self, max: usize) -> HostFuture<(Vec<u8>, SocketAddr)> {
        let mut buffer = vec![0; max.min(MAX_DATAGRAM)];
        self.endpoint
            .operation(Interest::READABLE, move |registration, cx| {
                loop {
                    let socket = registration.source();
                    // Through mio, so that WouldBlock re-arms the readiness on Windows (IOCP).
                    match socket.try_io(|| sys::recv_from(socket, &mut buffer)) {
                        Ok((count, from)) => {
                            let mut bytes = std::mem::take(&mut buffer);
                            bytes.truncate(count);
                            return Poll::Ready(Ok((bytes, unmap(from))));
                        }
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            ready!(wait_after_block(registration, cx, Interest::READABLE));
                        }
                        Err(err) => return Poll::Ready(Err(datagram_error(&err))),
                    }
                }
            })
    }

    fn join_multicast(&mut self, group: IpAddr, interface: u32) -> Result<(), HostError> {
        self.change_group(group, interface, true)
    }

    fn leave_multicast(&mut self, group: IpAddr, interface: u32) -> Result<(), HostError> {
        self.change_group(group, interface, false)
    }

    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        let ipv6 = self.is_ipv6()?;
        self.endpoint.with_source(|socket| {
            Ok(match option {
                SocketOption::Broadcast => SocketOptionValue::Broadcast(socket.broadcast()?),
                SocketOption::Ttl if ipv6 => SocketOptionValue::Ttl(sys::hop_limit(socket, false)?),
                SocketOption::Ttl => SocketOptionValue::Ttl(socket.ttl()?),
                SocketOption::MulticastTtl if ipv6 => {
                    SocketOptionValue::MulticastTtl(sys::hop_limit(socket, true)?)
                }
                SocketOption::MulticastTtl => {
                    SocketOptionValue::MulticastTtl(socket.multicast_ttl_v4()?)
                }
                SocketOption::MulticastLoopback if ipv6 => {
                    SocketOptionValue::MulticastLoopback(socket.multicast_loop_v6()?)
                }
                SocketOption::MulticastLoopback => {
                    SocketOptionValue::MulticastLoopback(socket.multicast_loop_v4()?)
                }
                SocketOption::NoDelay
                | SocketOption::KeepAlive
                | SocketOption::SendBufferSize
                | SocketOption::ReceiveBufferSize => return Err(not_for_datagrams()),
            })
        })
    }

    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        let ipv6 = self.is_ipv6()?;
        self.endpoint.with_source(|socket| match value {
            SocketOptionValue::Broadcast(on) => socket.set_broadcast(on),
            SocketOptionValue::Ttl(hops) if ipv6 => sys::set_hop_limit(socket, false, hops),
            SocketOptionValue::Ttl(hops) => socket.set_ttl(hops),
            SocketOptionValue::MulticastTtl(hops) if ipv6 => sys::set_hop_limit(socket, true, hops),
            SocketOptionValue::MulticastTtl(hops) => socket.set_multicast_ttl_v4(hops),
            SocketOptionValue::MulticastLoopback(on) if ipv6 => socket.set_multicast_loop_v6(on),
            SocketOptionValue::MulticastLoopback(on) => socket.set_multicast_loop_v4(on),
            SocketOptionValue::NoDelay(_)
            | SocketOptionValue::KeepAlive(_)
            | SocketOptionValue::SendBufferSize(_)
            | SocketOptionValue::ReceiveBufferSize(_) => Err(not_for_datagrams()),
        })
    }
}

fn not_for_datagrams() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "the option is not available on datagram sockets",
    )
}
