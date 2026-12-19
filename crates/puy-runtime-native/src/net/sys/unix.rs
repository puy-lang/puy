//! Unix sockets through libc: the listener's backlog and dual-stack binding, the options of a
//! connected stream, and of a datagram socket.

use std::io;
use std::mem::size_of;
use std::net::{IpAddr, SocketAddr, TcpListener, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use puy_host::{SocketOption, SocketOptionValue};

/// The OS error of creating an IPv6 socket on a system without IPv6.
pub(in crate::net) const ADDRESS_FAMILY_NOT_SUPPORTED: i32 = libc::EAFNOSUPPORT;

/// Binds a nonblocking listener; a `dual_stack` IPv6 socket accepts IPv4 too.
pub(in crate::net) fn bind_listener(
    at: SocketAddr,
    backlog: u32,
    dual_stack: bool,
) -> io::Result<TcpListener> {
    // Lets a restarted server bind while connections of the old one are in TIME_WAIT.
    let socket = bind_socket(at, libc::SOCK_STREAM, dual_stack, true)?;
    // Accepted sockets inherit it: a write to a closed peer fails instead of raising SIGPIPE.
    #[cfg(target_vendor = "apple")]
    set_option(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_NOSIGPIPE, 1)?;
    let backlog = libc::c_int::try_from(backlog).unwrap_or(libc::c_int::MAX);
    // SAFETY: the descriptor is an open, bound socket.
    check(unsafe { libc::listen(socket.as_raw_fd(), backlog) })?;
    let listener = TcpListener::from(socket);
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// Binds a nonblocking datagram socket; a `dual_stack` IPv6 socket exchanges IPv4 too.
pub(in crate::net) fn bind_datagram(at: SocketAddr, dual_stack: bool) -> io::Result<UdpSocket> {
    let socket = UdpSocket::from(bind_socket(at, libc::SOCK_DGRAM, dual_stack, false)?);
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// A new socket of `kind` bound to `at`; a `dual_stack` IPv6 socket takes IPv4 too.
fn bind_socket(
    at: SocketAddr,
    kind: libc::c_int,
    dual_stack: bool,
    reuse_address: bool,
) -> io::Result<OwnedFd> {
    #[cfg(target_vendor = "apple")]
    if dual_stack && at.port() == 0 {
        let socket = bind_free_port(at, kind)?;
        // Set only once bound, as it would let the bind pass over a port an IPv4 socket holds.
        if reuse_address {
            set_option(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_REUSEADDR, 1)?;
        }
        return Ok(socket);
    }
    bind_once(at, kind, dual_stack, reuse_address)
}

fn bind_once(
    at: SocketAddr,
    kind: libc::c_int,
    dual_stack: bool,
    reuse_address: bool,
) -> io::Result<OwnedFd> {
    let socket = new_socket(at, kind)?;
    let fd = socket.as_raw_fd();
    if reuse_address {
        set_option(fd, libc::SOL_SOCKET, libc::SO_REUSEADDR, 1)?;
    }
    if dual_stack {
        set_option(fd, libc::IPPROTO_IPV6, libc::IPV6_V6ONLY, 0)?;
    }
    let (address, length) = socket_address(at);
    // SAFETY: `address` is a valid socket address of `length` bytes for the socket's family.
    check(unsafe { libc::bind(fd, (&raw const address).cast(), length) })?;
    Ok(socket)
}

/// The attempts to find a port that both families have free.
#[cfg(target_vendor = "apple")]
const FREE_PORT_ATTEMPTS: usize = 64;

/// Binds a dual-stack socket to a port no socket of either family holds. macOS may give a
/// dual-stack socket bound to port 0 a port that an IPv4-only socket holds (on `127.0.0.1`,
/// say), and the IPv4 peers of the port then reach that socket. So an IPv4 socket takes a free
/// port first, and the dual-stack socket binds to it without `SO_REUSEADDR`, which fails if a
/// socket of either family holds the port by then; another port is tried.
#[cfg(target_vendor = "apple")]
fn bind_free_port(at: SocketAddr, kind: libc::c_int) -> io::Result<OwnedFd> {
    let any_ipv4 = SocketAddr::new(std::net::Ipv4Addr::UNSPECIFIED.into(), 0);
    let mut in_use = None;
    for _ in 0..FREE_PORT_ATTEMPTS {
        let probe = match bind_once(any_ipv4, kind, false, false) {
            Ok(probe) => probe,
            // Without IPv4 the OS has only the one family to choose from.
            Err(err) if err.raw_os_error() == Some(libc::EAFNOSUPPORT) => {
                return bind_once(at, kind, true, false);
            }
            Err(err) => return Err(err),
        };
        let mut port_at = at;
        port_at.set_port(local_port(probe.as_raw_fd())?);
        drop(probe);
        match bind_once(port_at, kind, true, false) {
            Err(err) if err.kind() == io::ErrorKind::AddrInUse => in_use = Some(err),
            result => return result,
        }
    }
    Err(in_use.expect("the attempts are more than none and each found the port in use"))
}

/// The port a bound socket has.
#[cfg(target_vendor = "apple")]
fn local_port(fd: RawFd) -> io::Result<u16> {
    let address = local_address(fd)?;
    let port = match libc::c_int::from(address.ss_family) {
        // SAFETY: the OS wrote a sockaddr_in for an IPv4 socket.
        libc::AF_INET => unsafe { (*(&raw const address).cast::<libc::sockaddr_in>()).sin_port },
        // SAFETY: the OS wrote a sockaddr_in6 for an IPv6 socket.
        libc::AF_INET6 => unsafe { (*(&raw const address).cast::<libc::sockaddr_in6>()).sin6_port },
        _ => return Err(io::Error::from(io::ErrorKind::InvalidInput)),
    };
    Ok(u16::from_be(port))
}

/// The hop limit of an IPv6 socket's unicast or multicast datagrams.
pub(in crate::net) fn hop_limit(socket: &impl AsRawFd, multicast: bool) -> io::Result<u32> {
    let value = get_option(
        socket.as_raw_fd(),
        libc::IPPROTO_IPV6,
        hop_option(multicast),
    )?;
    Ok(super::hops_or_default(value, multicast))
}

/// Sets the hop limit of an IPv6 socket's unicast or multicast datagrams.
pub(in crate::net) fn set_hop_limit(
    socket: &impl AsRawFd,
    multicast: bool,
    hops: u32,
) -> io::Result<()> {
    set_option(
        socket.as_raw_fd(),
        libc::IPPROTO_IPV6,
        hop_option(multicast),
        signed(hops),
    )
}

fn hop_option(multicast: bool) -> libc::c_int {
    if multicast {
        libc::IPV6_MULTICAST_HOPS
    } else {
        libc::IPV6_UNICAST_HOPS
    }
}

/// Joins or leaves a multicast group on the interface with the given index (RFC 3678), for
/// IPv4, where std takes an interface address instead.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_vendor = "apple",
))]
pub(in crate::net) fn change_group_by_index(
    socket: &impl AsRawFd,
    group: IpAddr,
    interface: u32,
    join: bool,
) -> io::Result<()> {
    let level = match group {
        IpAddr::V4(_) => libc::IPPROTO_IP,
        IpAddr::V6(_) => libc::IPPROTO_IPV6,
    };
    let name = if join {
        libc::MCAST_JOIN_GROUP
    } else {
        libc::MCAST_LEAVE_GROUP
    };
    let request = libc::group_req {
        gr_interface: interface,
        gr_group: socket_address(SocketAddr::new(group, 0)).0,
    };
    // SAFETY: `request` is a group_req, the value MCAST_JOIN_GROUP and MCAST_LEAVE_GROUP take.
    check(unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            level,
            name,
            (&raw const request).cast(),
            size_of::<libc::group_req>() as libc::socklen_t,
        )
    })
    .map(drop)
}

/// This OS has no RFC 3678 group requests in libc.
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_vendor = "apple",
)))]
pub(in crate::net) fn change_group_by_index(
    _socket: &impl AsRawFd,
    _group: IpAddr,
    _interface: u32,
    _join: bool,
) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "an interface index for IPv4 groups is not available on this OS",
    ))
}

/// Receives one datagram; a longer one is cut to the buffer.
pub(in crate::net) fn recv_from(
    socket: &mio::net::UdpSocket,
    buffer: &mut [u8],
) -> io::Result<(usize, SocketAddr)> {
    socket.recv_from(buffer)
}

/// Unix reports a peer's closed port on connected sockets only, which is what the caller wants.
pub(in crate::net) fn report_closed_ports(
    _socket: &mio::net::UdpSocket,
    _on: bool,
) -> io::Result<()> {
    Ok(())
}

fn new_socket(at: SocketAddr, kind: libc::c_int) -> io::Result<OwnedFd> {
    let family = match at {
        SocketAddr::V4(_) => libc::AF_INET,
        SocketAddr::V6(_) => libc::AF_INET6,
    };
    socket_in_family(family, kind)
}

pub(in crate::net) fn socket_in_family(
    family: libc::c_int,
    kind: libc::c_int,
) -> io::Result<OwnedFd> {
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
    let kind = kind | libc::SOCK_CLOEXEC;
    // SAFETY: plain socket creation; the result is checked before taking ownership.
    let fd = check(unsafe { libc::socket(family, kind, 0) })?;
    // SAFETY: `fd` is a new descriptor nobody else owns.
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "freebsd")))]
    // SAFETY: the descriptor is open and owned by `socket`.
    check(unsafe { libc::fcntl(socket.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
    Ok(socket)
}

/// Reads an option of a connected stream.
pub(in crate::net) fn stream_option(
    stream: &impl AsRawFd,
    option: SocketOption,
) -> io::Result<SocketOptionValue> {
    let fd = stream.as_raw_fd();
    Ok(match option {
        SocketOption::NoDelay => {
            SocketOptionValue::NoDelay(get_option(fd, libc::IPPROTO_TCP, libc::TCP_NODELAY)? != 0)
        }
        SocketOption::KeepAlive => SocketOptionValue::KeepAlive(
            if get_option(fd, libc::SOL_SOCKET, libc::SO_KEEPALIVE)? == 0 {
                None
            } else {
                Some(unsigned(get_option(
                    fd,
                    libc::IPPROTO_TCP,
                    keep_alive_idle()?,
                )?))
            },
        ),
        SocketOption::SendBufferSize => SocketOptionValue::SendBufferSize(unsigned(get_option(
            fd,
            libc::SOL_SOCKET,
            libc::SO_SNDBUF,
        )?)),
        SocketOption::ReceiveBufferSize => SocketOptionValue::ReceiveBufferSize(unsigned(
            get_option(fd, libc::SOL_SOCKET, libc::SO_RCVBUF)?,
        )),
        SocketOption::Broadcast
        | SocketOption::Ttl
        | SocketOption::MulticastTtl
        | SocketOption::MulticastLoopback => return Err(not_for_streams()),
    })
}

/// Sets an option of a connected stream.
pub(in crate::net) fn set_stream_option(
    stream: &impl AsRawFd,
    value: SocketOptionValue,
) -> io::Result<()> {
    let fd = stream.as_raw_fd();
    match value {
        SocketOptionValue::NoDelay(on) => set_option(
            fd,
            libc::IPPROTO_TCP,
            libc::TCP_NODELAY,
            libc::c_int::from(on),
        ),
        SocketOptionValue::KeepAlive(None) => {
            set_option(fd, libc::SOL_SOCKET, libc::SO_KEEPALIVE, 0)
        }
        SocketOptionValue::KeepAlive(Some(seconds)) => {
            set_option(fd, libc::IPPROTO_TCP, keep_alive_idle()?, signed(seconds))?;
            set_option(fd, libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1)
        }
        SocketOptionValue::SendBufferSize(bytes) => {
            set_option(fd, libc::SOL_SOCKET, libc::SO_SNDBUF, signed(bytes))
        }
        SocketOptionValue::ReceiveBufferSize(bytes) => {
            set_option(fd, libc::SOL_SOCKET, libc::SO_RCVBUF, signed(bytes))
        }
        SocketOptionValue::Broadcast(_)
        | SocketOptionValue::Ttl(_)
        | SocketOptionValue::MulticastTtl(_)
        | SocketOptionValue::MulticastLoopback(_) => Err(not_for_streams()),
    }
}

fn not_for_streams() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "the option is not available on streams",
    )
}

/// The TCP option for the idle seconds before the first keep-alive probe.
fn keep_alive_idle() -> io::Result<libc::c_int> {
    #[cfg(target_vendor = "apple")]
    return Ok(libc::TCP_KEEPALIVE);
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "illumos",
        target_os = "solaris",
    ))]
    return Ok(libc::TCP_KEEPIDLE);
    #[allow(unreachable_code)]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the keep-alive time is not available on this OS",
    ))
}

fn unsigned(value: libc::c_int) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn signed(value: u32) -> libc::c_int {
    libc::c_int::try_from(value).unwrap_or(libc::c_int::MAX)
}

fn get_option(fd: RawFd, level: libc::c_int, name: libc::c_int) -> io::Result<libc::c_int> {
    let mut value: libc::c_int = 0;
    let mut length = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: `value` has room for the c_int the options read here hold, and `length` says so.
    check(unsafe { libc::getsockopt(fd, level, name, (&raw mut value).cast(), &raw mut length) })
        .map_err(unsupported_option)?;
    Ok(value)
}

fn set_option(
    fd: RawFd,
    level: libc::c_int,
    name: libc::c_int,
    value: libc::c_int,
) -> io::Result<()> {
    // SAFETY: the value is a c_int, the size the options set here expect.
    check(unsafe {
        libc::setsockopt(
            fd,
            level,
            name,
            (&raw const value).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    })
    .map(drop)
    .map_err(unsupported_option)
}

/// An option the OS does not know is `Unsupported` (`ENotSupportedException`).
fn unsupported_option(err: io::Error) -> io::Error {
    if err.raw_os_error() == Some(libc::ENOPROTOOPT) {
        io::Error::new(io::ErrorKind::Unsupported, err)
    } else {
        err
    }
}

fn socket_address(at: SocketAddr) -> (libc::sockaddr_storage, libc::socklen_t) {
    // SAFETY: all-zero bytes are a valid sockaddr_storage.
    let mut storage: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    let length = match at {
        SocketAddr::V4(v4) => {
            // SAFETY: sockaddr_storage is large enough and aligned for sockaddr_in.
            let address = unsafe { &mut *(&raw mut storage).cast::<libc::sockaddr_in>() };
            address.sin_family = libc::AF_INET as libc::sa_family_t;
            address.sin_port = v4.port().to_be();
            address.sin_addr.s_addr = u32::from_ne_bytes(v4.ip().octets());
            size_of::<libc::sockaddr_in>()
        }
        SocketAddr::V6(v6) => {
            // SAFETY: sockaddr_storage is large enough and aligned for sockaddr_in6.
            let address = unsafe { &mut *(&raw mut storage).cast::<libc::sockaddr_in6>() };
            address.sin6_family = libc::AF_INET6 as libc::sa_family_t;
            address.sin6_port = v6.port().to_be();
            address.sin6_addr.s6_addr = v6.ip().octets();
            address.sin6_flowinfo = v6.flowinfo();
            address.sin6_scope_id = v6.scope_id();
            size_of::<libc::sockaddr_in6>()
        }
    };
    (storage, length as libc::socklen_t)
}

pub(in crate::net) fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

/// Whether `number` is an open listening stream socket (`docs/spec/stdlib/Puy.Net.Sockets/README.md`
/// 5.7). Only queries the descriptor.
pub(in crate::net) fn is_listening_stream(number: u64) -> bool {
    let Ok(fd) = RawFd::try_from(number) else {
        return false;
    };
    // A closed or foreign descriptor fails these queries; neither takes or changes it.
    get_option(fd, libc::SOL_SOCKET, libc::SO_TYPE).is_ok_and(|kind| kind == libc::SOCK_STREAM)
        // macOS cannot report SO_ACCEPTCONN (ENOPROTOOPT): the other checks decide there.
        && match get_option(fd, libc::SOL_SOCKET, libc::SO_ACCEPTCONN) {
            Ok(on) => on != 0,
            Err(err) => err.kind() == io::ErrorKind::Unsupported,
        }
        && local_family(fd)
            .is_some_and(|family| family == libc::AF_INET || family == libc::AF_INET6)
}

/// The address family a socket is bound in (`getsockname`); `None` when the query fails.
fn local_family(fd: RawFd) -> Option<libc::c_int> {
    let address = local_address(fd).ok()?;
    Some(libc::c_int::from(address.ss_family))
}

/// The address a socket is bound to (`getsockname`).
fn local_address(fd: RawFd) -> io::Result<libc::sockaddr_storage> {
    // SAFETY: all-zero bytes are a valid sockaddr_storage.
    let mut address: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    let mut length = size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    // SAFETY: `address` has room for any socket address, and `length` says so.
    check(unsafe { libc::getsockname(fd, (&raw mut address).cast(), &raw mut length) })?;
    Ok(address)
}

/// Takes the listener a parent passed as `number`, so that this process's children do not
/// inherit it, nonblocking.
///
/// # Safety
///
/// `number` must be an open descriptor that nothing else in the process owns.
pub(in crate::net) unsafe fn own_passed_listener(number: u64) -> io::Result<TcpListener> {
    let fd = RawFd::try_from(number).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: the caller hands the descriptor over.
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: the descriptor is open and owned by `socket`.
    check(unsafe { libc::fcntl(socket.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) })?;
    let listener = TcpListener::from(socket);
    listener.set_nonblocking(true)?;
    Ok(listener)
}
