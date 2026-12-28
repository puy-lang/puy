use std::cell::Cell;
use std::net::{IpAddr, SocketAddr};
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use crate::handle::os_handle_unsupported;
use crate::{
    HostError, HostErrorKind, HostFuture, IoBackend, OsHandleSource, OwnedOsHandle, SharedBytes,
};

/// Directions of I/O readiness (`docs/design/net.md` 9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Readiness {
    /// A read (or an accept, or a receive) would not wait.
    pub read: bool,
    /// A write (or a send) would not wait.
    pub write: bool,
}

impl Readiness {
    /// No direction.
    pub const NONE: Readiness = Readiness {
        read: false,
        write: false,
    };

    /// Whether no direction is set.
    pub fn is_empty(self) -> bool {
        !(self.read || self.write)
    }

    /// The directions set in both.
    pub fn and(self, other: Readiness) -> Readiness {
        Readiness {
            read: self.read && other.read,
            write: self.write && other.write,
        }
    }
}

/// The readiness of a handle, as `TPoll` waits for it (`docs/design/net.md` 9.3: with the
/// registration the handle has in the isolate's reactor). It refers to the handle without
/// keeping it open.
pub trait PollSource {
    /// Whether the handle is closed.
    fn is_closed(&self) -> bool;

    /// Which directions of `wanted` (not empty) are ready, without consuming data. A closed
    /// handle, a peer that is gone and a pending error report all of `wanted`. `Pending` keeps
    /// the waker of `cx` until a direction of `wanted` may have become ready or the handle is
    /// closed; other tasks may keep theirs at the same time.
    fn poll_ready(&self, cx: &mut Context<'_>, wanted: Readiness) -> Poll<Readiness>;

    /// The OS handle, for a wait set of a backend other than the reactor's ([`PollSets`]);
    /// `None` when the handle is closed or this host has no OS handle for it.
    fn poll_handle(&self) -> Option<PollHandle> {
        None
    }

    /// `Ready` once the handle is closed. `Pending` keeps the waker of `cx` until the handle is
    /// closed. A source with a [`PollSource::poll_handle`] must override it; the default only
    /// sees a handle that is closed already.
    fn poll_closed(&self, cx: &mut Context<'_>) -> Poll<()> {
        let _ = cx;
        if self.is_closed() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }

    /// Drops the waker a [`PollSource::poll_closed`] kept, if it will wake `waker`'s task (a
    /// wait that ended).
    fn forget_closed(&self, waker: &Waker) {
        let _ = waker;
    }
}

/// An OS handle as a wait set of a backend other than the reactor's sees it
/// (`docs/design/net.md` 9.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollHandle {
    /// A Unix file descriptor.
    Fd(i32),
    /// A Windows socket.
    Socket(u64),
    /// A Windows handle that is not a socket (a pipe): only the reactor waits on it.
    WindowsHandle,
}

/// Wait sets of a backend other than the reactor's, for `TPoll` (`docs/design/net.md` 9.3).
/// A set is made for each wait and waits on a thread of its own pool, so that the OS's wait
/// does not hold up the isolate's thread.
pub trait PollSets {
    /// Whether sets of `backend` (not the reactor's, never `Unavailable`) can be made here: an
    /// `Unsupported` error whose message completes "the X backend " when not.
    fn check_backend(&self, backend: IoBackend) -> Result<(), HostError>;

    /// Whether a set of `backend` can wait on all of `entries` (the registrations as they would
    /// be, without the ones with no direction): the error of the first it cannot.
    fn check(
        &self,
        backend: IoBackend,
        entries: &[(PollHandle, Readiness)],
    ) -> Result<(), HostError>;

    /// Which directions of each entry are ready, in the order of `entries`: all its directions
    /// for a closed one, none for one with no direction. With `block`, waits in a set of
    /// `backend` until one is ready or closed, re-checking with the OS without waiting after
    /// each wake; dropping the future wakes the OS's wait and discards it.
    fn wait(
        &mut self,
        backend: IoBackend,
        entries: Vec<(Rc<dyn PollSource>, Readiness)>,
        block: bool,
    ) -> HostFuture<Vec<Readiness>>;
}

/// The poll source of a handle that has none on this host.
fn no_poll_source() -> Option<Rc<dyn PollSource>> {
    None
}

/// Network operations available to an isolate.
pub trait Net {
    /// The process's TLS certificate verification (`docs/design/net.md` 12.3).
    fn tls(&mut self) -> Result<Arc<dyn TlsHost>, HostError> {
        Err(HostError::unsupported("TLS is not available on this host"))
    }

    /// Resolves a host name in resolver order, without duplicates.
    /// A numeric address returns itself. An unknown name yields `HostNotFound` rather than an
    /// empty list (callers treat an empty list as `HostNotFound` too).
    fn resolve(&mut self, host: &str) -> HostFuture<Vec<IpAddr>>;

    /// Connects a TCP stream to one address. Dropping the pending future abandons the attempt
    /// and closes its socket.
    fn tcp_connect(&mut self, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
        let _ = to;
        crate::ready(Err(HostError::unsupported(
            "TCP is not available on this host",
        )))
    }

    /// Binds a TCP listener to `at` and starts listening with the given backlog. The unspecified
    /// IPv6 address (`[::]`) also accepts IPv4 where the OS allows it, and falls back to `0.0.0.0`
    /// where the OS has no IPv6. Port 0 lets the OS choose. A host with an OS has done it when
    /// this returns; a child process of the browser waits for the first process, which has the
    /// table of the ports. Dropping the pending future gives the port up.
    fn tcp_listen(&mut self, at: SocketAddr, backlog: u32) -> HostFuture<Box<dyn TcpListener>> {
        let _ = (at, backlog);
        crate::ready(Err(HostError::unsupported(
            "TCP is not available on this host",
        )))
    }

    /// Takes the listening TCP sockets the parent process passed (`TTcpListener.PassedListeners`), in
    /// the order it passed them. Only the first call in the process gets them; later calls,
    /// and a host that cannot take them, get none.
    fn take_passed_tcp_listeners(&mut self) -> Result<Vec<Box<dyn TcpListener>>, HostError> {
        Ok(Vec::new())
    }

    /// Binds a UDP socket to `at`. The unspecified IPv6 address (`[::]`) also exchanges IPv4
    /// datagrams where the OS allows it, and falls back to `0.0.0.0` where the OS has no IPv6.
    /// Port 0 lets the OS choose. The options start with the OS defaults.
    fn udp_bind(&mut self, at: SocketAddr) -> Result<Box<dyn UdpSocket>, HostError> {
        let _ = at;
        Err(HostError::unsupported("UDP is not available on this host"))
    }

    /// Connects to a Unix domain socket. Dropping the pending future closes its socket.
    fn unix_connect(&mut self, path: &str) -> HostFuture<Box<dyn UnixStream>> {
        let _ = path;
        crate::ready(Err(HostError::unsupported(
            "Unix domain sockets are not available on this system",
        )))
    }

    /// Binds a Unix domain socket and listens with the given backlog.
    fn unix_listen(
        &mut self,
        path: &str,
        backlog: u32,
    ) -> Result<Box<dyn UnixListener>, HostError> {
        let _ = (path, backlog);
        Err(HostError::unsupported(
            "Unix domain sockets are not available on this system",
        ))
    }

    /// The network interfaces of the machine (`TNetworkInterface.All`), those without an address
    /// too, in the order of their indexes. A host that cannot tell answers `Unsupported` rather
    /// than an empty list.
    fn interfaces(&mut self) -> HostFuture<Vec<NetworkInterface>> {
        crate::ready(Err(HostError::unsupported(
            "the network interfaces are not available on this host",
        )))
    }
}

/// One network interface of the machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkInterface {
    /// As the user of the OS sees it: `eth0`, or the connection name on Windows.
    pub name: String,
    pub index: u32,
    pub addresses: Vec<InterfaceAddress>,
    /// Whether it can carry traffic now, not merely whether it is enabled.
    pub is_up: bool,
    pub is_loopback: bool,
}

/// An address of a network interface with the length of its subnet's prefix in bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterfaceAddress {
    pub ip: IpAddr,
    pub prefix_length: u8,
}

/// Verifies TLS peer certificates. Shared by all isolates, which call it through the runtime's
/// pool (`docs/design/net.md` 12.3–12.4).
pub trait TlsHost: Send + Sync {
    /// Checks the server's certificate chain and name against the effective trust settings.
    fn verify_server(&self, request: &ServerVerification<'_>) -> Result<(), TlsVerifyError>;

    /// Checks a client's certificate chain for TLS client authentication against explicit roots.
    fn verify_client(&self, request: &ClientVerification<'_>) -> Result<(), TlsVerifyError>;

    /// The process-wide trust settings (`TTlsTrust.Default`), including those of the runtime
    /// settings. The same `Arc` is returned until [`TlsHost::set_default_trust`] replaces it.
    fn default_trust(&self) -> Arc<TlsTrustSettings>;

    /// Replaces the process-wide trust settings for connections created from now on
    /// (`TTlsTrust.SetDefault`). Exclusions from the runtime settings stay in effect.
    fn set_default_trust(&self, trust: TlsTrustSettings);

    /// What the process trusts, for the runtime information (requirements §9.6).
    fn trust_info(&self) -> TlsTrustInfo;
}

/// The trust the process uses (`docs/design/net.md` 12.5–12.7).
#[derive(Clone, Debug)]
pub struct TlsTrustInfo {
    /// Whether the default trust is the bundled Mozilla roots rather than the OS store.
    pub bundled_roots: bool,
    /// The version line of the bundled blocklist.
    pub blocklist_version: String,
    /// The blocklist files added by the runtime settings, in order.
    pub blocklist_files: Vec<String>,
    /// The process-wide trust settings.
    pub trust: Arc<TlsTrustSettings>,
    /// SHA-256 fingerprints of the certificates `trust` adds, in its order.
    pub added_fingerprints: Vec<[u8; 32]>,
}

/// A TLS server's peer certificates and the context in which to check them.
pub struct ServerVerification<'a> {
    /// The server's leaf certificate in DER format.
    pub end_entity: &'a [u8],
    /// The DER certificates the server sent after the leaf.
    pub intermediates: &'a [&'a [u8]],
    /// The expected DNS name or IP address literal.
    pub server_name: &'a str,
    /// The server's stapled OCSP response, if present.
    pub ocsp_response: &'a [u8],
    pub now_unix_secs: u64,
    /// The effective settings. A host may cache what it derives from them per `Arc`.
    pub trust: &'a Arc<TlsTrustSettings>,
}

/// A TLS client's peer certificates and the context in which to check them.
pub struct ClientVerification<'a> {
    /// The client's leaf certificate in DER format.
    pub end_entity: &'a [u8],
    /// The DER certificates the client sent after the leaf.
    pub intermediates: &'a [&'a [u8]],
    pub now_unix_secs: u64,
    /// The replacement certificates are the only trust anchors. Exclusions still apply.
    pub trust: &'a Arc<TlsTrustSettings>,
}

/// Changes to the default trust store (`TTlsTrust`). Certificates are DER encoded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TlsTrustSettings {
    pub added: Vec<Vec<u8>>,
    /// SHA-256 fingerprints of DER certificates.
    pub excluded_certificates: Vec<[u8; 32]>,
    /// SHA-256 fingerprints of DER SubjectPublicKeyInfo values.
    pub excluded_public_keys: Vec<[u8; 32]>,
    pub replace: Option<TlsTrustReplace>,
}

impl TlsTrustSettings {
    /// Whether these settings leave the default trust store unchanged.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The settings of a connection whose own settings `connection` apply on top of `self`
    /// (`docs/design/net.md` 12.7). Exclusions add up. A replacement in `connection` also
    /// drops the certificates `self` adds.
    pub fn layered(&self, connection: &TlsTrustSettings) -> TlsTrustSettings {
        let (added, replace) = match &connection.replace {
            Some(replace) => (connection.added.clone(), Some(replace.clone())),
            None => (
                self.added
                    .iter()
                    .chain(&connection.added)
                    .cloned()
                    .collect(),
                self.replace.clone(),
            ),
        };
        TlsTrustSettings {
            added,
            excluded_certificates: union(
                &self.excluded_certificates,
                &connection.excluded_certificates,
            ),
            excluded_public_keys: union(
                &self.excluded_public_keys,
                &connection.excluded_public_keys,
            ),
            replace,
        }
    }
}

fn union(a: &[[u8; 32]], b: &[[u8; 32]]) -> Vec<[u8; 32]> {
    let mut all = a.to_vec();
    all.extend(b.iter().filter(|hash| !a.contains(hash)));
    all
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TlsTrustReplace {
    Certificates(Vec<Vec<u8>>),
    Bundled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsVerifyError {
    pub reason: TlsFailure,
    /// SHA-256 of the certificate, when known for `Blocked` or `Excluded`.
    pub certificate: Option<[u8; 32]>,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsFailure {
    CertificateExpired,
    CertificateNotYetValid,
    UnknownIssuer,
    NameMismatch,
    Blocked,
    Excluded,
    Revoked,
    BadCertificate,
    EmptyStore,
    Other,
}

/// A connected Unix domain stream.
pub trait UnixStream: ByteStream {
    /// Shuts down the sending direction. The peer reads the end of the stream.
    fn shutdown_write(&mut self) -> Result<(), HostError>;
}

/// A Unix domain listener. Dropping it closes it and removes the socket file it created
/// if the file is still there and has the same device and inode.
pub trait UnixListener {
    /// What `TPoll` waits on, or `None` when this host cannot wait for its readiness.
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        no_poll_source()
    }

    /// The OS handle, to lend to an extension (`docs/design/net.md` 10); `None` when this host
    /// cannot.
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        None
    }

    /// Hands the OS handle over to an extension: it leaves the reactor, stays nonblocking, and
    /// this object is closed afterwards. Fails with `Unsupported` where this host cannot. The
    /// caller refuses while a pin of the handle lives ([`OsHandleSource::is_pinned`]); a host
    /// may refuse then too, as a safeguard, with any other kind.
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        Err(os_handle_unsupported())
    }

    /// Accepts the next connection. Dropping the pending future leaves queued connections for
    /// the next accept.
    fn accept(&mut self) -> HostFuture<Box<dyn UnixStream>>;
}

/// A bound UDP socket (`docs/design/net.md` 5). Dropping it closes it.
///
/// The family of the socket is that of its local address. An IPv6 socket bound to `[::]`
/// exchanges IPv4 datagrams too; their addresses are reported as IPv4. Other sockets reach
/// their own family only (`AddrNotAvailable`). Only a connected socket reports that a peer's
/// port is closed (`ConnectionRefused`, on a later send or receive).
pub trait UdpSocket {
    /// What `TPoll` waits on, or `None` when this host cannot wait for its readiness.
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        no_poll_source()
    }

    /// The OS handle, to lend to an extension (`docs/design/net.md` 10); `None` when this host
    /// cannot.
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        None
    }

    /// Hands the OS handle over to an extension: it leaves the reactor, stays nonblocking, and
    /// this object is closed afterwards. Fails with `Unsupported` where this host cannot. The
    /// caller refuses while a pin of the handle lives ([`OsHandleSource::is_pinned`]); a host
    /// may refuse then too, as a safeguard, with any other kind.
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        Err(os_handle_unsupported())
    }

    /// The bound address (with the port the OS chose for port 0).
    fn local_addr(&self) -> Result<SocketAddr, HostError>;
    /// Sets the peer: the address of [`UdpSocket::send`] and the only source received from.
    fn connect(&mut self, to: SocketAddr) -> Result<(), HostError>;
    /// Sends one datagram to `to`. A pending send dropped before it completes sends nothing.
    fn send_to(&mut self, bytes: &[u8], to: SocketAddr) -> HostFuture<()>;
    /// Sends one datagram to the peer set by [`UdpSocket::connect`].
    fn send(&mut self, bytes: &[u8]) -> HostFuture<()>;
    /// Receives one datagram with its source, cut to at most `max` bytes (which must be
    /// positive). A pending receive dropped before it completes leaves the datagram queued.
    fn recv_from(&mut self, max: usize) -> HostFuture<(Vec<u8>, SocketAddr)>;
    /// Joins a multicast group of the socket's family on the interface with the given index
    /// (0 lets the OS choose).
    fn join_multicast(&mut self, group: IpAddr, interface: u32) -> Result<(), HostError>;
    /// Leaves a group joined by [`UdpSocket::join_multicast`].
    fn leave_multicast(&mut self, group: IpAddr, interface: u32) -> Result<(), HostError>;

    /// The current value of a socket option. Options of the IP layer are those of the
    /// socket's family.
    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        let _ = option;
        Err(HostError::unsupported(
            "socket options are not available on this host",
        ))
    }

    /// Sets a socket option. An option the OS lacks yields `Unsupported`.
    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        let _ = value;
        Err(HostError::unsupported(
            "socket options are not available on this host",
        ))
    }
}

/// A connected TCP stream. Addresses of IPv4 peers on a dual-stack socket are reported as IPv4.
/// A host gives new streams (connected and accepted) [`DEFAULT_TCP_OPTIONS`] where it can.
pub trait TcpStream: ByteStream {
    /// The address of this end.
    fn local_addr(&self) -> Result<SocketAddr, HostError>;
    /// The address of the other end.
    fn peer_addr(&self) -> Result<SocketAddr, HostError>;
    /// Shuts down the sending direction. The peer reads the end of the stream.
    fn shutdown_write(&mut self) -> Result<(), HostError>;

    /// The current value of a socket option (for buffer sizes, the size the OS uses).
    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        let _ = option;
        Err(HostError::unsupported(
            "socket options are not available on this host",
        ))
    }

    /// Sets a socket option. An option the OS lacks yields `Unsupported`.
    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        let _ = value;
        Err(HostError::unsupported(
            "socket options are not available on this host",
        ))
    }
}

/// A socket option: of a TCP stream (`docs/design/net.md` 4.3) or of a UDP socket (5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketOption {
    /// `TCP_NODELAY`.
    NoDelay,
    /// `SO_KEEPALIVE` and the idle time before the first probe.
    KeepAlive,
    /// `SO_SNDBUF`.
    SendBufferSize,
    /// `SO_RCVBUF`.
    ReceiveBufferSize,
    /// `SO_BROADCAST`.
    Broadcast,
    /// `IP_TTL`, or `IPV6_UNICAST_HOPS` on an IPv6 socket.
    Ttl,
    /// `IP_MULTICAST_TTL`, or `IPV6_MULTICAST_HOPS` on an IPv6 socket.
    MulticastTtl,
    /// `IP_MULTICAST_LOOP`, or `IPV6_MULTICAST_LOOP` on an IPv6 socket.
    MulticastLoopback,
}

/// A socket option with its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketOptionValue {
    /// Whether Nagle's algorithm is off.
    NoDelay(bool),
    /// The seconds a connection stays silent before the first probe; `None` turns keep-alive
    /// off. Probe intervals and counts stay the OS defaults.
    KeepAlive(Option<u32>),
    /// Bytes.
    SendBufferSize(u32),
    /// Bytes.
    ReceiveBufferSize(u32),
    /// Whether datagrams may go to broadcast addresses.
    Broadcast(bool),
    /// The hop limit of unicast datagrams.
    Ttl(u32),
    /// The hop limit of multicast datagrams.
    MulticastTtl(u32),
    /// Whether the host's own sockets in a group receive the multicast datagrams it sends.
    MulticastLoopback(bool),
}

impl SocketOptionValue {
    /// The option this value is for.
    pub fn option(self) -> SocketOption {
        match self {
            Self::NoDelay(_) => SocketOption::NoDelay,
            Self::KeepAlive(_) => SocketOption::KeepAlive,
            Self::SendBufferSize(_) => SocketOption::SendBufferSize,
            Self::ReceiveBufferSize(_) => SocketOption::ReceiveBufferSize,
            Self::Broadcast(_) => SocketOption::Broadcast,
            Self::Ttl(_) => SocketOption::Ttl,
            Self::MulticastTtl(_) => SocketOption::MulticastTtl,
            Self::MulticastLoopback(_) => SocketOption::MulticastLoopback,
        }
    }
}

/// The options a new TCP stream starts with: Nagle off and keep-alive after 15 idle seconds.
pub const DEFAULT_TCP_OPTIONS: [SocketOptionValue; 2] = [
    SocketOptionValue::NoDelay(true),
    SocketOptionValue::KeepAlive(Some(15)),
];

/// A listening TCP socket. Dropping it closes it.
pub trait TcpListener {
    /// What `TPoll` waits on, or `None` when this host cannot wait for its readiness.
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        no_poll_source()
    }

    /// The OS handle, to lend to an extension (`docs/design/net.md` 10); `None` when this host
    /// cannot.
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        None
    }

    /// Hands the OS handle over to an extension: it leaves the reactor, stays nonblocking, and
    /// this object is closed afterwards. Fails with `Unsupported` where this host cannot. The
    /// caller refuses while a pin of the handle lives ([`OsHandleSource::is_pinned`]); a host
    /// may refuse then too, as a safeguard, with any other kind.
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        Err(os_handle_unsupported())
    }

    /// Accepts the next connection. Dropping the pending future leaves queued connections for
    /// the next accept.
    fn accept(&mut self) -> HostFuture<Box<dyn TcpStream>>;
    /// The bound address (with the port the OS chose for port 0).
    fn local_addr(&self) -> Result<SocketAddr, HostError>;
}

/// A non-seekable, isolate-local endpoint. Dropping it closes it.
pub trait ByteStream {
    /// What `TPoll` waits on, or `None` when this host cannot wait for its readiness.
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        no_poll_source()
    }

    /// The OS handle, to lend to an extension (`docs/design/net.md` 10); `None` when this host
    /// cannot.
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        None
    }

    /// Hands the OS handle over to an extension: it leaves the reactor, stays nonblocking, and
    /// this object is closed afterwards. Fails with `Unsupported` where this host cannot. The
    /// caller refuses while a pin of the handle lives ([`OsHandleSource::is_pinned`]); a host
    /// may refuse then too, as a safeguard, with any other kind.
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        Err(os_handle_unsupported())
    }

    /// Reads at most `max` bytes (which must be positive). An empty result means EOF.
    /// Dropping a pending read leaves its data available to the next read.
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>>;
    /// Writes all of `bytes`. A write dropped while pending may have written a prefix.
    fn write(&mut self, bytes: &[u8]) -> HostFuture<()>;
    /// [`ByteStream::write`] of bytes the host may keep until the write ends, instead of copying
    /// them. What is kept is let go of before the future is ready or when it is dropped, so that
    /// the owner of the bytes finds them its own again. By default they are written as any others.
    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        self.write(&bytes)
    }
}

/// The reading end followed by the writing end of an anonymous pipe.
pub type PipeEnds = (Box<dyn ByteStream>, Box<dyn ByteStream>);

/// The longest Unix domain socket path in UTF-8 bytes: the capacity of `sun_path` less its
/// terminating NUL (`docs/spec/stdlib/Puy.Net.Sockets/README.md` 7).
pub const MAX_UNIX_SOCKET_PATH: usize = if cfg!(any(
    target_vendor = "apple",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
)) {
    103
} else {
    107
};

/// Where the names of named pipes live (`docs/design/net.md` 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipeNamespace {
    /// Windows named pipes: the name `x` is the pipe `\\.\pipe\x`.
    Windows,
    /// Unix domain sockets in a directory (no trailing `/`): the name `x` is the socket
    /// `<dir>/puy-pipe-x`.
    Directory(String),
}

/// A listening named pipe. Dropping it closes it; on Unix it removes the socket file it
/// created under the same rule as [`UnixListener`].
pub trait NamedPipeListener {
    /// What `TPoll` waits on, or `None` when this host cannot wait for its readiness.
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        no_poll_source()
    }

    /// The OS handle, to lend to an extension (`docs/design/net.md` 10); `None` when this host
    /// cannot.
    fn os_handle(&self) -> Option<Rc<dyn OsHandleSource>> {
        None
    }

    /// Hands the OS handle over to an extension: it leaves the reactor, stays nonblocking, and
    /// this object is closed afterwards. Fails with `Unsupported` where this host cannot. The
    /// caller refuses while a pin of the handle lives ([`OsHandleSource::is_pinned`]); a host
    /// may refuse then too, as a safeguard, with any other kind.
    fn take_os_handle(&mut self) -> Result<OwnedOsHandle, HostError> {
        Err(os_handle_unsupported())
    }

    /// Accepts the next connection. Dropping the pending future leaves the connection for the
    /// next accept.
    fn accept(&mut self) -> HostFuture<Box<dyn ByteStream>>;
}

/// How a child receives one of its standard streams.
#[derive(Clone, Debug, Default)]
pub enum StdioSpec {
    #[default]
    Inherit,
    Null,
    Pipe,
    /// A file opened for the child: read for standard input; created (mode `0o666` less the
    /// umask) and truncated, or appended to with `append`, for the outputs. A relative path is
    /// resolved from the process's working directory, not from [`SpawnSpec::dir`].
    File {
        path: String,
        append: bool,
    },
    /// An OS handle handed over to the child (a pipe end). The host gives the child its own
    /// blocking duplicate; the parent's handle closes when the last clone of the spec goes.
    Handle(Arc<OwnedOsHandle>),
    /// Standard error only: the same destination as standard output (`2>&1`).
    Stdout,
}

/// Which user a child runs as (POSIX).
#[derive(Clone, Debug)]
pub enum SpawnUser {
    Name(String),
    Id { uid: u32, gid: u32 },
}

/// A kind of Linux namespace (`TNamespace`), in the order of the Pascal enumeration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    Mount,
    Pid,
    Uts,
    Ipc,
    Network,
    Cgroup,
    User,
}

impl Namespace {
    /// Every kind, in the order of their indexes.
    pub const ALL: [Namespace; 7] = [
        Namespace::Mount,
        Namespace::Pid,
        Namespace::Uts,
        Namespace::Ipc,
        Namespace::Network,
        Namespace::Cgroup,
        Namespace::User,
    ];
}

/// One line of the user or group map of a new user namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdRange {
    pub inside: u32,
    pub outside: u32,
    pub count: u32,
}

/// The namespaces of a running process, held open ([`OpenedProcess::namespaces`]).
#[derive(Clone, Debug)]
pub struct EnterNamespaces {
    pub handles: Vec<(Namespace, Arc<OwnedOsHandle>)>,
    /// Whether the user namespace of the process forbids setting the supplementary groups.
    pub groups_denied: bool,
}

/// What a child is started with that only Linux has (`docs/design/linux-containers.md` 3.1).
#[derive(Clone, Debug, Default)]
pub struct LinuxStart {
    pub new_namespaces: Vec<Namespace>,
    pub enter: Option<EnterNamespaces>,
    /// The maps of the new user namespace; empty: the own ID becomes 0.
    pub user_map: Vec<IdRange>,
    pub group_map: Vec<IdRange>,
    /// The directory of a cgroup v2.
    pub cgroup: Option<String>,
    /// The supplementary groups, in place of those that [`SpawnSpec::user`] gives.
    pub groups: Option<Vec<u32>>,
    /// The capabilities to keep, one bit each by the kernel's numbers.
    pub capabilities: Option<u64>,
    pub no_new_privileges: bool,
    /// The program is the running one (`TCommand.CreateSelf`): in a new mount namespace it starts
    /// so that its file cannot be written from there (3.3).
    pub own_program: bool,
}

/// The message where a host has nothing of [`LinuxStart`].
pub const LINUX_START_UNSUPPORTED: &str =
    "namespaces, cgroups and capabilities are only supported on Linux";

/// One change to the mounts, the root, the host name or the devices of the whole process
/// (`Puy.Containers`), which only Linux has. Paths and names have no NUL.
#[derive(Clone, Copy, Debug)]
pub enum ContainerChange<'a> {
    /// The flags have one bit each in the order of `TMountFlag`: read-only, no set-user-ID, no
    /// devices, no programs. `options` go to the file system as they are.
    Mount {
        kind: &'a str,
        source: &'a str,
        target: MountTarget<'a>,
        options: &'a str,
        flags: u32,
    },
    /// Shows `source` on `target` too, `recursive` with the mounts below it, which then all get
    /// the flags. A failure leaves nothing mounted.
    Bind {
        source: &'a str,
        target: MountTarget<'a>,
        flags: u32,
        recursive: bool,
    },
    /// With `parent`, a directory of [`crate::DirScope::os_parent`], `target` is the name in it that
    /// came with it, and a link of that name is not followed. A handle of the target itself would
    /// keep the mount in use.
    Unmount {
        parent: Option<&'a OwnedOsHandle>,
        target: &'a str,
        detach: bool,
    },
    /// Keeps changes of the mount on `target` and all below it from other namespaces, and theirs
    /// from it.
    MakePrivate {
        target: &'a str,
    },
    /// Makes the mount `root` the root of the process and detaches the one before. A failure
    /// leaves the root and the working directory as they were, unless it is one to detach the
    /// old root.
    SwitchRoot {
        root: &'a str,
    },
    SetHostName {
        name: &'a str,
    },
    /// Creates a device file with exactly the permission bits.
    MakeDevice {
        path: &'a str,
        block: bool,
        major: u32,
        minor: u32,
        permissions: u32,
    },
}

/// What [`ContainerChange`] mounts on.
#[derive(Clone, Copy, Debug)]
pub enum MountTarget<'a> {
    /// Links are followed.
    Path(&'a str),
    /// What [`crate::DirScope::os_target`] found, whatever has become of its name since.
    Open(&'a OwnedOsHandle),
}

/// The message where a host has nothing of [`ContainerChange`].
pub const CONTAINERS_UNSUPPORTED: &str =
    "mounts, host names and devices are only supported on Linux";

/// A child invocation, including its complete environment.
#[derive(Clone, Debug)]
pub struct SpawnSpec {
    /// The program name as supplied by the caller, also used as argv[0].
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub dir: Option<String>,
    /// Standard input, standard output and standard error, in that order.
    pub stdio: [StdioSpec; 3],
    pub new_process_group: bool,
    pub kill_on_parent_exit: bool,
    pub user: Option<SpawnUser>,
    /// Listening TCP sockets passed to the child (`TCommand.PassListener`), in order: the
    /// parent's own duplicates, which the parent keeps listening on. The host gives the child
    /// inheritable duplicates and names them in [`PASSED_LISTENERS_VAR`], which it sets
    /// (or removes, without listeners) in the child's environment.
    pub listeners: Vec<Arc<OwnedOsHandle>>,
    /// Refused with [`LINUX_START_UNSUPPORTED`] by the hosts other than Linux.
    pub linux: Option<Box<LinuxStart>>,
}

/// The environment variable that names the listening sockets a parent passed to its child
/// (`TCommand.PassListener`): their handle numbers (Unix file descriptors, Windows sockets) in
/// decimal, separated by commas. Internal to the runtime: a host sets it only for its own child.
pub const PASSED_LISTENERS_VAR: &str = "PUY_PASSED_LISTENERS";

/// What [`Child::kill`] sends.
#[derive(Clone, Copy, Debug)]
pub enum KillHow {
    /// SIGTERM, or Ctrl+Break on Windows.
    Terminate,
    /// SIGKILL, or TerminateProcess / TerminateJobObject on Windows.
    Kill,
    /// A POSIX signal number; unsupported on Windows.
    Signal(i32),
}

/// How a child ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitStatus {
    Exited(u32),
    Signaled(i32),
}

/// A handle to a started child. Releasing it neither kills the child nor stops reaping it.
pub trait Child {
    fn pid(&self) -> u32;

    /// Takes the parent-side ends requested with [`StdioSpec::Pipe`], once.
    fn stdio(&mut self) -> [Option<Box<dyn ByteStream>>; 3];

    /// Waits for the cached exit status. The future can be dropped without affecting the child.
    fn wait(&mut self) -> HostFuture<ExitStatus>;
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, HostError>;

    /// Sends `how` to the child, or to its process group with `group`. Has no effect once the
    /// exit status has been collected. Group signaling requires `SpawnSpec::new_process_group`.
    fn kill(&mut self, how: KillHow, group: bool) -> Result<(), HostError>;
}

/// What [`OpenedProcess::details`] reads about a process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessDetails {
    /// The id of the parent; 0 when it has none that this process can see.
    pub parent: u32,
    /// The file name of the program, or the possibly cut name the OS keeps when the file cannot
    /// be read.
    pub name: String,
}

/// A process found by its id ([`Process::open_process`]), which this process need not have
/// started. It stays the same process: once it has ended, another one that gets its id is never
/// taken for it. A zombie counts as ended.
pub trait OpenedProcess {
    /// Tells the process apart from every other one that had or gets its id on this machine:
    /// an opaque text, the same each time the process is opened.
    fn start_id(&self) -> &str;

    /// When the process started, in nanoseconds since the UNIX epoch.
    fn started(&self) -> i64;

    fn is_running(&mut self) -> Result<bool, HostError>;

    /// The current details; `NotFound` once the process has ended.
    fn details(&mut self) -> Result<ProcessDetails, HostError>;

    /// Sends `how` to the process. Has no effect once it has ended.
    fn kill(&mut self, how: KillHow) -> Result<(), HostError>;

    /// Opens the namespaces of `kinds` the process is in, for a child to enter; `NotFound` once
    /// it has ended.
    fn namespaces(&mut self, kinds: &[Namespace]) -> Result<EnterNamespaces, HostError> {
        let _ = kinds;
        Err(HostError::unsupported(LINUX_START_UNSUPPORTED))
    }
}

/// A signal a program can watch (`docs/design/process.md` 6.1). The others cannot be caught,
/// are synchronous, or are always ignored (SIGPIPE).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Signal {
    Hup,
    Int,
    Quit,
    Usr1,
    Usr2,
    Term,
    Chld,
    Winch,
}

impl Signal {
    /// Every watchable signal, in the order of their indexes.
    pub const ALL: [Signal; 8] = [
        Signal::Hup,
        Signal::Int,
        Signal::Quit,
        Signal::Usr1,
        Signal::Usr2,
        Signal::Term,
        Signal::Chld,
        Signal::Winch,
    ];

    /// The position of the signal in [`Signal::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// The POSIX name of the signal (`SIGINT`), which messages use on every OS.
    pub fn name(self) -> &'static str {
        match self {
            Signal::Hup => "SIGHUP",
            Signal::Int => "SIGINT",
            Signal::Quit => "SIGQUIT",
            Signal::Usr1 => "SIGUSR1",
            Signal::Usr2 => "SIGUSR2",
            Signal::Term => "SIGTERM",
            Signal::Chld => "SIGCHLD",
            Signal::Winch => "SIGWINCH",
        }
    }
}

/// The signals that reached one watcher and were not read yet, oldest first. A signal that is
/// already queued is not queued again. Dropping the watcher stops watching.
pub trait SignalWatch {
    /// Completes once a signal is queued, without taking it. Dropping the pending future
    /// leaves the queue as it is. Fails once the watcher is closed.
    fn ready(&mut self) -> HostFuture<()>;

    /// The oldest queued signal, left in the queue.
    fn peek(&self) -> Option<Signal>;

    /// Takes the oldest queued signal.
    fn try_next(&mut self) -> Option<Signal>;

    /// Stops watching and drops the queued signals: a pending [`ready`] fails.
    ///
    /// [`ready`]: SignalWatch::ready
    fn close(&mut self);
}

/// Receiving signals (`TSignals.Watch`). Apart from [`Process`]: a host may deliver signals
/// without being able to start children (the browser; `docs/design/web-processes.md` 4.2).
pub trait Signals {
    /// Starts watching `signals`. While any watcher of a signal lives in the process, the
    /// signal's default action is not taken.
    fn watch(&mut self, signals: &[Signal]) -> Result<Box<dyn SignalWatch>, HostError>;
}

/// A watcher that nothing reaches: where the host cannot deliver signals, watching succeeds
/// and waits for good (`docs/design/process.md` 6.1).
#[derive(Default)]
pub struct SilentSignalWatch {
    closed: Rc<Cell<bool>>,
}

impl SignalWatch for SilentSignalWatch {
    fn ready(&mut self) -> HostFuture<()> {
        let closed = Rc::clone(&self.closed);
        Box::pin(std::future::poll_fn(move |_| {
            if closed.get() {
                Poll::Ready(Err(signal_watch_closed()))
            } else {
                Poll::Pending
            }
        }))
    }

    fn peek(&self) -> Option<Signal> {
        None
    }

    fn try_next(&mut self) -> Option<Signal> {
        None
    }

    fn close(&mut self) {
        self.closed.set(true);
    }
}

/// The error of [`SignalWatch::ready`] on a closed watcher.
pub fn signal_watch_closed() -> HostError {
    HostError::new(
        HostErrorKind::InvalidOperation,
        "the signal watcher is closed",
    )
}

/// Control of processes and their I/O.
pub trait Process {
    /// Starts a child. Once requested, the operation runs to completion.
    fn spawn(&mut self, _spec: &SpawnSpec) -> HostFuture<Box<dyn Child>> {
        crate::ready(Err(HostError::unsupported(
            "process spawning is not available on this host",
        )))
    }

    /// Puts the program of `spec` in the place of this process, and returns only when that fails,
    /// with the process as it was. The caller has refused what only a child can have: pipes,
    /// handed-over handles and listeners, a process group, the end with the parent, namespaces and
    /// a cgroup.
    fn exec(&mut self, _spec: &SpawnSpec) -> HostError {
        HostError::unsupported("replacing this program is not available on this host")
    }

    /// Opens the two ends of an anonymous pipe.
    fn pipe(&mut self) -> Result<PipeEnds, HostError>;

    /// Finds the running process `pid`; `NotFound` when there is none.
    fn open_process(&mut self, pid: u32) -> Result<Box<dyn OpenedProcess>, HostError> {
        let _ = pid;
        Err(HostError::unsupported(
            "opening a process by its ID is not available on this host",
        ))
    }

    /// Sends the POSIX signal `number` to the process group `group` (2 or more); `NotFound` when
    /// no process is in it.
    fn signal_group(&mut self, group: u32, number: i32) -> Result<(), HostError> {
        let _ = (group, number);
        Err(HostError::unsupported(
            "signaling a process group is not available on this host",
        ))
    }

    /// Turns the reaping of orphans on or off for the whole process: while on, the host also
    /// collects the exit status of children it did not start (and discards it), so none stays a
    /// zombie. The status of the children it started still goes to their [`Child`].
    fn reap_orphans(&mut self, on: bool) -> Result<(), HostError> {
        let _ = on;
        Err(HostError::unsupported(
            "reaping orphans is not available on this host",
        ))
    }

    /// Whether the reaping of orphans ([`reap_orphans`]) is on.
    ///
    /// [`reap_orphans`]: Process::reap_orphans
    fn reaps_orphans(&mut self) -> bool {
        false
    }

    /// Makes the process adopt the orphaned descendants (Linux's child subreaper) and turns on
    /// the reaping of orphans, so they do not stay zombies.
    fn become_subreaper(&mut self) -> Result<(), HostError> {
        Err(HostError::unsupported(
            "becoming a subreaper is not available on this host",
        ))
    }

    /// Changes what a container is made of, for the whole process.
    fn change_container(&mut self, change: ContainerChange<'_>) -> Result<(), HostError> {
        let _ = change;
        Err(HostError::unsupported(CONTAINERS_UNSUPPORTED))
    }

    /// Tells the mount namespace of the process apart from the others of this machine; `None`
    /// where there are none, or it cannot be read.
    fn mount_namespace(&mut self) -> Option<String> {
        None
    }

    /// The namespace of named pipes on this host.
    fn named_pipe_namespace(&mut self) -> Result<PipeNamespace, HostError> {
        Err(named_pipes_unsupported())
    }

    /// Connects to the named pipe at `path` (a path of [`named_pipe_namespace`]).
    /// `None` means that every instance of the pipe is busy: the caller tries again later.
    /// Dropping the pending future closes the attempt.
    ///
    /// [`named_pipe_namespace`]: Process::named_pipe_namespace
    fn named_pipe_connect(&mut self, path: &str) -> HostFuture<Option<Box<dyn ByteStream>>> {
        let _ = path;
        crate::ready(Err(named_pipes_unsupported()))
    }

    /// Creates the named pipe at `path` and listens on it. A pipe or file that is already
    /// there fails with `AddrInUse`. It waits where [`Net::tcp_listen`] does.
    fn named_pipe_listen(&mut self, path: &str) -> HostFuture<Box<dyn NamedPipeListener>> {
        let _ = path;
        crate::ready(Err(named_pipes_unsupported()))
    }

    /// Creates a FIFO (`mkfifo`) with mode `0o666` less the umask.
    fn fifo_create(&mut self, path: &str) -> Result<(), HostError> {
        let _ = path;
        Err(fifos_unsupported())
    }

    /// Opens the reading end of the FIFO at `path`. The future completes once a writer has
    /// written the first bytes; until then it holds the FIFO open for reading, so writers can
    /// open it. Dropping the pending future closes it.
    fn fifo_open_reader(&mut self, path: &str) -> HostFuture<Box<dyn ByteStream>> {
        let _ = path;
        crate::ready(Err(fifos_unsupported()))
    }

    /// Opens the writing end of the FIFO at `path`. `None` means that no reader has the FIFO
    /// open yet: the caller tries again later.
    fn fifo_open_writer(&mut self, path: &str) -> Result<Option<Box<dyn ByteStream>>, HostError> {
        let _ = path;
        Err(fifos_unsupported())
    }

    /// Sends `state` (lines `NAME=VALUE` joined by '\n') as one datagram to the service
    /// manager's `socket` (a path or `@name` for the abstract namespace). An empty `state`
    /// sends nothing and only reports whether the host supports the protocol.
    fn notify_service(&mut self, _socket: &str, _state: &str) -> Result<bool, HostError> {
        Ok(false)
    }
}

fn named_pipes_unsupported() -> HostError {
    HostError::unsupported("named pipes are not available on this host")
}

fn fifos_unsupported() -> HostError {
    HostError::unsupported("FIFOs are not available on this host")
}
