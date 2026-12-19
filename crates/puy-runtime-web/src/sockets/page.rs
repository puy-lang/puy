//! The network inside the page (`docs/design/wasm.md` 4.13.5, 5.12.4 1, `docs/spec/web.md` 6.2):
//! virtual TCP listeners, and connections of bytes in memory to them from the loopback addresses.
//! The connections are Rust only; the glue is told when a listener opens or closes, and hands a
//! listener the connections `run.network.connect(port)` made to it from JavaScript.
//!
//! One [`PageNet`] is the table of the listeners of a run, shared by every isolate (each gets a
//! handle on it in its `Net`). The isolates of the page take turns on one thread, but the
//! capabilities of an isolate are made by a function that must be `Send` and `Sync`, so the
//! table and the connections are behind `Arc` and `Mutex`, which nobody else contends for.

use std::collections::{HashMap, VecDeque};
use std::future::{Future, poll_fn};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use puy_host::{
    ByteStream, DEFAULT_TCP_OPTIONS, HostError, HostErrorKind, HostFuture, SocketOption,
    SocketOptionValue, TcpListener, TcpStream,
};

use super::stream::{self, GlueStream};
use crate::wait::Operation;

/// The ports chosen for port 0: the first free one from here (the dynamic ports of IANA).
const FIRST_DYNAMIC_PORT: u16 = 49152;
/// The local ports of the connecting ends, in turn (the ephemeral ports of Linux).
const CLIENT_PORTS: std::ops::RangeInclusive<u16> = 32768..=60999;
/// The bytes one direction of a connection holds before a write waits for the reader.
const PIPE_CAPACITY: usize = 64 * 1024;

/// The listeners of one run of the page.
#[derive(Clone, Default)]
pub(crate) struct PageNet(Arc<Mutex<Ports>>);

#[derive(Default)]
struct Ports {
    listeners: HashMap<u16, Arc<Mutex<Backlog>>>,
    /// The local port of the next connecting end
    next_client_port: Option<u16>,
}

/// The connections made to a listener that it has not accepted yet.
#[derive(Default)]
struct Backlog {
    pending: VecDeque<MemoryStream>,
    /// The tasks waiting in `accept`: all are woken, and the first to run takes the connection
    wakers: Vec<Waker>,
    /// The listener was closed: the waiting accepts end
    closed: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic ends the whole runtime (F0001): nothing goes on with a poisoned table
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl PageNet {
    /// A network with no listener.
    #[cfg_attr(
        not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
        allow(dead_code)
    )]
    pub(crate) fn new() -> PageNet {
        PageNet::default()
    }

    /// Whether a listener of the page is on `port`.
    #[cfg(test)]
    fn listens_on(&self, port: u16) -> bool {
        lock(&self.0).listeners.contains_key(&port)
    }

    /// Listens on the port of `at` (any address; port 0: the first free port from 49152). The
    /// backlog is not limited. The glue is told.
    pub(crate) fn listen(&self, at: SocketAddr) -> Result<Box<dyn TcpListener>, HostError> {
        let (port, backlog) = {
            let mut ports = lock(&self.0);
            let port = match at.port() {
                0 => (FIRST_DYNAMIC_PORT..=u16::MAX)
                    .find(|p| !ports.listeners.contains_key(p))
                    .ok_or_else(|| {
                        HostError::new(HostErrorKind::AddrInUse, "no port of the page is free")
                    })?,
                p if ports.listeners.contains_key(&p) => {
                    return Err(HostError::new(
                        HostErrorKind::AddrInUse,
                        format!("the port {p} of the page is in use"),
                    ));
                }
                p => p,
            };
            let backlog = Arc::new(Mutex::new(Backlog::default()));
            ports.listeners.insert(port, Arc::clone(&backlog));
            (port, backlog)
        };
        stream::listening(port);
        Ok(Box::new(MemoryListener {
            net: self.clone(),
            local: SocketAddr::new(at.ip(), port),
            backlog,
        }))
    }

    /// The address of a new connecting end, of the family of `to`: the loopback address and the
    /// next local port in turn.
    fn client_addr(&self, to: IpAddr) -> SocketAddr {
        let mut ports = lock(&self.0);
        let port = ports.next_client_port.unwrap_or(*CLIENT_PORTS.start());
        ports.next_client_port = Some(if port == *CLIENT_PORTS.end() {
            *CLIENT_PORTS.start()
        } else {
            port + 1
        });
        let ip = match to {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        };
        SocketAddr::new(ip, port)
    }

    /// The connecting end of a new connection to the listener on the port of the loopback address
    /// `to`; the other end waits in the listener's backlog.
    pub(crate) fn connect(&self, to: SocketAddr) -> Result<MemoryStream, HostError> {
        let Some(backlog) = lock(&self.0).listeners.get(&to.port()).cloned() else {
            return Err(HostError::new(
                HostErrorKind::ConnectionRefused,
                format!("no listener of the page is on port {}", to.port()),
            ));
        };
        let local = self.client_addr(to.ip());
        let (client, server) = MemoryStream::pair(local, to);
        let wakers = {
            let mut b = lock(&backlog);
            b.pending.push_back(server);
            std::mem::take(&mut b.wakers)
        };
        for w in wakers {
            w.wake();
        }
        Ok(client)
    }
}

/// A listener of the page.
struct MemoryListener {
    net: PageNet,
    local: SocketAddr,
    backlog: Arc<Mutex<Backlog>>,
}

impl TcpListener for MemoryListener {
    /// The next connection of the backlog, or of `run.network.connect` to the port.
    fn accept(&mut self) -> HostFuture<Box<dyn TcpStream>> {
        let backlog = Arc::clone(&self.backlog);
        let net = self.net.clone();
        let local = self.local;
        // The wait for a connection of the glue (`puy_sock_wait`) while there is none
        let mut wait: Option<Operation> = None;
        Box::pin(poll_fn(move |cx| {
            loop {
                {
                    let mut b = lock(&backlog);
                    if b.closed {
                        return Poll::Ready(Err(HostError::new(
                            HostErrorKind::NotConnected,
                            "the listener of the page was closed",
                        )));
                    }
                    if let Some(stream) = b.pending.pop_front() {
                        return Poll::Ready(Ok(Box::new(stream) as Box<dyn TcpStream>));
                    }
                    if !b.wakers.iter().any(|w| w.will_wake(cx.waker())) {
                        b.wakers.push(cx.waker().clone());
                    }
                }
                // Connected from 127.0.0.1, at the port it listens on
                let at = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), local.port());
                if let Some(value) = stream::take(local.port()) {
                    let peer = net.client_addr(at.ip());
                    return Poll::Ready(Ok(
                        Box::new(GlueStream::new(value, at, peer)) as Box<dyn TcpStream>
                    ));
                }
                if wait.is_none() {
                    wait = stream::wait_for(local.port());
                }
                match wait.as_mut().map(|op| Pin::new(op).poll(cx)) {
                    // A connection waits in the glue: take it on the next turn of the loop
                    Some(Poll::Ready(_)) => wait = None,
                    _ => return Poll::Pending,
                }
            }
        }))
    }

    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.local)
    }
}

/// The port is free again; the connections not accepted end (their peers read the end), and the
/// accepts that wait end with an error. The glue fails the connections of `run.network.connect`
/// not taken.
impl Drop for MemoryListener {
    fn drop(&mut self) {
        let port = self.local.port();
        {
            let mut ports = lock(&self.net.0);
            if ports
                .listeners
                .get(&port)
                .is_some_and(|b| Arc::ptr_eq(b, &self.backlog))
            {
                ports.listeners.remove(&port);
            }
        }
        stream::unlistening(port);
        let (pending, wakers) = {
            let mut b = lock(&self.backlog);
            b.closed = true;
            (
                std::mem::take(&mut b.pending),
                std::mem::take(&mut b.wakers),
            )
        };
        drop(pending);
        wakers.into_iter().for_each(Waker::wake);
    }
}

/// One direction of a connection.
#[derive(Default)]
struct Pipe {
    bytes: VecDeque<u8>,
    /// The writing end shut down or closed: the reader reads the end after the bytes.
    ended: bool,
    /// The reading end closed: writes fail.
    reader_gone: bool,
    reader: Option<Waker>,
    writer: Option<Waker>,
}

/// The two directions of a connection: `pipes[0]` goes to the connecting end, `pipes[1]` to the
/// accepted one.
#[derive(Default)]
struct Connection {
    pipes: [Pipe; 2],
}

/// One end of a connection in memory.
pub(crate) struct MemoryStream {
    connection: Arc<Mutex<Connection>>,
    /// The pipe this end reads (the other end reads `1 - side`).
    side: usize,
    local: SocketAddr,
    peer: SocketAddr,
    options: TcpOptions,
}

impl MemoryStream {
    /// The connecting end (at `client`) and the accepted end (at `server`) of a new connection.
    fn pair(client: SocketAddr, server: SocketAddr) -> (MemoryStream, MemoryStream) {
        let connection = Arc::new(Mutex::new(Connection::default()));
        let end = |side, local, peer| MemoryStream {
            connection: Arc::clone(&connection),
            side,
            local,
            peer,
            options: TcpOptions::default(),
        };
        (end(0, client, server), end(1, server, client))
    }
}

impl ByteStream for MemoryStream {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        let connection = Arc::clone(&self.connection);
        let side = self.side;
        Box::pin(poll_fn(move |cx| {
            let mut c = lock(&connection);
            let pipe = &mut c.pipes[side];
            if !pipe.bytes.is_empty() {
                let n = pipe.bytes.len().min(max);
                let bytes: Vec<u8> = pipe.bytes.drain(..n).collect();
                let writer = pipe.writer.take();
                drop(c);
                if let Some(w) = writer {
                    w.wake();
                }
                return Poll::Ready(Ok(bytes));
            }
            if pipe.ended {
                return Poll::Ready(Ok(Vec::new()));
            }
            pipe.reader = Some(cx.waker().clone());
            Poll::Pending
        }))
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let connection = Arc::clone(&self.connection);
        let side = 1 - self.side;
        let mut rest = bytes.to_vec();
        Box::pin(poll_fn(move |cx| {
            let mut c = lock(&connection);
            let pipe = &mut c.pipes[side];
            if pipe.ended {
                return Poll::Ready(Err(HostError::new(
                    HostErrorKind::BrokenPipe,
                    "the stream was shut down for writing",
                )));
            }
            if pipe.reader_gone {
                return Poll::Ready(Err(HostError::new(
                    HostErrorKind::BrokenPipe,
                    "the peer closed the connection",
                )));
            }
            let n = rest
                .len()
                .min(PIPE_CAPACITY.saturating_sub(pipe.bytes.len()));
            pipe.bytes.extend(rest.drain(..n));
            let reader = if n > 0 { pipe.reader.take() } else { None };
            let done = rest.is_empty();
            if !done {
                pipe.writer = Some(cx.waker().clone());
            }
            drop(c);
            if let Some(w) = reader {
                w.wake();
            }
            if done {
                Poll::Ready(Ok(()))
            } else {
                Poll::Pending
            }
        }))
    }
}

impl TcpStream for MemoryStream {
    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.local)
    }

    fn peer_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.peer)
    }

    fn shutdown_write(&mut self) -> Result<(), HostError> {
        let reader = {
            let mut c = lock(&self.connection);
            let pipe = &mut c.pipes[1 - self.side];
            pipe.ended = true;
            pipe.reader.take()
        };
        if let Some(w) = reader {
            w.wake();
        }
        Ok(())
    }

    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        self.options.get(option)
    }

    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        self.options.set(value)
    }
}

/// The options of a TCP stream of the page or of the glue: kept and read back (they change
/// nothing), from the defaults of the hosts.
pub(super) struct TcpOptions(Vec<SocketOptionValue>);

impl Default for TcpOptions {
    fn default() -> TcpOptions {
        TcpOptions(DEFAULT_TCP_OPTIONS.to_vec())
    }
}

impl TcpOptions {
    pub(super) fn get(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        if let Some(v) = self.0.iter().find(|v| v.option() == option) {
            return Ok(*v);
        }
        match option {
            SocketOption::SendBufferSize => Ok(SocketOptionValue::SendBufferSize(PIPE_SIZE)),
            SocketOption::ReceiveBufferSize => Ok(SocketOptionValue::ReceiveBufferSize(PIPE_SIZE)),
            _ => Err(not_tcp_option()),
        }
    }

    pub(super) fn set(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        match value.option() {
            SocketOption::NoDelay
            | SocketOption::KeepAlive
            | SocketOption::SendBufferSize
            | SocketOption::ReceiveBufferSize => {
                self.0.retain(|v| v.option() != value.option());
                self.0.push(value);
                Ok(())
            }
            _ => Err(not_tcp_option()),
        }
    }
}

/// [`PIPE_CAPACITY`] as the size of a buffer of the socket options.
const PIPE_SIZE: u32 = PIPE_CAPACITY as u32;

fn not_tcp_option() -> HostError {
    HostError::unsupported("the option is not one of a TCP stream")
}

/// The end of this side: the peer reads the end of the stream, and its writes fail.
impl Drop for MemoryStream {
    fn drop(&mut self) {
        let wakers = {
            let mut c = lock(&self.connection);
            let [mine, theirs] = c
                .pipes
                .get_disjoint_mut([self.side, 1 - self.side])
                .expect("the two sides of a connection are 0 and 1");
            theirs.ended = true;
            mine.reader_gone = true;
            mine.bytes.clear();
            [theirs.reader.take(), mine.writer.take()]
        };
        for w in wakers.into_iter().flatten() {
            w.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll};

    /// The result of a future that completes at once.
    fn now<T>(mut f: HostFuture<T>) -> Result<T, HostError> {
        match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(r) => r,
            Poll::Pending => panic!("the future waits"),
        }
    }

    /// Whether a future waits.
    fn waits<T>(f: &mut HostFuture<T>) -> bool {
        f.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    }

    fn addr(text: &str) -> SocketAddr {
        text.parse().expect("a socket address")
    }

    /// A `Net` of an isolate on the network `page` only (no `network.connect` or `resolve`).
    trait PageOnly {
        fn net(&self) -> Box<dyn puy_host::Net>;
    }

    impl PageOnly for PageNet {
        fn net(&self) -> Box<dyn puy_host::Net> {
            Box::new(super::super::BrowserNet::new(
                Some(self.clone()),
                false,
                false,
            ))
        }
    }

    // A connection to the port of a listener reaches it from any loopback address, whatever
    // address it listens on; the ends see each other's addresses, and bytes go both ways.
    #[test]
    fn loopback_connection_reaches_the_listener() {
        let net = PageNet::new();
        let mut listener = net.net().tcp_listen(addr("[::]:8080"), 16).unwrap();
        assert_eq!(listener.local_addr().unwrap(), addr("[::]:8080"));
        for (idx, to) in ["127.0.0.1:8080", "127.9.9.9:8080", "[::1]:8080"]
            .into_iter()
            .enumerate()
        {
            let mut client = now(net.net().tcp_connect(addr(to))).unwrap();
            let mut server = now(listener.accept()).unwrap();
            assert_eq!(server.local_addr().unwrap(), addr(to), "{idx}");
            assert_eq!(
                server.peer_addr().unwrap(),
                client.local_addr().unwrap(),
                "{idx}"
            );
            assert_eq!(client.peer_addr().unwrap(), addr(to), "{idx}");
            now(client.write(b"ping")).unwrap();
            assert_eq!(now(server.read(2)).unwrap(), b"pi", "{idx}");
            assert_eq!(now(server.read(10)).unwrap(), b"ng", "{idx}");
            now(server.write(b"pong")).unwrap();
            assert_eq!(now(client.read(10)).unwrap(), b"pong", "{idx}");
        }
    }

    // The connecting ends get the next local port in turn, of the family they connected with.
    #[test]
    fn connecting_ends_get_ports_in_turn() {
        let net = PageNet::new();
        let _listener = net.net().tcp_listen(addr("127.0.0.1:80"), 1).unwrap();
        let a = now(net.net().tcp_connect(addr("127.0.0.1:80"))).unwrap();
        let b = now(net.net().tcp_connect(addr("[::1]:80"))).unwrap();
        assert_eq!(a.local_addr().unwrap(), addr("127.0.0.1:32768"));
        assert_eq!(b.local_addr().unwrap(), addr("[::1]:32769"));
    }

    // Port 0 takes the first free port from 49152; a port in use cannot be listened on again
    // (EADDRINUSE) until its listener is dropped.
    #[test]
    fn ports_of_the_listeners() {
        let net = PageNet::new();
        let a = net.net().tcp_listen(addr("0.0.0.0:0"), 1).unwrap();
        let b = net.net().tcp_listen(addr("127.0.0.1:0"), 1).unwrap();
        assert_eq!(a.local_addr().unwrap(), addr("0.0.0.0:49152"));
        assert_eq!(b.local_addr().unwrap(), addr("127.0.0.1:49153"));
        let again = net.net().tcp_listen(addr("[::1]:49152"), 1).err().unwrap();
        assert_eq!(again.kind, HostErrorKind::AddrInUse);
        assert!(net.listens_on(49152));
        drop(a);
        assert!(!net.listens_on(49152));
        let c = net.net().tcp_listen(addr("0.0.0.0:0"), 1).unwrap();
        assert_eq!(c.local_addr().unwrap(), addr("0.0.0.0:49152"));
    }

    // Outside the loopback addresses the network refuses (not supported), a port without a
    // listener refuses the connection, and TLS, UDP and Unix domain sockets are not supported.
    #[test]
    fn what_the_page_refuses() {
        let mut net = PageNet::new().net();
        let outside = now(net.tcp_connect(addr("93.184.216.34:80")))
            .err()
            .unwrap();
        assert_eq!(outside.kind, HostErrorKind::Unsupported);
        let refused = now(net.tcp_connect(addr("127.0.0.1:81"))).err().unwrap();
        assert_eq!(refused.kind, HostErrorKind::ConnectionRefused);
        assert_eq!(net.tls().err().unwrap().kind, HostErrorKind::Unsupported);
        assert_eq!(
            net.udp_bind(addr("127.0.0.1:0")).err().unwrap().kind,
            HostErrorKind::Unsupported
        );
        assert_eq!(
            now(net.unix_connect("/s")).err().unwrap().kind,
            HostErrorKind::Unsupported
        );
        assert_eq!(
            net.unix_listen("/s", 1).err().unwrap().kind,
            HostErrorKind::Unsupported
        );
    }

    // `localhost` resolves to the loopback address and a numeric address to itself; other names
    // are not found.
    #[test]
    fn names_of_the_page() {
        let mut net = PageNet::new().net();
        for (idx, (name, ip)) in [
            ("localhost", "127.0.0.1"),
            ("LocalHost", "127.0.0.1"),
            ("::1", "::1"),
            ("10.0.0.1", "10.0.0.1"),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                now(net.resolve(name)).unwrap(),
                [ip.parse::<IpAddr>().unwrap()],
                "{idx}"
            );
        }
        let e = now(net.resolve("example.com")).err().unwrap();
        assert_eq!(e.kind, HostErrorKind::HostNotFound);
    }

    // A read waits for bytes and reads the end once the peer shut down its writing; a write past
    // the capacity waits for the reader; after the end, writes fail.
    #[test]
    fn reads_writes_and_the_end() {
        let net = PageNet::new();
        let mut listener = net.net().tcp_listen(addr("127.0.0.1:1"), 1).unwrap();
        let mut client = now(net.net().tcp_connect(addr("127.0.0.1:1"))).unwrap();
        let mut server = now(listener.accept()).unwrap();
        let mut read = server.read(10);
        assert!(waits(&mut read));
        let big = vec![7u8; PIPE_CAPACITY + 1];
        let mut write = client.write(&big);
        assert!(waits(&mut write));
        assert_eq!(now(read).unwrap().len(), 10);
        assert_eq!(now(write), Ok(()));
        assert_eq!(
            now(server.read(usize::MAX)).unwrap().len(),
            PIPE_CAPACITY - 9
        );
        client.shutdown_write().unwrap();
        assert_eq!(now(server.read(10)).unwrap(), Vec::<u8>::new());
        assert_eq!(
            now(client.write(b"x")).err().unwrap().kind,
            HostErrorKind::BrokenPipe
        );
        // The other direction still works until the server closes
        now(server.write(b"bye")).unwrap();
        drop(server);
        assert_eq!(now(client.read(10)).unwrap(), b"bye");
        assert_eq!(now(client.read(10)).unwrap(), Vec::<u8>::new());
    }

    // Closing an end ends the peer's reads and fails its writes.
    #[test]
    fn closing_an_end() {
        let net = PageNet::new();
        let mut listener = net.net().tcp_listen(addr("127.0.0.1:2"), 1).unwrap();
        let mut client = now(net.net().tcp_connect(addr("127.0.0.1:2"))).unwrap();
        let server = now(listener.accept()).unwrap();
        let mut read = client.read(1);
        assert!(waits(&mut read));
        drop(server);
        assert_eq!(now(read).unwrap(), Vec::<u8>::new());
        assert_eq!(
            now(client.write(b"x")).err().unwrap().kind,
            HostErrorKind::BrokenPipe
        );
    }

    // An accept waits for a connection; dropping the listener ends the connections it did not
    // accept.
    #[test]
    fn accept_and_the_backlog() {
        let net = PageNet::new();
        let mut listener = net.net().tcp_listen(addr("127.0.0.1:3"), 1).unwrap();
        let mut accept = listener.accept();
        assert!(waits(&mut accept));
        let _first = now(net.net().tcp_connect(addr("127.0.0.1:3"))).unwrap();
        assert!(now(accept).is_ok());
        let mut second = now(net.net().tcp_connect(addr("127.0.0.1:3"))).unwrap();
        drop(listener);
        assert_eq!(now(second.read(1)).unwrap(), Vec::<u8>::new());
        let refused = now(net.net().tcp_connect(addr("127.0.0.1:3")))
            .err()
            .unwrap();
        assert_eq!(refused.kind, HostErrorKind::ConnectionRefused);
    }

    // Two accepts that wait on one listener are both woken by connections: the second to wait
    // does not take the place of the first.
    #[test]
    fn concurrent_accepts_are_woken() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::Wake;

        struct Count(AtomicUsize);
        impl Wake for Count {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let net = PageNet::new();
        let mut listener = net.net().tcp_listen(addr("127.0.0.1:5"), 1).unwrap();
        let counts = [
            Arc::new(Count(AtomicUsize::new(0))),
            Arc::new(Count(AtomicUsize::new(0))),
        ];
        let wakers = counts.clone().map(Waker::from);
        let mut accepts = [listener.accept(), listener.accept()];
        for (accept, waker) in accepts.iter_mut().zip(&wakers) {
            assert!(
                accept
                    .as_mut()
                    .poll(&mut Context::from_waker(waker))
                    .is_pending()
            );
        }
        let _client = now(net.net().tcp_connect(addr("127.0.0.1:5"))).unwrap();
        for (idx, count) in counts.iter().enumerate() {
            assert_eq!(count.0.load(Ordering::Relaxed), 1, "{idx}");
        }
    }

    // An accept that waits when its listener is closed is woken and ends with an error, as on
    // the other hosts, instead of waiting forever.
    #[test]
    fn closing_the_listener_ends_a_waiting_accept() {
        let net = PageNet::new();
        let mut listener = net.net().tcp_listen(addr("127.0.0.1:6"), 1).unwrap();
        let mut accept = listener.accept();
        assert!(waits(&mut accept));
        drop(listener);
        assert_eq!(now(accept).err().unwrap().kind, HostErrorKind::NotConnected);
    }

    // The options of a TCP stream start with the defaults of the hosts and are read back as set;
    // the options of UDP are not those of a stream.
    #[test]
    fn options_of_a_stream() {
        let net = PageNet::new();
        let _listener = net.net().tcp_listen(addr("127.0.0.1:4"), 1).unwrap();
        let mut s = now(net.net().tcp_connect(addr("127.0.0.1:4"))).unwrap();
        assert_eq!(
            s.option(SocketOption::NoDelay).unwrap(),
            SocketOptionValue::NoDelay(true)
        );
        assert_eq!(
            s.option(SocketOption::ReceiveBufferSize).unwrap(),
            SocketOptionValue::ReceiveBufferSize(PIPE_SIZE)
        );
        s.set_option(SocketOptionValue::KeepAlive(None)).unwrap();
        assert_eq!(
            s.option(SocketOption::KeepAlive).unwrap(),
            SocketOptionValue::KeepAlive(None)
        );
        assert_eq!(
            s.set_option(SocketOptionValue::Broadcast(true))
                .err()
                .unwrap()
                .kind,
            HostErrorKind::Unsupported
        );
    }
}
