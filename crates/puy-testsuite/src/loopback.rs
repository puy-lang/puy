//! A loopback network in memory for the runner's `Net` (`docs/design/net.md` 8): TCP listeners
//! and connections, UDP sockets and Unix domain streams between the tasks of one isolate,
//! with the same results on every machine.
//!
//! - Only `127.0.0.1` and `::1` are reachable. A connection to `198.51.100.0/24` (TEST-NET-2)
//!   never gets an answer, for deadlines to end it; another address fails with
//!   `NetworkUnreachable`.
//! - Listeners and UDP sockets bind to `127.0.0.1`, `::1` or an unspecified address; `[::]`
//!   accepts both families, `0.0.0.0` accepts IPv4. Another address fails with
//!   `AddrNotAvailable`.
//! - Ports chosen for port 0 and for clients count up from 49152. A port held by a listener
//!   cannot be bound again (`AddrInUse`).
//! - A connection to a port without a listener, or to a listener whose backlog is full, is
//!   refused at once (`ConnectionRefused`).
//! - A connection starts with [`DEFAULT_TCP_OPTIONS`] and buffer sizes of [`WINDOW`]; the
//!   options read back as written and change nothing else.
//! - Each direction buffers [`WINDOW`] bytes; a write waits for the reader beyond that.
//!   Closing or shutting down an end gives the other end the end of the stream; writing to an
//!   end whose peer is closed fails with `BrokenPipe`.
//! - UDP has its own ports (one socket per port, `AddrInUse` for a second); see [`Datagram`].

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::poll_fn;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

use puy_host::{
    ByteStream, DEFAULT_TCP_OPTIONS, HostError, HostErrorKind, HostFuture, PollSource, Readiness,
    SocketOption, SocketOptionValue, TcpListener, TcpStream, UdpSocket, UnixListener, UnixStream,
    ready,
};

/// The bytes one direction of a connection holds before a write waits.
pub const WINDOW: usize = 64 * 1024;

/// The first port the network hands out.
const FIRST_PORT: u16 = 49152;

/// The datagrams a UDP socket holds; later ones are dropped.
pub const DATAGRAM_QUEUE: usize = 64;

/// The options a UDP socket starts with (Linux's defaults).
const DEFAULT_UDP_OPTIONS: [SocketOptionValue; 4] = [
    SocketOptionValue::Broadcast(false),
    SocketOptionValue::Ttl(64),
    SocketOptionValue::MulticastTtl(1),
    SocketOptionValue::MulticastLoopback(true),
];

/// The only interface besides 0 (the OS chooses): the loopback.
const LOOPBACK_INTERFACE: u32 = 1;

/// One network: the listeners and UDP sockets by port and the next port to hand out.
#[derive(Default)]
pub struct Loopback {
    listeners: HashMap<u16, (IpAddr, WeakBacklog<TcpEnd>)>,
    unix_listeners: HashMap<String, WeakBacklog<End>>,
    mailboxes: HashMap<u16, Weak<RefCell<Mailbox>>>,
    next_port: Option<u16>,
}

impl Loopback {
    /// Connects to the listener at `to`.
    pub fn connect(this: &Rc<RefCell<Self>>, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
        if matches!(to.ip(), IpAddr::V4(ip) if ip.octets()[..3] == [198, 51, 100]) {
            return Box::pin(std::future::pending());
        }
        ready(Self::open(this, to))
    }

    fn open(this: &Rc<RefCell<Self>>, to: SocketAddr) -> Result<Box<dyn TcpStream>, HostError> {
        if !is_loopback(to.ip()) {
            return Err(HostError::new(
                HostErrorKind::NetworkUnreachable,
                "network unreachable",
            ));
        }
        let mut net = this.borrow_mut();
        let backlog = net
            .listeners
            .get(&to.port())
            .filter(|(ip, _)| accepts(*ip, to.ip()))
            .and_then(|(_, backlog)| backlog.upgrade());
        let backlog = backlog.ok_or_else(refused)?;
        let mut backlog = backlog.borrow_mut();
        backlog.check_room()?;
        let local = SocketAddr::new(to.ip(), net.free_port()?);
        let (client, server) = End::pair();
        backlog.enqueue(TcpEnd::new(to, local, server));
        Ok(Box::new(TcpEnd::new(local, to, client)))
    }

    /// Binds a listener at `at`.
    pub fn listen(
        this: &Rc<RefCell<Self>>,
        at: SocketAddr,
        backlog: u32,
    ) -> Result<Box<dyn TcpListener>, HostError> {
        if !is_loopback(at.ip()) && !at.ip().is_unspecified() {
            return Err(HostError::new(
                HostErrorKind::AddrNotAvailable,
                "address not available",
            ));
        }
        let mut net = this.borrow_mut();
        let port = match at.port() {
            0 => net.free_port()?,
            port if net.in_use(port) => {
                return Err(HostError::new(HostErrorKind::AddrInUse, "address in use"));
            }
            port => port,
        };
        let pending = Pending::new(backlog);
        net.listeners.insert(port, (at.ip(), pending.weak()));
        Ok(Box::new(TcpLoopbackListener {
            at: SocketAddr::new(at.ip(), port),
            pending,
        }))
    }

    /// Connects to a Unix socket in this network's pathname namespace.
    pub fn unix_connect(&self, path: &str) -> HostFuture<Box<dyn UnixStream>> {
        ready(self.open_unix(path))
    }

    fn open_unix(&self, path: &str) -> Result<Box<dyn UnixStream>, HostError> {
        let backlog = self
            .unix_listeners
            .get(path)
            .and_then(Weak::upgrade)
            .ok_or_else(|| HostError::new(HostErrorKind::NotFound, "file not found"))?;
        let mut backlog = backlog.borrow_mut();
        backlog.check_room()?;
        let (client, server) = End::pair();
        backlog.enqueue(server);
        Ok(Box::new(client))
    }

    /// Binds a listener to an unused pathname without creating any filesystem entry.
    pub fn unix_listen(
        this: &Rc<RefCell<Self>>,
        path: &str,
        backlog: u32,
    ) -> Result<Box<dyn UnixListener>, HostError> {
        let mut net = this.borrow_mut();
        if net.unix_listeners.contains_key(path) {
            return Err(HostError::new(HostErrorKind::AddrInUse, "address in use"));
        }
        let pending = Pending::new(backlog);
        net.unix_listeners.insert(path.to_owned(), pending.weak());
        Ok(Box::new(UnixLoopbackListener {
            net: Rc::downgrade(this),
            path: path.to_owned(),
            pending,
        }))
    }

    /// Binds a UDP socket at `at`.
    pub fn bind(this: &Rc<RefCell<Self>>, at: SocketAddr) -> Result<Box<dyn UdpSocket>, HostError> {
        if !is_loopback(at.ip()) && !at.ip().is_unspecified() {
            return Err(HostError::new(
                HostErrorKind::AddrNotAvailable,
                "address not available",
            ));
        }
        let mut net = this.borrow_mut();
        let port = match at.port() {
            0 => net.free_port()?,
            port if net.mailbox(port).is_some() => {
                return Err(HostError::new(HostErrorKind::AddrInUse, "address in use"));
            }
            port => port,
        };
        let mailbox = Rc::new(RefCell::new(Mailbox {
            at: SocketAddr::new(at.ip(), port),
            peer: None,
            queue: VecDeque::new(),
            error: None,
            groups: Vec::new(),
            options: Options::new(&DEFAULT_UDP_OPTIONS),
            readers: Vec::new(),
        }));
        net.mailboxes.insert(port, Rc::downgrade(&mailbox));
        Ok(Box::new(Datagram {
            net: Rc::clone(this),
            mailbox,
        }))
    }

    fn mailbox(&self, port: u16) -> Option<Rc<RefCell<Mailbox>>> {
        self.mailboxes.get(&port).and_then(Weak::upgrade)
    }

    fn in_use(&self, port: u16) -> bool {
        self.listeners
            .get(&port)
            .is_some_and(|(_, backlog)| backlog.strong_count() > 0)
    }

    fn free_port(&mut self) -> Result<u16, HostError> {
        let mut port = self.next_port.unwrap_or(FIRST_PORT);
        while self.in_use(port) || self.mailbox(port).is_some() {
            port = port.checked_add(1).ok_or_else(exhausted)?;
        }
        self.next_port = Some(port.checked_add(1).ok_or_else(exhausted)?);
        Ok(port)
    }
}

fn exhausted() -> HostError {
    HostError::new(HostErrorKind::AddrNotAvailable, "no free ports")
}

fn refused() -> HostError {
    HostError::new(HostErrorKind::ConnectionRefused, "connection refused")
}

/// The two loopback addresses of the network (not the rest of `127.0.0.0/8`).
fn is_loopback(ip: IpAddr) -> bool {
    ip == Ipv4Addr::LOCALHOST || ip == Ipv6Addr::LOCALHOST
}

/// Whether a listener bound at `bound` takes connections to `to`.
fn accepts(bound: IpAddr, to: IpAddr) -> bool {
    match bound {
        IpAddr::V6(ip) if ip == Ipv6Addr::UNSPECIFIED => true,
        IpAddr::V4(ip) if ip == Ipv4Addr::UNSPECIFIED => to.is_ipv4(),
        bound => bound == to,
    }
}

fn wake_all(wakers: &mut Vec<Waker>) {
    for waker in wakers.drain(..) {
        waker.wake();
    }
}

struct Backlog<S> {
    limit: usize,
    queue: VecDeque<S>,
    wakers: Vec<Waker>,
    closed: bool,
}

impl<S> Backlog<S> {
    fn check_room(&self) -> Result<(), HostError> {
        if self.queue.len() >= self.limit {
            return Err(refused());
        }
        Ok(())
    }

    fn enqueue(&mut self, stream: S) {
        self.queue.push_back(stream);
        wake_all(&mut self.wakers);
    }
}

type WeakBacklog<S> = Weak<RefCell<Backlog<S>>>;

struct Pending<S>(Rc<RefCell<Backlog<S>>>);

impl<S: 'static> Pending<S> {
    fn new(backlog: u32) -> Self {
        Self(Rc::new(RefCell::new(Backlog {
            limit: usize::try_from(backlog).unwrap_or(usize::MAX),
            queue: VecDeque::new(),
            wakers: Vec::new(),
            closed: false,
        })))
    }

    fn weak(&self) -> WeakBacklog<S> {
        Rc::downgrade(&self.0)
    }

    fn accept<T: 'static>(&self, stream: fn(S) -> T) -> HostFuture<T> {
        let backlog = Rc::clone(&self.0);
        Box::pin(poll_fn(move |cx: &mut Context<'_>| {
            let mut backlog = backlog.borrow_mut();
            if backlog.closed {
                return Poll::Ready(Err(HostError::other("the listener is closed")));
            }
            match backlog.queue.pop_front() {
                Some(end) => Poll::Ready(Ok(stream(end))),
                None => {
                    backlog.wakers.push(cx.waker().clone());
                    Poll::Pending
                }
            }
        }))
    }
}

impl<S: 'static> Pending<S> {
    fn poll_source(&self) -> Rc<dyn PollSource> {
        Rc::new(BacklogWatch(Rc::clone(&self.0)))
    }
}

/// A listener is ready to read while a connection waits or once it is closed.
struct BacklogWatch<S>(Rc<RefCell<Backlog<S>>>);

impl<S> PollSource for BacklogWatch<S> {
    fn is_closed(&self) -> bool {
        self.0.borrow().closed
    }

    fn poll_ready(&self, cx: &mut Context<'_>, wanted: Readiness) -> Poll<Readiness> {
        let mut backlog = self.0.borrow_mut();
        if backlog.closed {
            return Poll::Ready(wanted);
        }
        if wanted.read && !backlog.queue.is_empty() {
            return Poll::Ready(Readiness {
                read: true,
                write: false,
            });
        }
        backlog.wakers.push(cx.waker().clone());
        Poll::Pending
    }
}

impl<S> Drop for Pending<S> {
    fn drop(&mut self) {
        let mut backlog = self.0.borrow_mut();
        backlog.closed = true;
        // Unaccepted connections close: their clients read the end of the stream.
        let queue = std::mem::take(&mut backlog.queue);
        wake_all(&mut backlog.wakers);
        drop(backlog);
        drop(queue);
    }
}

struct TcpLoopbackListener {
    at: SocketAddr,
    pending: Pending<TcpEnd>,
}

impl TcpListener for TcpLoopbackListener {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.pending.poll_source())
    }

    fn accept(&mut self) -> HostFuture<Box<dyn TcpStream>> {
        self.pending.accept(|end| Box::new(end))
    }

    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.at)
    }
}

struct UnixLoopbackListener {
    net: Weak<RefCell<Loopback>>,
    path: String,
    pending: Pending<End>,
}

impl UnixListener for UnixLoopbackListener {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(self.pending.poll_source())
    }

    fn accept(&mut self) -> HostFuture<Box<dyn UnixStream>> {
        self.pending.accept(|end| Box::new(end))
    }
}

impl Drop for UnixLoopbackListener {
    fn drop(&mut self) {
        if let Some(net) = self.net.upgrade() {
            net.borrow_mut().unix_listeners.remove(&self.path);
        }
    }
}

/// One direction of a connection.
#[derive(Default)]
struct Pipe {
    data: VecDeque<u8>,
    /// The writing end shut down or closed.
    finished: bool,
    /// The reading end closed.
    abandoned: bool,
    readers: Vec<Waker>,
    writers: Vec<Waker>,
}

/// One end of a connection.
struct End {
    incoming: Rc<RefCell<Pipe>>,
    outgoing: Rc<RefCell<Pipe>>,
}

struct TcpEnd {
    local: SocketAddr,
    peer: SocketAddr,
    end: End,
    options: Options,
}

/// The value of each option of a socket; values read back as written.
struct Options(Vec<SocketOptionValue>);

impl Options {
    fn new(values: &[SocketOptionValue]) -> Self {
        Self(values.to_vec())
    }

    fn get(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        let held = self.0.iter().find(|held| held.option() == option);
        held.copied().ok_or_else(|| {
            HostError::unsupported("the option is not available on this kind of socket")
        })
    }

    fn set(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        let held = self
            .0
            .iter_mut()
            .find(|held| held.option() == value.option());
        let held = held.ok_or_else(|| {
            HostError::unsupported("the option is not available on this kind of socket")
        })?;
        *held = value;
        Ok(())
    }
}

impl TcpEnd {
    fn new(local: SocketAddr, peer: SocketAddr, end: End) -> Self {
        let size = u32::try_from(WINDOW).expect("the window fits in u32");
        let mut options = Options::new(&[
            SocketOptionValue::NoDelay(false),
            SocketOptionValue::KeepAlive(None),
            SocketOptionValue::SendBufferSize(size),
            SocketOptionValue::ReceiveBufferSize(size),
        ]);
        for value in DEFAULT_TCP_OPTIONS {
            options
                .set(value)
                .expect("the defaults are options of a stream");
        }
        Self {
            local,
            peer,
            end,
            options,
        }
    }
}

impl End {
    fn pair() -> (Self, Self) {
        let forth = Rc::new(RefCell::new(Pipe::default()));
        let back = Rc::new(RefCell::new(Pipe::default()));
        (
            Self {
                incoming: Rc::clone(&back),
                outgoing: Rc::clone(&forth),
            },
            Self {
                incoming: forth,
                outgoing: back,
            },
        )
    }

    fn finish(&self) {
        let mut out = self.outgoing.borrow_mut();
        out.finished = true;
        wake_all(&mut out.readers);
        wake_all(&mut out.writers);
    }
}

fn closed() -> HostError {
    HostError::other("the stream is closed")
}

/// An end is ready to read with data, at the end of the stream or once closed; ready to write
/// with room in the window or once the write would fail.
struct EndWatch {
    incoming: Rc<RefCell<Pipe>>,
    outgoing: Rc<RefCell<Pipe>>,
}

impl PollSource for EndWatch {
    fn is_closed(&self) -> bool {
        self.incoming.borrow().abandoned
    }

    fn poll_ready(&self, cx: &mut Context<'_>, wanted: Readiness) -> Poll<Readiness> {
        let mut incoming = self.incoming.borrow_mut();
        if incoming.abandoned {
            return Poll::Ready(wanted);
        }
        let mut outgoing = self.outgoing.borrow_mut();
        let ready = Readiness {
            read: wanted.read && (!incoming.data.is_empty() || incoming.finished),
            write: wanted.write
                && (outgoing.data.len() < WINDOW || outgoing.finished || outgoing.abandoned),
        };
        if !ready.is_empty() {
            return Poll::Ready(ready);
        }
        if wanted.read {
            incoming.readers.push(cx.waker().clone());
        }
        if wanted.write {
            outgoing.writers.push(cx.waker().clone());
        }
        Poll::Pending
    }
}

impl ByteStream for End {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(Rc::new(EndWatch {
            incoming: Rc::clone(&self.incoming),
            outgoing: Rc::clone(&self.outgoing),
        }))
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        let incoming = Rc::clone(&self.incoming);
        Box::pin(poll_fn(move |cx: &mut Context<'_>| {
            let mut pipe = incoming.borrow_mut();
            if pipe.abandoned {
                return Poll::Ready(Err(closed()));
            }
            if !pipe.data.is_empty() {
                let count = max.min(pipe.data.len());
                let bytes = pipe.data.drain(..count).collect();
                wake_all(&mut pipe.writers);
                return Poll::Ready(Ok(bytes));
            }
            if pipe.finished {
                return Poll::Ready(Ok(Vec::new()));
            }
            pipe.readers.push(cx.waker().clone());
            Poll::Pending
        }))
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let outgoing = Rc::clone(&self.outgoing);
        let incoming = Rc::clone(&self.incoming);
        let mut rest: VecDeque<u8> = bytes.iter().copied().collect();
        Box::pin(poll_fn(move |cx: &mut Context<'_>| {
            if incoming.borrow().abandoned {
                return Poll::Ready(Err(closed()));
            }
            let mut pipe = outgoing.borrow_mut();
            if pipe.finished {
                return Poll::Ready(Err(closed()));
            }
            if pipe.abandoned {
                return Poll::Ready(Err(HostError::new(
                    HostErrorKind::BrokenPipe,
                    "broken pipe",
                )));
            }
            let room = WINDOW.saturating_sub(pipe.data.len()).min(rest.len());
            pipe.data.extend(rest.drain(..room));
            if room > 0 {
                wake_all(&mut pipe.readers);
            }
            if rest.is_empty() {
                return Poll::Ready(Ok(()));
            }
            pipe.writers.push(cx.waker().clone());
            Poll::Pending
        }))
    }
}

impl ByteStream for TcpEnd {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        self.end.poll_source()
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        self.end.read(max)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        self.end.write(bytes)
    }
}

impl TcpStream for TcpEnd {
    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.local)
    }

    fn peer_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.peer)
    }

    fn shutdown_write(&mut self) -> Result<(), HostError> {
        self.end.shutdown_write()
    }

    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        self.options.get(option)
    }

    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        self.options.set(value)
    }
}

impl UnixStream for End {
    fn shutdown_write(&mut self) -> Result<(), HostError> {
        self.finish();
        Ok(())
    }
}

impl Drop for End {
    fn drop(&mut self) {
        self.finish();
        let mut incoming = self.incoming.borrow_mut();
        incoming.abandoned = true;
        incoming.data.clear();
        wake_all(&mut incoming.readers);
        wake_all(&mut incoming.writers);
    }
}

/// The state of a UDP socket.
struct Mailbox {
    /// The bound address and port.
    at: SocketAddr,
    peer: Option<SocketAddr>,
    queue: VecDeque<(Vec<u8>, SocketAddr)>,
    /// A failure reported by the next send or receive (a connected peer's closed port).
    error: Option<HostError>,
    groups: Vec<(IpAddr, u32)>,
    options: Options,
    readers: Vec<Waker>,
}

impl Mailbox {
    fn flag(&self, option: SocketOption) -> bool {
        matches!(
            self.options.get(option),
            Ok(SocketOptionValue::Broadcast(true) | SocketOptionValue::MulticastLoopback(true))
        )
    }

    /// Queues a datagram unless the queue is full or the socket is connected to another peer.
    fn deliver(&mut self, bytes: &[u8], from: SocketAddr) {
        if self.peer.is_some_and(|peer| peer != from) || self.queue.len() >= DATAGRAM_QUEUE {
            return;
        }
        self.queue.push_back((bytes.to_vec(), from));
        wake_all(&mut self.readers);
    }
}

/// A UDP socket of the network.
///
/// - A socket bound to `[::]` exchanges both families; another reaches its own family only
///   (`AddrNotAvailable`). The source of a datagram is the bound address, or the
///   loopback address of the destination's family for an unspecified one.
/// - A unicast datagram goes to the socket on the destination port that accepts the address
///   (as a listener does) and is connected to the sender or to no one. Without one it is
///   dropped; a connected sender then fails its next send or receive with
///   `ConnectionRefused`. A queue holds [`DATAGRAM_QUEUE`] datagrams and drops later ones.
/// - `255.255.255.255` needs `Broadcast` (else `PermissionDenied`) and reaches the socket on
///   the port bound to an unspecified address that accepts IPv4.
/// - A multicast datagram reaches the socket on the port that joined the group, only while
///   the sender's `MulticastLoopback` is on (every socket is on this host).
/// - Groups are joined on interface 0 or 1 (the loopback); another fails with
///   `AddrNotAvailable`. Joining twice fails with `AddrInUse`, leaving a group not joined
///   with `AddrNotAvailable`.
/// - Options start with Linux's defaults and read back as written.
struct Datagram {
    net: Rc<RefCell<Loopback>>,
    mailbox: Rc<RefCell<Mailbox>>,
}

impl Datagram {
    /// A socket reaches its own family; one bound to `[::]` reaches IPv4 too.
    fn check_family(&self, to: SocketAddr) -> Result<(), HostError> {
        let at = self.mailbox.borrow().at;
        if at.is_ipv4() != to.is_ipv4() && at.ip() != Ipv6Addr::UNSPECIFIED {
            return Err(HostError::new(
                HostErrorKind::AddrNotAvailable,
                "address not available",
            ));
        }
        Ok(())
    }

    fn deliver(&self, bytes: &[u8], to: SocketAddr) -> Result<(), HostError> {
        self.check_family(to)?;
        if let Some(err) = self.mailbox.borrow_mut().error.take() {
            return Err(err);
        }
        let (bound, connected, broadcast, looped) = {
            let mailbox = self.mailbox.borrow();
            (
                mailbox.at,
                mailbox.peer == Some(to),
                mailbox.flag(SocketOption::Broadcast),
                mailbox.flag(SocketOption::MulticastLoopback),
            )
        };
        let source_ip = match (bound.ip().is_unspecified(), to) {
            (false, _) => bound.ip(),
            (true, SocketAddr::V4(_)) => Ipv4Addr::LOCALHOST.into(),
            (true, SocketAddr::V6(_)) => Ipv6Addr::LOCALHOST.into(),
        };
        let from = SocketAddr::new(source_ip, bound.port());
        let target = self.net.borrow().mailbox(to.port());
        if to.ip() == Ipv4Addr::BROADCAST {
            if !broadcast {
                return Err(HostError::new(
                    HostErrorKind::PermissionDenied,
                    "permission denied",
                ));
            }
            if let Some(target) = target {
                let accepts_ipv4 = target.borrow().at.ip().is_unspecified();
                if accepts_ipv4 {
                    target.borrow_mut().deliver(bytes, from);
                }
            }
            return Ok(());
        }
        if to.ip().is_multicast() {
            if let Some(target) = target.filter(|_| looped) {
                let joined = target
                    .borrow()
                    .groups
                    .iter()
                    .any(|&(group, _)| group == to.ip());
                if joined {
                    target.borrow_mut().deliver(bytes, from);
                }
            }
            return Ok(());
        }
        if !is_loopback(to.ip()) {
            return Err(HostError::new(
                HostErrorKind::NetworkUnreachable,
                "network unreachable",
            ));
        }
        let target = target.filter(|target| accepts(target.borrow().at.ip(), to.ip()));
        match target {
            Some(target) => target.borrow_mut().deliver(bytes, from),
            None if connected => {
                self.mailbox.borrow_mut().error = Some(HostError::new(
                    HostErrorKind::ConnectionRefused,
                    "connection refused",
                ));
            }
            None => {}
        }
        Ok(())
    }
}

/// A UDP socket is ready to read with a datagram or a failure to report, and always ready to
/// write.
struct MailboxWatch(Weak<RefCell<Mailbox>>);

impl PollSource for MailboxWatch {
    fn is_closed(&self) -> bool {
        self.0.strong_count() == 0
    }

    fn poll_ready(&self, cx: &mut Context<'_>, wanted: Readiness) -> Poll<Readiness> {
        let Some(mailbox) = self.0.upgrade() else {
            return Poll::Ready(wanted);
        };
        let mut mailbox = mailbox.borrow_mut();
        let ready = Readiness {
            read: wanted.read && (!mailbox.queue.is_empty() || mailbox.error.is_some()),
            write: wanted.write,
        };
        if !ready.is_empty() {
            return Poll::Ready(ready);
        }
        mailbox.readers.push(cx.waker().clone());
        Poll::Pending
    }
}

impl UdpSocket for Datagram {
    fn poll_source(&self) -> Option<Rc<dyn PollSource>> {
        Some(Rc::new(MailboxWatch(Rc::downgrade(&self.mailbox))))
    }

    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.mailbox.borrow().at)
    }

    fn connect(&mut self, to: SocketAddr) -> Result<(), HostError> {
        self.check_family(to)?;
        if !is_loopback(to.ip()) {
            return Err(HostError::new(
                HostErrorKind::NetworkUnreachable,
                "network unreachable",
            ));
        }
        self.mailbox.borrow_mut().peer = Some(to);
        Ok(())
    }

    fn send_to(&mut self, bytes: &[u8], to: SocketAddr) -> HostFuture<()> {
        ready(self.deliver(bytes, to))
    }

    fn send(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let peer = self.mailbox.borrow().peer;
        ready(match peer {
            Some(peer) => self.deliver(bytes, peer),
            None => Err(HostError::new(HostErrorKind::NotConnected, "not connected")),
        })
    }

    fn recv_from(&mut self, max: usize) -> HostFuture<(Vec<u8>, SocketAddr)> {
        let mailbox = Rc::downgrade(&self.mailbox);
        Box::pin(poll_fn(move |cx: &mut Context<'_>| {
            let Some(mailbox) = mailbox.upgrade() else {
                return Poll::Ready(Err(closed()));
            };
            let mut mailbox = mailbox.borrow_mut();
            if let Some(err) = mailbox.error.take() {
                return Poll::Ready(Err(err));
            }
            match mailbox.queue.pop_front() {
                Some((mut bytes, from)) => {
                    bytes.truncate(max);
                    Poll::Ready(Ok((bytes, from)))
                }
                None => {
                    mailbox.readers.push(cx.waker().clone());
                    Poll::Pending
                }
            }
        }))
    }

    fn join_multicast(&mut self, group: IpAddr, interface: u32) -> Result<(), HostError> {
        if interface != 0 && interface != LOOPBACK_INTERFACE {
            return Err(HostError::new(
                HostErrorKind::AddrNotAvailable,
                "address not available",
            ));
        }
        let mut mailbox = self.mailbox.borrow_mut();
        if mailbox.groups.contains(&(group, interface)) {
            return Err(HostError::new(HostErrorKind::AddrInUse, "address in use"));
        }
        mailbox.groups.push((group, interface));
        Ok(())
    }

    fn leave_multicast(&mut self, group: IpAddr, interface: u32) -> Result<(), HostError> {
        let mut mailbox = self.mailbox.borrow_mut();
        let index = mailbox
            .groups
            .iter()
            .position(|&joined| joined == (group, interface));
        let index = index.ok_or_else(|| {
            HostError::new(HostErrorKind::AddrNotAvailable, "address not available")
        })?;
        mailbox.groups.remove(index);
        Ok(())
    }

    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        self.mailbox.borrow().options.get(option)
    }

    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        self.mailbox.borrow_mut().options.set(value)
    }
}

impl Drop for Datagram {
    fn drop(&mut self) {
        // Pending receives hold a weak reference and fail once woken.
        let readers = std::mem::take(&mut self.mailbox.borrow_mut().readers);
        for waker in readers {
            waker.wake();
        }
    }
}
