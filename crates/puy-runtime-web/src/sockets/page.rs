//! The network inside the page (`docs/design/wasm.md` 4.13.5, 5.12.4 1, `docs/spec/web.md` 6.2):
//! virtual TCP listeners, and connections of bytes in memory to them from the loopback addresses.
//! The connections are Rust only; the glue is told when a listener opens or closes, and hands a
//! listener the connections `run.network.connect(port)` made to it from JavaScript.
//!
//! In a tree of processes (`crate::listeners`) the glue also has the one table of the ports and of
//! the names of pipes, and hands a listener the connections of the other processes. A listener
//! that is passed to a child is **shared**: from then on every connection to it waits in the glue,
//! where the processes that hold it take them, also those that waited here before ([`PageNet::share`]).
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
use std::task::{Context, Poll, Waker};

use puy_host::{
    ByteStream, DEFAULT_TCP_OPTIONS, HostError, HostErrorKind, HostFuture, NamedPipeListener,
    SharedBytes, SocketOption, SocketOptionValue, TcpListener, TcpStream, ready,
};

use super::stream::{self, GlueStream};
use crate::listeners;

/// The ports chosen for port 0: the first free one from here (the dynamic ports of IANA).
const FIRST_DYNAMIC_PORT: u16 = 49152;
/// The local ports of the connecting ends, in turn (the ephemeral ports of Linux).
const CLIENT_PORTS: std::ops::RangeInclusive<u16> = 32768..=60999;
/// The bytes one direction of a connection holds before a write waits for the reader.
const PIPE_CAPACITY: usize = 64 * 1024;

/// What a listener listens on: the port of a loopback address, or the path of a named pipe.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Port(u16),
    Pipe(String),
}

/// The text the glue has the listener under.
impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Key::Port(port) => write!(f, "tcp:{port}"),
            Key::Pipe(path) => write!(f, "pipe:{path}"),
        }
    }
}

impl Key {
    pub(crate) fn in_use(&self) -> HostError {
        let message = match self {
            Key::Port(0) => "no port of the page is free".to_string(),
            Key::Port(port) => format!("the port {port} of the page is in use"),
            Key::Pipe(path) => format!("the pipe {path} is in use"),
        };
        HostError::new(HostErrorKind::AddrInUse, message)
    }

    /// Nobody listens: a port refuses the connection, and the path of a pipe is not there.
    pub(crate) fn no_listener(&self) -> HostError {
        match self {
            Key::Port(port) => HostError::new(
                HostErrorKind::ConnectionRefused,
                format!("no listener of the page is on port {port}"),
            ),
            Key::Pipe(path) => HostError::new(
                HostErrorKind::NotFound,
                format!("no listener is on the pipe {path}"),
            ),
        }
    }
}

/// The listeners of one run of the page.
#[derive(Clone, Default)]
pub(crate) struct PageNet {
    ports: Arc<Mutex<Ports>>,
    /// The run is a process of a tree: the glue has the table of the keys.
    tree: bool,
}

#[derive(Default)]
struct Ports {
    listeners: HashMap<Key, Entry>,
    /// The local port of the next connecting end
    next_client_port: Option<u16>,
}

/// A listener of this process.
#[derive(Clone)]
struct Entry {
    /// Its number in the glue
    number: u32,
    backlog: Arc<Mutex<Backlog>>,
}

/// The connections made to a listener that it has not accepted yet.
#[derive(Default)]
struct Backlog {
    pending: VecDeque<MemoryStream>,
    /// The tasks waiting in `accept`: all are woken, and the first to run takes the connection
    wakers: Vec<Waker>,
    /// The listener was closed: the waiting accepts end
    closed: bool,
    /// The connections wait in the glue instead (`pending` stays empty).
    shared: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic ends the whole runtime (F0001): nothing goes on with a poisoned table
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The port of the first connecting end of the process `pid` of a tree: the processes start apart,
/// so that their ends do not have the same addresses.
fn first_client_port(pid: u32) -> u16 {
    let count = u32::from(*CLIENT_PORTS.end() - *CLIENT_PORTS.start()) + 1;
    // The first process has the PID 2
    let apart = pid.saturating_sub(2).wrapping_mul(1024) % count;
    CLIENT_PORTS.start() + apart as u16
}

impl PageNet {
    /// A network with no listener.
    #[cfg_attr(
        not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
        allow(dead_code)
    )]
    pub(crate) fn new(tree: bool) -> PageNet {
        PageNet {
            tree,
            ..PageNet::default()
        }
    }

    /// Whether a listener of the page is on `port`.
    #[cfg(test)]
    fn listens_on(&self, port: u16) -> bool {
        lock(&self.ports).listeners.contains_key(&Key::Port(port))
    }

    /// Listens on `key` (port 0: the first free port from 49152); `at` is the address to show
    /// for it, whose port becomes that of `key`. The backlog is not limited. In a tree the glue is
    /// asked, which has the keys of the other processes too; else it is told.
    pub(crate) fn listen(&self, key: Key, at: SocketAddr) -> HostFuture<MemoryListener> {
        if self.tree {
            return listeners::listen(self, key, at);
        }
        let port = {
            let ports = lock(&self.ports);
            match key {
                Key::Port(0) => (FIRST_DYNAMIC_PORT..=u16::MAX)
                    .find(|p| !ports.listeners.contains_key(&Key::Port(*p))),
                Key::Port(p) if !ports.listeners.contains_key(&key) => Some(p),
                // The named pipes are only of the runs that may have child processes
                _ => None,
            }
        };
        ready(match port {
            Some(port) => {
                let number = stream::listening(port);
                Ok(self.open(Key::Port(port), SocketAddr::new(at.ip(), port), number))
            }
            None => Err(key.in_use()),
        })
    }

    /// The listener that has the number `number` in the glue, on the key `key`.
    pub(crate) fn open(&self, key: Key, local: SocketAddr, number: u32) -> MemoryListener {
        let entry = Entry {
            number,
            backlog: Arc::default(),
        };
        lock(&self.ports)
            .listeners
            .insert(key.clone(), entry.clone());
        MemoryListener {
            net: self.clone(),
            key,
            local,
            entry,
        }
    }

    /// The listener `number` of the glue that the parent passed: shared from the start.
    pub(crate) fn passed(&self, local: SocketAddr, number: u32) -> MemoryListener {
        let backlog = Backlog {
            shared: true,
            ..Backlog::default()
        };
        // Not in the table: a connection to its port goes to the process that made it, whose
        // queue every process that holds it takes from
        MemoryListener {
            net: self.clone(),
            key: Key::Port(local.port()),
            local,
            entry: Entry {
                number,
                backlog: Arc::new(Mutex::new(backlog)),
            },
        }
    }

    /// Shares the listener `number` with the children it is passed to: the connections that wait
    /// for it move to the glue, and the later ones go there. Nothing to do for one passed to this
    /// process.
    #[cfg_attr(any(unix, windows), allow(dead_code))]
    pub(crate) fn share(&self, number: u32) {
        let backlog = lock(&self.ports)
            .listeners
            .values()
            .find(|entry| entry.number == number)
            .map(|entry| Arc::clone(&entry.backlog));
        let Some(backlog) = backlog else {
            return;
        };
        let pending = {
            let mut b = lock(&backlog);
            b.shared = true;
            std::mem::take(&mut b.pending)
        };
        for stream in pending {
            stream.move_to_glue(number);
        }
    }

    /// The address of a new connecting end, of the family of `to`: the loopback address and the
    /// next local port in turn.
    fn client_addr(&self, to: IpAddr) -> SocketAddr {
        let mut ports = lock(&self.ports);
        let port = ports
            .next_client_port
            .unwrap_or_else(|| first_client_port(crate::process::own_pid()));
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

    /// The connecting end of a new connection to the listener on `key`, at the loopback address
    /// `to`; the other end waits in the listener's backlog, or in the glue for a listener that is
    /// shared or of another process.
    pub(crate) fn connect(&self, key: &Key, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
        let entry = lock(&self.ports).listeners.get(key).cloned();
        let Some(Entry { number, backlog }) = entry else {
            if self.tree {
                return listeners::connect(key, self.client_addr(to.ip()), to);
            }
            return ready(Err(key.no_listener()));
        };
        let local = self.client_addr(to.ip());
        let (wakers, client) = {
            let mut b = lock(&backlog);
            if b.shared {
                drop(b);
                return ready(Ok(Box::new(listeners::dial(number, local, to, &[]))));
            }
            let (client, server) = MemoryStream::pair(local, to);
            b.pending.push_back(server);
            (std::mem::take(&mut b.wakers), client)
        };
        for w in wakers {
            w.wake();
        }
        ready(Ok(Box::new(client)))
    }
}

/// A listener of the page.
pub(crate) struct MemoryListener {
    net: PageNet,
    key: Key,
    local: SocketAddr,
    entry: Entry,
}

fn listener_closed() -> HostError {
    HostError::new(
        HostErrorKind::NotConnected,
        "the listener of the page was closed",
    )
}

impl MemoryListener {
    /// The next connection of the backlog, or of the glue.
    fn next(&self) -> HostFuture<Box<dyn TcpStream>> {
        let Entry { number, backlog } = self.entry.clone();
        let net = self.net.clone();
        let port = self.local.port();
        // The accept of a connection of the glue, while there is none here
        let mut glue = None;
        Box::pin(poll_fn(move |cx| {
            {
                let mut b = lock(&backlog);
                if b.closed {
                    return Poll::Ready(Err(listener_closed()));
                }
                if let Some(stream) = b.pending.pop_front() {
                    return Poll::Ready(Ok(Box::new(stream) as Box<dyn TcpStream>));
                }
                if !b.wakers.iter().any(|w| w.will_wake(cx.waker())) {
                    b.wakers.push(cx.waker().clone());
                }
            }
            let accept = glue.get_or_insert_with(|| stream::accept(number));
            let done = std::task::ready!(Pin::new(accept).poll(cx));
            glue = None;
            Poll::Ready(match stream::accepted(&done) {
                Some((value, ends)) => {
                    let (local, peer) = ends.unwrap_or_else(|| {
                        // From JavaScript: connected from 127.0.0.1, at the port it listens on
                        let at = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
                        (at, net.client_addr(at.ip()))
                    });
                    Ok(Box::new(GlueStream::new(value, local, peer)) as Box<dyn TcpStream>)
                }
                None => Err(listener_closed()),
            })
        }))
    }
}

impl TcpListener for MemoryListener {
    fn accept(&mut self) -> HostFuture<Box<dyn TcpStream>> {
        self.next()
    }

    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.local)
    }

    /// In a tree of processes, the handle a parent passes to a child.
    #[cfg(not(any(unix, windows)))]
    fn os_handle(&self) -> Option<std::rc::Rc<dyn puy_host::OsHandleSource>> {
        let backlog = Arc::clone(&self.entry.backlog);
        self.net
            .tree
            .then(|| listeners::handle_of(self.entry.number, move || lock(&backlog).closed))
    }
}

impl NamedPipeListener for MemoryListener {
    fn accept(&mut self) -> HostFuture<Box<dyn ByteStream>> {
        let next = self.next();
        Box::pin(async move { Ok(next.await? as Box<dyn ByteStream>) })
    }
}

/// The key is free again (with the last process that holds it); the connections not accepted end
/// (their peers read the end), and the accepts that wait end with an error.
impl Drop for MemoryListener {
    fn drop(&mut self) {
        let Entry { number, backlog } = &self.entry;
        {
            let mut ports = lock(&self.net.ports);
            if ports
                .listeners
                .get(&self.key)
                .is_some_and(|entry| Arc::ptr_eq(&entry.backlog, backlog))
            {
                ports.listeners.remove(&self.key);
            }
        }
        stream::unlistening(*number);
        let (pending, wakers) = {
            let mut b = lock(backlog);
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
    /// The connection went to the glue before it was accepted ([`MemoryStream::move_to_glue`]): the
    /// connecting end uses this instead of the pipes.
    moved: Option<GlueStream>,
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

    /// Moves the connection, of which this is the end not accepted yet, to the queue of the
    /// listener `number` of the glue, with what the connecting end has written.
    fn move_to_glue(self, number: u32) {
        let mut c = lock(&self.connection);
        let [to_client, to_server] = &mut c.pipes;
        let sent: Vec<u8> = to_server.bytes.drain(..).collect();
        let mut glue = listeners::dial(number, self.peer, self.local, &sent);
        if to_server.ended {
            // It cannot fail: the glue closes the writing
            let _ = glue.shutdown_write();
        }
        let wakers = [to_client.reader.take(), to_server.writer.take()];
        // Nothing uses it any more once the connecting end is dropped, which closes it
        c.moved = (!to_client.reader_gone).then_some(glue);
        drop(c);
        wakers.into_iter().flatten().for_each(Waker::wake);
    }
}

/// An operation on the connecting end that goes on in the glue, once the connection moved there
/// ([`MemoryStream::move_to_glue`]).
struct Moved<T>(Option<HostFuture<T>>);

impl<T> Moved<T> {
    /// Polls the operation, which `start` starts, if the connection has moved.
    fn poll(
        &mut self,
        connection: &Mutex<Connection>,
        cx: &mut Context<'_>,
        start: impl FnOnce(&mut GlueStream) -> HostFuture<T>,
    ) -> Option<Poll<Result<T, HostError>>> {
        if self.0.is_none() {
            self.0 = lock(connection).moved.as_mut().map(start);
        }
        Some(self.0.as_mut()?.as_mut().poll(cx))
    }
}

impl ByteStream for MemoryStream {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        let connection = Arc::clone(&self.connection);
        let side = self.side;
        let mut moved = Moved(None);
        Box::pin(poll_fn(move |cx| {
            if let Some(read) = moved.poll(&connection, cx, |glue| glue.read(max)) {
                return read;
            }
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
        match puy_host::copied(bytes) {
            Ok(bytes) => self.write_all(bytes),
            Err(e) => ready(Err(e)),
        }
    }

    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        self.write_all(bytes)
    }
}

impl MemoryStream {
    /// Writes `bytes`, which are let go of before the result is there.
    fn write_all(&self, bytes: impl std::ops::Deref<Target = [u8]> + 'static) -> HostFuture<()> {
        let connection = Arc::clone(&self.connection);
        let side = 1 - self.side;
        let mut bytes = Some(bytes);
        let mut written = 0;
        let mut moved = Moved(None);
        let mut poll = move |cx: &mut Context<'_>, bytes: &[u8]| {
            let rest = &bytes[written..];
            if let Some(write) = moved.poll(&connection, cx, |glue| glue.write(rest)) {
                return write;
            }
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
            pipe.bytes.extend(&rest[..n]);
            written += n;
            let reader = if n > 0 { pipe.reader.take() } else { None };
            let done = written == bytes.len();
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
        };
        Box::pin(poll_fn(move |cx| {
            let result = poll(cx, bytes.as_deref().expect("not polled after it ended"));
            if result.is_ready() {
                bytes = None;
            }
            result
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
            if let Some(glue) = &mut c.moved {
                return glue.shutdown_write();
            }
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
        let (wakers, moved) = {
            let mut c = lock(&self.connection);
            // The connecting end closes a connection of the glue
            let moved = if self.side == 0 { c.moved.take() } else { None };
            let [mine, theirs] = c
                .pipes
                .get_disjoint_mut([self.side, 1 - self.side])
                .expect("the two sides of a connection are 0 and 1");
            theirs.ended = true;
            mine.reader_gone = true;
            mine.bytes.clear();
            ([theirs.reader.take(), mine.writer.take()], moved)
        };
        drop(moved);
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
        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("[::]:8080"), 16)).unwrap();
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
        let net = PageNet::new(false);
        let _listener = now(net.net().tcp_listen(addr("127.0.0.1:80"), 1)).unwrap();
        let a = now(net.net().tcp_connect(addr("127.0.0.1:80"))).unwrap();
        let b = now(net.net().tcp_connect(addr("[::1]:80"))).unwrap();
        assert_eq!(a.local_addr().unwrap(), addr("127.0.0.1:32768"));
        assert_eq!(b.local_addr().unwrap(), addr("[::1]:32769"));
    }

    // Port 0 takes the first free port from 49152; a port in use cannot be listened on again
    // (EADDRINUSE) until its listener is dropped.
    #[test]
    fn ports_of_the_listeners() {
        let net = PageNet::new(false);
        let a = now(net.net().tcp_listen(addr("0.0.0.0:0"), 1)).unwrap();
        let b = now(net.net().tcp_listen(addr("127.0.0.1:0"), 1)).unwrap();
        assert_eq!(a.local_addr().unwrap(), addr("0.0.0.0:49152"));
        assert_eq!(b.local_addr().unwrap(), addr("127.0.0.1:49153"));
        let again = now(net.net().tcp_listen(addr("[::1]:49152"), 1))
            .err()
            .unwrap();
        assert_eq!(again.kind, HostErrorKind::AddrInUse);
        assert!(net.listens_on(49152));
        drop(a);
        assert!(!net.listens_on(49152));
        let c = now(net.net().tcp_listen(addr("0.0.0.0:0"), 1)).unwrap();
        assert_eq!(c.local_addr().unwrap(), addr("0.0.0.0:49152"));
    }

    // Outside the loopback addresses the network refuses (not supported), a port without a
    // listener refuses the connection, and TLS, UDP and Unix domain sockets are not supported.
    #[test]
    fn what_the_page_refuses() {
        let mut net = PageNet::new(false).net();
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
        let mut net = PageNet::new(false).net();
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
        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("127.0.0.1:1"), 1)).unwrap();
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

    // Sharing a listener moves the connection that waits for it to the glue, with what the client
    // wrote and the end of its writing; its reads go on there, a client that is gone keeps
    // nothing, and the later connections go to the glue at once.
    #[test]
    fn sharing_moves_the_waiting_connections() {
        use crate::listeners::DIALED;
        use crate::value::RELEASED;

        let net = PageNet::new(false);
        let _listener = now(net.net().tcp_listen(addr("127.0.0.1:7"), 1)).unwrap();
        let mut client = now(net.net().tcp_connect(addr("127.0.0.1:7"))).unwrap();
        now(client.write(b"early")).unwrap();
        client.shutdown_write().unwrap();
        let mut read = client.read(10);
        assert!(waits(&mut read));
        let mut gone = now(net.net().tcp_connect(addr("127.0.0.1:7"))).unwrap();
        now(gone.write(b"bye")).unwrap();
        drop(gone);
        net.share(7);
        let ends = |port: u16| SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        assert_eq!(
            DIALED.take(),
            [
                (7, ends(32768), addr("127.0.0.1:7"), b"early".to_vec()),
                (7, ends(32769), addr("127.0.0.1:7"), b"bye".to_vec()),
            ]
        );
        // The streams of the client that is gone are closed, not those of the other
        assert_eq!(RELEASED.with_borrow(Vec::len), 1);
        assert!(waits(&mut read));
        let _later = now(net.net().tcp_connect(addr("127.0.0.1:7"))).unwrap();
        assert_eq!(DIALED.take().len(), 1);
        drop(client);
        assert_eq!(RELEASED.with_borrow(Vec::len), 2);
    }

    /// The allocator of the tests of this crate: one that refuses large blocks under the mark while
    /// [`REFUSES`] says so.
    struct Refusing;

    thread_local! {
        static REFUSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    #[global_allocator]
    static ALLOC: Refusing = Refusing;

    // SAFETY: delegates to the system's allocator, or returns null for a refusal
    unsafe impl std::alloc::GlobalAlloc for Refusing {
        unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
            if layout.size() >= 1 << 20 && puy_host::alloc::in_fallible() && REFUSES.get() {
                return std::ptr::null_mut();
            }
            unsafe { std::alloc::System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
            unsafe { std::alloc::System.dealloc(ptr, layout) }
        }
    }

    // A write keeps a copy of the bytes, which is `EOutOfMemory` when the system refuses it: nothing
    // was sent, and the stream goes on. Bytes that are shared are not copied, and they are let go of
    // before the write ends, so that the program can change its array again.
    #[test]
    fn a_write_copies_or_shares_the_bytes() {
        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("127.0.0.1:8"), 1)).unwrap();
        let mut client = now(net.net().tcp_connect(addr("127.0.0.1:8"))).unwrap();
        let mut server = now(listener.accept()).unwrap();
        let mut data = vec![7; 1 << 20];
        data[1] = 8;
        data[(1 << 20) - 2] = 9;
        REFUSES.set(true);
        let refused = now(client.write(&data)).err().unwrap();
        assert_eq!(refused.kind, HostErrorKind::OutOfMemory);
        let data = Arc::new(data);
        let bytes = SharedBytes::new(data.clone(), 1..(1 << 20) - 1).unwrap();
        let mut write = client.write_shared(bytes);
        assert!(waits(&mut write));
        assert_eq!(Arc::strong_count(&data), 2);
        let mut received = Vec::new();
        while received.len() < (1 << 20) - 2 - PIPE_CAPACITY {
            received.extend(now(server.read(usize::MAX)).unwrap());
            let done = !waits(&mut write);
            assert_eq!(done, Arc::strong_count(&data) == 1);
        }
        REFUSES.set(false);
        received.extend(now(server.read(usize::MAX)).unwrap());
        assert!(received == data[1..(1 << 20) - 1]);
    }

    // A write that is dropped while it waits (a deadline or a cancellation) lets go of the bytes.
    #[test]
    fn a_dropped_write_lets_go_of_the_bytes() {
        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("127.0.0.1:9"), 1)).unwrap();
        let mut client = now(net.net().tcp_connect(addr("127.0.0.1:9"))).unwrap();
        let _server = now(listener.accept()).unwrap();
        let data = Arc::new(vec![7; 2 * PIPE_CAPACITY]);
        let bytes = SharedBytes::new(data.clone(), 0..2 * PIPE_CAPACITY).unwrap();
        let mut write = client.write_shared(bytes);
        assert!(waits(&mut write));
        assert_eq!(Arc::strong_count(&data), 2);
        drop(write);
        assert_eq!(Arc::strong_count(&data), 1);
    }

    // The connecting ends of the processes of a tree start at ports of their own.
    #[test]
    fn processes_connect_from_ports_apart() {
        for (pid, port) in [(0, 32768), (2, 32768), (3, 33792), (30, 33208)] {
            assert_eq!(first_client_port(pid), port, "{pid}");
        }
    }

    // Closing an end ends the peer's reads and fails its writes.
    #[test]
    fn closing_an_end() {
        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("127.0.0.1:2"), 1)).unwrap();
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
        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("127.0.0.1:3"), 1)).unwrap();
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

        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("127.0.0.1:5"), 1)).unwrap();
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
        let net = PageNet::new(false);
        let mut listener = now(net.net().tcp_listen(addr("127.0.0.1:6"), 1)).unwrap();
        let mut accept = listener.accept();
        assert!(waits(&mut accept));
        drop(listener);
        assert_eq!(now(accept).err().unwrap().kind, HostErrorKind::NotConnected);
    }

    // The options of a TCP stream start with the defaults of the hosts and are read back as set;
    // the options of UDP are not those of a stream.
    #[test]
    fn options_of_a_stream() {
        let net = PageNet::new(false);
        let _listener = now(net.net().tcp_listen(addr("127.0.0.1:4"), 1)).unwrap();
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
