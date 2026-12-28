//! The section `listeners` (M7-80): the listeners and the names of pipes the processes of a tree
//! share, and the listeners a parent passes to its children (`docs/spec/web.md` 3.11, 6.2;
//! `docs/design/web-processes.md` 5).
//!
//! A section of the runtime (`docs/spec/web.md` 2). The first process of the tree has the one table
//! of the ports and the names in its glue; the runtime asks the glue to listen ([`listen`]), and
//! to connect to what this process does not listen on itself ([`connect`]). The listeners and
//! their connections are those of `crate::sockets`, whose table ([`PageNet`]) keeps what stays in
//! this process in Rust.
//!
//! A parent passes a listener by a handle that stands for the number of the listener in the glue
//! (`puy_host::HostHandle`), as an OS handle does on the other targets. The section `process` asks
//! [`encode`] for the records of the listeners of a child, whose tags start at [`TAG_FIRST`]; the
//! glue's section of the same name reads them (`record`).

use std::cell::Cell;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use puy_host::{
    ByteStream, HostError, HostFuture, HostSet, NamedPipeListener, OwnedOsHandle, TcpListener,
    TcpStream,
};

use crate::sockets::stream::unlistening;
use crate::sockets::{GlueStream, Key, MemoryListener, PageNet};
use crate::value::JsValue;
use crate::wait::{self, Completion, Operation, Settled};

/// The first tag of the section's records in the request of a child (16 to 31): the number of a
/// listener passed, in the order they are passed (4 bytes, little-endian).
#[cfg_attr(any(unix, windows), allow(dead_code))]
pub(crate) const TAG_FIRST: u8 = 16;

/// The directory of the paths of the named pipes, as Unix has one: only names, as the browser has
/// no files.
pub(crate) const PIPE_DIRECTORY: &str = "/tmp";

/// A connection over a pipe has no addresses.
const NO_ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut HostSet) {
    let _ = host;
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The number `index` of a completion (4 bytes each, little-endian).
fn word(done: &Completion, index: usize) -> Option<u32> {
    let bytes = done.bytes.get(4 * index..4 * index + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// Listens on `key` in the network of the tree ([`PageNet::listen`]).
pub(crate) fn listen(net: &PageNet, key: Key, at: SocketAddr) -> HostFuture<MemoryListener> {
    let op = wait::begin();
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        let (name, at) = (key.to_string(), at.to_string());
        // SAFETY: the glue reads the bytes at the pointers during the call
        unsafe {
            crate::imports::puy_net_listen(
                op.id(),
                name.as_ptr(),
                name.len(),
                at.as_ptr(),
                at.len(),
            )
        };
    }
    listened(op, net.clone(), key, at)
}

/// Waits for the completion of `puy_net_listen` started as `op`. A listener that came as the call
/// was given up is closed.
fn listened(op: Operation, net: PageNet, key: Key, at: SocketAddr) -> HostFuture<MemoryListener> {
    let op = Settled::new(op, |done| {
        if let Some(number) = word(&done, 0) {
            unlistening(number);
        }
    });
    Box::pin(async move {
        let done = op.await;
        let (Some(number), Some(port)) = (word(&done, 0), word(&done, 1)) else {
            return Err(key.in_use());
        };
        let port = port as u16;
        let key = match key {
            Key::Port(_) => Key::Port(port),
            pipe => pipe,
        };
        Ok(net.open(key, SocketAddr::new(at.ip(), port), number))
    })
}

/// The addresses of the two ends of a connection, as the glue hands them on.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn ends(from: SocketAddr, to: SocketAddr) -> String {
    format!("{from}\n{to}")
}

/// Connects from `from` to the listener of the tree on `key`, at `to`: that of another process, or
/// one of this process that only its children hold any more.
pub(crate) fn connect(
    key: &Key,
    from: SocketAddr,
    to: SocketAddr,
) -> HostFuture<Box<dyn TcpStream>> {
    let op = wait::begin();
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        let (name, ends) = (key.to_string(), ends(from, to));
        // SAFETY: the glue reads the bytes at the pointers during the call
        unsafe {
            crate::imports::puy_net_connect(
                op.id(),
                name.as_ptr(),
                name.len(),
                ends.as_ptr(),
                ends.len(),
            )
        };
    }
    connected(op, key.clone(), from, to)
}

/// Waits for the completion of `puy_net_connect` started as `op`. A connection that came as the
/// call was given up is closed.
fn connected(
    op: Operation,
    key: Key,
    from: SocketAddr,
    to: SocketAddr,
) -> HostFuture<Box<dyn TcpStream>> {
    let stream = move |done: &Completion| {
        let value = JsValue::from_handle(word(done, 0)?);
        Some(GlueStream::new(value, from, to))
    };
    let op = Settled::new(op, move |done| drop(stream(&done)));
    Box::pin(async move {
        match stream(&op.await) {
            Some(stream) => Ok(Box::new(stream) as Box<dyn TcpStream>),
            None => Err(key.no_listener()),
        }
    })
}

/// Puts a connection from `from` to `to` in the queue of the listener `number`, with `sent`
/// written by the connecting end, which it returns.
pub(crate) fn dial(number: u32, from: SocketAddr, to: SocketAddr, sent: &[u8]) -> GlueStream {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    let handle = {
        let ends = ends(from, to);
        // SAFETY: the glue reads the bytes at the pointers during the call
        unsafe {
            crate::imports::puy_net_dial(
                number,
                ends.as_ptr(),
                ends.len(),
                sent.as_ptr(),
                sent.len(),
            )
        }
    };
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    let handle = {
        #[cfg(test)]
        DIALED.with_borrow_mut(|d| d.push((number, from, to, sent.to_vec())));
        let _ = (number, sent);
        1
    };
    GlueStream::new(JsValue::from_handle(handle), from, to)
}

#[cfg(test)]
type Dialed = (u32, SocketAddr, SocketAddr, Vec<u8>);

#[cfg(test)]
thread_local! {
    // What `dial` was called with (the unit tests)
    pub(crate) static DIALED: std::cell::RefCell<Vec<Dialed>> = const { std::cell::RefCell::new(Vec::new()) };
}

// ---- The named pipes ----

/// Listens on the pipe at `path`, for a run of a tree of processes.
pub(crate) fn pipe_listen(net: &PageNet, path: &str) -> HostFuture<Box<dyn NamedPipeListener>> {
    let listen = net.listen(Key::Pipe(path.to_string()), NO_ADDRESS);
    Box::pin(async move { Ok(Box::new(listen.await?) as Box<dyn NamedPipeListener>) })
}

/// Connects to the pipe at `path`.
pub(crate) fn pipe_connect(net: &PageNet, path: &str) -> HostFuture<Option<Box<dyn ByteStream>>> {
    let connect = net.connect(&Key::Pipe(path.to_string()), NO_ADDRESS);
    Box::pin(async move { Ok(Some(connect.await? as Box<dyn ByteStream>)) })
}

// ---- Passing a listener ----

thread_local! {
    /// The listeners the parent passed were taken.
    static TAKEN: Cell<bool> = const { Cell::new(false) };
}

/// The listeners the parent passed, for the first call of the process; none for the others.
pub(crate) fn passed(net: &PageNet) -> Vec<Box<dyn TcpListener>> {
    if TAKEN.replace(true) {
        return Vec::new();
    }
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    let text = crate::imports::read_text(crate::imports::puy_net_passed);
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    let text = String::new();
    passed_of(&text)
        .into_iter()
        .map(|(number, at)| Box::new(net.passed(at, number)) as Box<dyn TcpListener>)
        .collect()
}

/// The lines of `puy_net_passed`: the number of a listener and the address it listens on.
fn passed_of(text: &str) -> Vec<(u32, SocketAddr)> {
    text.lines()
        .map(|line| {
            let (number, at) = line.split_once(' ')?;
            Some((number.parse().ok()?, at.parse().ok()?))
        })
        .map(|listener| listener.expect("the glue gives the number and the address of a listener"))
        .collect()
}

/// Appends the records of the listeners passed to a child (`TCommand.PassListener`).
pub(crate) fn encode(listeners: &[Arc<OwnedOsHandle>], out: &mut Vec<u8>) -> Result<(), HostError> {
    #[cfg(any(unix, windows))]
    {
        // Only the unit tests run there, whose listeners have no handles
        let _ = (listeners, out);
    }
    #[cfg(not(any(unix, windows)))]
    for listener in listeners {
        let OwnedOsHandle::Host(handle) = &**listener;
        crate::config::write_record(out, TAG_FIRST, &handle.get().number.to_le_bytes());
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
pub(crate) use handle::handle_of;

/// The handle of a listener: its number in the glue.
#[cfg(not(any(unix, windows)))]
mod handle {
    use std::rc::Rc;

    use puy_host::{HostHandle, HostHandleOps, OsHandlePin, OsHandleSource, RawOsHandle};

    use super::unlistening;

    static OPS: HostHandleOps = HostHandleOps {
        duplicate,
        close: unlistening,
    };

    /// Holds the listener once more, for a child: from now on its connections wait in the glue.
    fn duplicate(number: u32) -> std::io::Result<u32> {
        hold(number);
        if let Some(net) = crate::sockets::listeners() {
            net.share(number);
        }
        Ok(number)
    }

    fn hold(number: u32) {
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_net_hold(number) }
    }

    /// Ends a hold when dropped.
    struct Hold(u32);

    impl Drop for Hold {
        fn drop(&mut self) {
            unlistening(self.0);
        }
    }

    struct Source<F> {
        number: u32,
        closed: F,
        /// Each pin has a clone.
        pins: Rc<()>,
    }

    /// The handle the listener `number` lends, until `closed` says that it is closed.
    pub(crate) fn handle_of(
        number: u32,
        closed: impl Fn() -> bool + 'static,
    ) -> Rc<dyn OsHandleSource> {
        Rc::new(Source {
            number,
            closed,
            pins: Rc::new(()),
        })
    }

    impl<F: Fn() -> bool> OsHandleSource for Source<F> {
        fn is_closed(&self) -> bool {
            (self.closed)()
        }

        fn is_pinned(&self) -> bool {
            Rc::strong_count(&self.pins) > 1
        }

        fn pin(&self) -> Option<OsHandlePin> {
            if self.is_closed() {
                return None;
            }
            hold(self.number);
            let raw = RawOsHandle::Host(HostHandle {
                number: self.number,
                ops: &OPS,
            });
            let keep = Box::new((Hold(self.number), Rc::clone(&self.pins)));
            // SAFETY: the hold keeps the listener of the glue open until `keep` is dropped
            Some(unsafe { OsHandlePin::new(raw, keep) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use puy_host::HostErrorKind;
    use std::task::{Context, Poll, Waker};

    fn addr(text: &str) -> SocketAddr {
        text.parse().expect("a socket address")
    }

    fn done(status: i32, numbers: &[u32]) -> Completion {
        Completion {
            status,
            bytes: numbers.iter().flat_map(|n| n.to_le_bytes()).collect(),
        }
    }

    fn poll<T>(f: &mut HostFuture<T>) -> Poll<Result<T, HostError>> {
        f.as_mut().poll(&mut Context::from_waker(Waker::noop()))
    }

    // Listening in a tree waits for the glue, which chooses the port 0 stands for; a key in use is
    // refused.
    #[test]
    fn listening_waits_for_the_table() {
        let net = PageNet::new(true);
        let op = wait::begin();
        let id = op.id();
        let mut call = listened(op, net.clone(), Key::Port(0), addr("[::]:0"));
        assert!(poll(&mut call).is_pending());
        wait::complete(id, done(0, &[7, 49153]));
        let Poll::Ready(Ok(listener)) = poll(&mut call) else {
            panic!("the listener did not come");
        };
        assert_eq!(listener.local_addr().unwrap(), addr("[::]:49153"));
        let op = wait::begin();
        let id = op.id();
        let mut call = listened(op, net, Key::Pipe("/tmp/x".into()), NO_ADDRESS);
        wait::complete(id, done(1, &[]));
        let Poll::Ready(Err(e)) = poll(&mut call) else {
            panic!("a name in use was listened on");
        };
        assert_eq!(e.kind, HostErrorKind::AddrInUse);
    }

    // A connection to another process has the addresses it was made with; without a listener a port
    // refuses, and the path of a pipe is not found.
    #[test]
    fn connecting_to_another_process() {
        let (from, to) = (addr("127.0.0.1:40000"), addr("127.0.0.1:80"));
        for (idx, (key, status, kind)) in [
            (Key::Port(80), 0, None),
            (Key::Port(80), 1, Some(HostErrorKind::ConnectionRefused)),
            (Key::Pipe("/tmp/x".into()), 1, Some(HostErrorKind::NotFound)),
        ]
        .into_iter()
        .enumerate()
        {
            let op = wait::begin();
            let id = op.id();
            let mut call = connected(op, key, from, to);
            wait::complete(id, done(status, if status == 0 { &[5] } else { &[] }));
            let Poll::Ready(result) = poll(&mut call) else {
                panic!("{idx}: the connection waits");
            };
            match result {
                Ok(stream) => {
                    assert_eq!(stream.local_addr().unwrap(), from, "{idx}");
                    assert_eq!(stream.peer_addr().unwrap(), to, "{idx}");
                    assert_eq!(kind, None, "{idx}");
                }
                Err(e) => assert_eq!(Some(e.kind), kind, "{idx}"),
            }
        }
    }

    // The passed listeners come one per line, in their order.
    #[test]
    fn lines_of_the_passed_listeners() {
        assert_eq!(
            passed_of("3 127.0.0.1:49152\n4 [::]:80\n"),
            [(3, addr("127.0.0.1:49152")), (4, addr("[::]:80"))]
        );
        assert_eq!(passed_of(""), []);
    }
}
