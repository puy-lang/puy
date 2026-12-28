//! Windows sockets through WinSock: the listener's backlog and dual-stack binding, the options
//! of a connected stream, and of a datagram socket.

use std::io;
use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpListener, UdpSocket};
use std::os::windows::io::{AsRawSocket, FromRawSocket, OwnedSocket};
use std::ptr::{null, null_mut};
use std::sync::Once;

use puy_host::{SocketOption, SocketOptionValue};
use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::Networking::WinSock::{
    ADDRESS_FAMILY, AF_INET, AF_INET6, GROUP_REQ, INVALID_SOCKET, IPPROTO_IP, IPPROTO_IPV6,
    IPPROTO_TCP, IPPROTO_UDP, IPV6_MULTICAST_HOPS, IPV6_UNICAST_HOPS, IPV6_V6ONLY,
    MCAST_JOIN_GROUP, MCAST_LEAVE_GROUP, SIO_UDP_CONNRESET, SO_ACCEPTCONN, SO_KEEPALIVE, SO_RCVBUF,
    SO_SNDBUF, SO_TYPE, SOCK_DGRAM, SOCK_STREAM, SOCKADDR_IN, SOCKADDR_IN6, SOCKADDR_STORAGE,
    SOCKET, SOCKET_ERROR, SOL_SOCKET, TCP_KEEPIDLE, TCP_NODELAY, WINSOCK_SOCKET_TYPE,
    WSA_FLAG_NO_HANDLE_INHERIT, WSA_FLAG_OVERLAPPED, WSADATA, WSAEAFNOSUPPORT, WSAEMSGSIZE,
    WSAENOPROTOOPT, WSAGetLastError, WSAIoctl, WSASocketW, WSAStartup, accept, bind, getsockname,
    getsockopt, listen, recvfrom, setsockopt,
};

/// The OS error of creating an IPv6 socket on a system without IPv6.
pub(in crate::net) const ADDRESS_FAMILY_NOT_SUPPORTED: i32 = WSAEAFNOSUPPORT;

/// Binds a nonblocking listener; a `dual_stack` IPv6 socket accepts IPv4 too.
/// Windows' `SO_REUSEADDR` would let other processes take the port, so it is not set.
pub(in crate::net) fn bind_listener(
    at: SocketAddr,
    backlog: u32,
    dual_stack: bool,
) -> io::Result<TcpListener> {
    let socket = new_socket(at, SOCK_STREAM)?;
    if dual_stack {
        set_option(raw(&socket), IPPROTO_IPV6, IPV6_V6ONLY, 0)?;
    }
    let (address, length) = socket_address(at);
    // SAFETY: `address` is a valid socket address of `length` bytes for the socket's family.
    check(unsafe { bind(raw(&socket), (&raw const address).cast(), length) })?;
    let backlog = i32::try_from(backlog).unwrap_or(i32::MAX);
    // SAFETY: the socket is open and bound.
    check(unsafe { listen(raw(&socket), backlog) })?;
    let listener = TcpListener::from(socket);
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// Binds a nonblocking datagram socket; a `dual_stack` IPv6 socket exchanges IPv4 too.
pub(in crate::net) fn bind_datagram(at: SocketAddr, dual_stack: bool) -> io::Result<UdpSocket> {
    let socket = new_socket(at, SOCK_DGRAM)?;
    if dual_stack {
        set_option(raw(&socket), IPPROTO_IPV6, IPV6_V6ONLY, 0)?;
    }
    let (address, length) = socket_address(at);
    // SAFETY: `address` is a valid socket address of `length` bytes for the socket's family.
    check(unsafe { bind(raw(&socket), (&raw const address).cast(), length) })?;
    let socket = UdpSocket::from(socket);
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// The hop limit of an IPv6 socket's unicast or multicast datagrams.
pub(in crate::net) fn hop_limit(socket: &impl AsRawSocket, multicast: bool) -> io::Result<u32> {
    let value = get_option(raw(socket), IPPROTO_IPV6, hop_option(multicast))?;
    Ok(super::hops_or_default(value, multicast))
}

/// Sets the hop limit of an IPv6 socket's unicast or multicast datagrams.
pub(in crate::net) fn set_hop_limit(
    socket: &impl AsRawSocket,
    multicast: bool,
    hops: u32,
) -> io::Result<()> {
    set_option(
        raw(socket),
        IPPROTO_IPV6,
        hop_option(multicast),
        signed(hops),
    )
}

fn hop_option(multicast: bool) -> i32 {
    if multicast {
        IPV6_MULTICAST_HOPS
    } else {
        IPV6_UNICAST_HOPS
    }
}

/// Joins or leaves a multicast group on the interface with the given index (RFC 3678), for
/// IPv4, where std takes an interface address instead.
pub(in crate::net) fn change_group_by_index(
    socket: &impl AsRawSocket,
    group: IpAddr,
    interface: u32,
    join: bool,
) -> io::Result<()> {
    let level = match group {
        IpAddr::V4(_) => IPPROTO_IP,
        IpAddr::V6(_) => IPPROTO_IPV6,
    };
    let name = if join {
        MCAST_JOIN_GROUP
    } else {
        MCAST_LEAVE_GROUP
    };
    let request = GROUP_REQ {
        gr_interface: interface,
        gr_group: socket_address(SocketAddr::new(group, 0)).0,
    };
    // SAFETY: `request` is a GROUP_REQ, the value MCAST_JOIN_GROUP and MCAST_LEAVE_GROUP take.
    check(unsafe {
        setsockopt(
            raw(socket),
            level,
            name as i32,
            (&raw const request).cast(),
            size_of::<GROUP_REQ>() as i32,
        )
    })
}

/// Receives one datagram; a longer one is cut to the buffer. std reports a cut datagram as an
/// error and drops its source, so this calls WinSock directly.
pub(in crate::net) fn recv_from(
    socket: &impl AsRawSocket,
    buffer: &mut [u8],
) -> io::Result<(usize, SocketAddr)> {
    // SAFETY: all-zero bytes are a valid SOCKADDR_STORAGE.
    let mut from: SOCKADDR_STORAGE = unsafe { std::mem::zeroed() };
    let mut length = size_of::<SOCKADDR_STORAGE>() as i32;
    let capacity = i32::try_from(buffer.len()).unwrap_or(i32::MAX);
    // SAFETY: `buffer` has `capacity` writable bytes and `from` has room for `length` bytes.
    let received = unsafe {
        recvfrom(
            raw(socket),
            buffer.as_mut_ptr(),
            capacity,
            0,
            (&raw mut from).cast(),
            &raw mut length,
        )
    };
    let count = if received == SOCKET_ERROR {
        // SAFETY: reads the calling thread's last Winsock error.
        match unsafe { WSAGetLastError() } {
            // The datagram filled the buffer and the rest was dropped.
            WSAEMSGSIZE => buffer.len(),
            code => return Err(io::Error::from_raw_os_error(code)),
        }
    } else {
        usize::try_from(received).unwrap_or(0)
    };
    Ok((count, decode_address(&from)?))
}

/// Turns on or off WinSock's report of a peer's closed port (`SIO_UDP_CONNRESET`). Without
/// it, an unconnected socket's receive fails after a send to a closed port.
pub(in crate::net) fn report_closed_ports(socket: &impl AsRawSocket, on: bool) -> io::Result<()> {
    let value = i32::from(on);
    let mut returned = 0u32;
    // SAFETY: the input is the BOOL SIO_UDP_CONNRESET takes; there is no output or overlap.
    check(unsafe {
        WSAIoctl(
            raw(socket),
            SIO_UDP_CONNRESET,
            (&raw const value).cast(),
            size_of::<i32>() as u32,
            null_mut(),
            0,
            &raw mut returned,
            null_mut(),
            None,
        )
    })
}

pub(in crate::net) fn decode_address(storage: &SOCKADDR_STORAGE) -> io::Result<SocketAddr> {
    match storage.ss_family {
        AF_INET => {
            // SAFETY: the family says the storage holds a SOCKADDR_IN.
            let address = unsafe { &*(&raw const *storage).cast::<SOCKADDR_IN>() };
            // SAFETY: every bit pattern of the union is a valid address.
            let ip = Ipv4Addr::from(unsafe { address.sin_addr.S_un.S_addr }.to_ne_bytes());
            Ok(SocketAddr::new(ip.into(), u16::from_be(address.sin_port)))
        }
        AF_INET6 => {
            // SAFETY: the family says the storage holds a SOCKADDR_IN6.
            let address = unsafe { &*(&raw const *storage).cast::<SOCKADDR_IN6>() };
            // SAFETY: every bit pattern of the unions is a valid address and scope.
            let (ip, scope) =
                unsafe { (address.sin6_addr.u.Byte, address.Anonymous.sin6_scope_id) };
            Ok(SocketAddr::V6(SocketAddrV6::new(
                Ipv6Addr::from(ip),
                u16::from_be(address.sin6_port),
                address.sin6_flowinfo,
                scope,
            )))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the address has an unknown family",
        )),
    }
}

/// Reads an option of a connected stream.
pub(in crate::net) fn stream_option(
    stream: &impl AsRawSocket,
    option: SocketOption,
) -> io::Result<SocketOptionValue> {
    let socket = raw(stream);
    Ok(match option {
        SocketOption::NoDelay => {
            SocketOptionValue::NoDelay(get_option(socket, IPPROTO_TCP, TCP_NODELAY)? != 0)
        }
        SocketOption::KeepAlive => {
            SocketOptionValue::KeepAlive(if get_option(socket, SOL_SOCKET, SO_KEEPALIVE)? == 0 {
                None
            } else {
                Some(unsigned(get_option(socket, IPPROTO_TCP, TCP_KEEPIDLE)?))
            })
        }
        SocketOption::SendBufferSize => {
            SocketOptionValue::SendBufferSize(unsigned(get_option(socket, SOL_SOCKET, SO_SNDBUF)?))
        }
        SocketOption::ReceiveBufferSize => SocketOptionValue::ReceiveBufferSize(unsigned(
            get_option(socket, SOL_SOCKET, SO_RCVBUF)?,
        )),
        SocketOption::Broadcast
        | SocketOption::Ttl
        | SocketOption::MulticastTtl
        | SocketOption::MulticastLoopback => return Err(not_for_streams()),
    })
}

/// Sets an option of a connected stream.
pub(in crate::net) fn set_stream_option(
    stream: &impl AsRawSocket,
    value: SocketOptionValue,
) -> io::Result<()> {
    let socket = raw(stream);
    match value {
        SocketOptionValue::NoDelay(on) => {
            set_option(socket, IPPROTO_TCP, TCP_NODELAY, i32::from(on))
        }
        SocketOptionValue::KeepAlive(None) => set_option(socket, SOL_SOCKET, SO_KEEPALIVE, 0),
        SocketOptionValue::KeepAlive(Some(seconds)) => {
            set_option(socket, IPPROTO_TCP, TCP_KEEPIDLE, signed(seconds))?;
            set_option(socket, SOL_SOCKET, SO_KEEPALIVE, 1)
        }
        SocketOptionValue::SendBufferSize(bytes) => {
            set_option(socket, SOL_SOCKET, SO_SNDBUF, signed(bytes))
        }
        SocketOptionValue::ReceiveBufferSize(bytes) => {
            set_option(socket, SOL_SOCKET, SO_RCVBUF, signed(bytes))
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

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn get_option(socket: SOCKET, level: i32, name: i32) -> io::Result<i32> {
    let mut value: i32 = 0;
    let mut length = size_of::<i32>() as i32;
    // SAFETY: `value` has room for the DWORD (or smaller BOOL) the options read here hold, and
    // `length` says so.
    check(unsafe {
        getsockopt(
            socket,
            level,
            name,
            (&raw mut value).cast(),
            &raw mut length,
        )
    })
    .map_err(unsupported_option)?;
    Ok(value)
}

fn set_option(socket: SOCKET, level: i32, name: i32, value: i32) -> io::Result<()> {
    // SAFETY: the socket is open and the value is the DWORD the options set here expect.
    check(unsafe {
        setsockopt(
            socket,
            level,
            name,
            (&raw const value).cast(),
            size_of::<i32>() as i32,
        )
    })
    .map_err(unsupported_option)
}

/// An option the OS does not know is `Unsupported` (`ENotSupportedException`).
fn unsupported_option(err: io::Error) -> io::Error {
    if err.raw_os_error() == Some(WSAENOPROTOOPT) {
        io::Error::new(io::ErrorKind::Unsupported, err)
    } else {
        err
    }
}

pub(in crate::net) fn raw(socket: &impl AsRawSocket) -> SOCKET {
    socket.as_raw_socket() as SOCKET
}

fn new_socket(at: SocketAddr, kind: WINSOCK_SOCKET_TYPE) -> io::Result<OwnedSocket> {
    let family = match at {
        SocketAddr::V4(_) => AF_INET,
        SocketAddr::V6(_) => AF_INET6,
    };
    let protocol = if kind == SOCK_DGRAM {
        IPPROTO_UDP
    } else {
        IPPROTO_TCP
    };
    socket_in_family(family, kind, protocol)
}

/// Starts Winsock once for the process. The result is not checked: after a failure, the next
/// socket call fails with WSANOTINITIALISED, an `io::Error`.
fn startup() {
    static STARTUP: Once = Once::new();
    STARTUP.call_once(|| {
        // SAFETY: all-zero bytes are a valid WSADATA.
        let mut data: WSADATA = unsafe { std::mem::zeroed() };
        // SAFETY: `data` is a valid WSADATA for the call to fill. Winsock counts startups, and
        // the runtime keeps this one for the life of the process.
        unsafe { WSAStartup(0x202, &mut data) };
    });
}

/// Whether `number` is an open listening stream socket (`docs/spec/stdlib/Puy.Net.Sockets/README.md`
/// 5.7). Only queries the socket.
pub(in crate::net) fn is_listening_stream(number: u64) -> bool {
    startup();
    let Ok(socket) = SOCKET::try_from(number) else {
        return false;
    };
    // A closed handle or one that is not a socket fails these queries; neither changes it.
    get_option(socket, SOL_SOCKET, SO_TYPE).is_ok_and(|kind| kind == SOCK_STREAM)
        && get_option(socket, SOL_SOCKET, SO_ACCEPTCONN).is_ok_and(|on| on != 0)
        && local_family(socket).is_some_and(|family| family == AF_INET || family == AF_INET6)
}

/// The address family a socket is bound in (`getsockname`); `None` when the query fails.
fn local_family(socket: SOCKET) -> Option<ADDRESS_FAMILY> {
    // SAFETY: all-zero bytes are a valid SOCKADDR_STORAGE.
    let mut address: SOCKADDR_STORAGE = unsafe { std::mem::zeroed() };
    let mut length = size_of::<SOCKADDR_STORAGE>() as i32;
    // SAFETY: `address` has room for any socket address, and `length` says so.
    check(unsafe { getsockname(socket, (&raw mut address).cast(), &raw mut length) }).ok()?;
    Some(address.ss_family)
}

/// Takes the listener a parent passed as `number`, so that this process's children do not
/// inherit it, nonblocking.
///
/// # Safety
///
/// `number` must be an open socket that nothing else in the process owns.
pub(in crate::net) unsafe fn own_passed_listener(number: u64) -> io::Result<TcpListener> {
    // SAFETY: the caller hands the socket over.
    let socket = unsafe { OwnedSocket::from_raw_socket(number) };
    // SAFETY: the socket is open and owned by `socket`; a socket is a handle.
    if unsafe { SetHandleInformation(socket.as_raw_socket() as HANDLE, HANDLE_FLAG_INHERIT, 0) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    let listener = TcpListener::from(socket);
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub(in crate::net) fn socket_in_family(
    family: u16,
    kind: WINSOCK_SOCKET_TYPE,
    protocol: i32,
) -> io::Result<OwnedSocket> {
    startup();
    // SAFETY: plain socket creation; the result is checked before taking ownership.
    let socket = unsafe {
        WSASocketW(
            family.into(),
            kind,
            protocol,
            null(),
            0,
            WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT,
        )
    };
    owned_socket(socket)
}

/// Accepts a connection without asking WinSock for a peer address.
pub(in crate::net) fn accept_socket(listener: &impl AsRawSocket) -> io::Result<OwnedSocket> {
    // SAFETY: the listener is open; null pointers tell WinSock to skip the peer address.
    let socket = unsafe { accept(raw(listener), null_mut(), null_mut()) };
    owned_socket(socket)
}

fn owned_socket(socket: SOCKET) -> io::Result<OwnedSocket> {
    if socket == INVALID_SOCKET {
        return Err(last_error());
    }
    // SAFETY: `socket` is a new socket nobody else owns.
    Ok(unsafe { OwnedSocket::from_raw_socket(socket as _) })
}

fn socket_address(at: SocketAddr) -> (SOCKADDR_STORAGE, i32) {
    // SAFETY: all-zero bytes are a valid SOCKADDR_STORAGE.
    let mut storage: SOCKADDR_STORAGE = unsafe { std::mem::zeroed() };
    let length = match at {
        SocketAddr::V4(v4) => {
            // SAFETY: SOCKADDR_STORAGE is large enough and aligned for SOCKADDR_IN.
            let address = unsafe { &mut *(&raw mut storage).cast::<SOCKADDR_IN>() };
            address.sin_family = AF_INET;
            address.sin_port = v4.port().to_be();
            address.sin_addr.S_un.S_addr = u32::from_ne_bytes(v4.ip().octets());
            size_of::<SOCKADDR_IN>()
        }
        SocketAddr::V6(v6) => {
            // SAFETY: SOCKADDR_STORAGE is large enough and aligned for SOCKADDR_IN6.
            let address = unsafe { &mut *(&raw mut storage).cast::<SOCKADDR_IN6>() };
            address.sin6_family = AF_INET6;
            address.sin6_port = v6.port().to_be();
            address.sin6_addr.u.Byte = v6.ip().octets();
            address.sin6_flowinfo = v6.flowinfo();
            address.Anonymous.sin6_scope_id = v6.scope_id();
            size_of::<SOCKADDR_IN6>()
        }
    };
    (storage, length as i32)
}

pub(in crate::net) fn check(result: i32) -> io::Result<()> {
    if result == SOCKET_ERROR {
        Err(last_error())
    } else {
        Ok(())
    }
}

fn last_error() -> io::Error {
    // SAFETY: reads the calling thread's last Winsock error.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}
