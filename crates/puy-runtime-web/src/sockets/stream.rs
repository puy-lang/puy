//! The connections over a pair of byte streams of the glue (`docs/design/wasm.md` 4.13.5,
//! `docs/spec/web.md` 3.8): those `network.connect({ address, port })` makes outside the page,
//! those `run.network.connect(port)` makes from JavaScript to a listener of the page, and those
//! between the processes of a tree (`crate::listeners`). The
//! glue keeps the pair `{ readable, writable }` in its table of values; the runtime reads a piece
//! at a time, writes and waits for the write, ends the writing and closes by the number.
//!
//! The functions of the imports do nothing outside the browser (the unit tests), where no glue
//! answers: no connection of the glue comes there.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use puy_host::{
    ByteStream, HostError, HostErrorKind, HostFuture, SocketOption, SocketOptionValue, TcpStream,
};

use super::page::TcpOptions;
use crate::value::JsValue;
use crate::wait::{self, Completion, Operation, Settled};

// The statuses of the completions (`docs/spec/web.md` 3.8)
const FAILED: i32 = 1;
/// `puy_sock_connect`: `network.connect` gave no pair of streams (the text says why).
const NOT_STREAMS: i32 = 2;
/// `puy_sock_resolve`: `network.resolve` gave no array of addresses (the text says why).
const NOT_ADDRESSES: i32 = 2;

/// Tells the glue that a listener of the page opened on `port`: its number there.
pub(super) fn listening(port: u16) -> u32 {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    // SAFETY: an import without pointers
    return unsafe { crate::imports::puy_sock_listen(u32::from(port)) };
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    u32::from(port)
}

/// Tells the glue that a hold of the listener `number` ended.
pub(crate) fn unlistening(number: u32) {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    // SAFETY: an import without pointers
    unsafe {
        crate::imports::puy_sock_unlisten(number)
    };
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    let _ = number;
}

/// The next connection to the listener `number` that comes from outside the runtime. One that came
/// as the accept was given up goes back to the glue, for the next accept.
pub(super) fn accept(number: u32) -> Settled<impl FnOnce(Completion) + Unpin> {
    let op = wait::begin();
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    // SAFETY: an import without pointers
    unsafe {
        crate::imports::puy_sock_accept(op.id(), number)
    };
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    let _ = number;
    Settled::new(op, move |done| {
        if let Some((value, _)) = accepted(&done) {
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            // SAFETY: an import without pointers
            unsafe {
                crate::imports::puy_sock_return(number, value.handle())
            };
            drop(value);
        }
    })
}

/// The connection of a completion of [`accept`] and the addresses of the accepted and the
/// connecting end (none for one of `run.network.connect`); `None` when the listener closed.
pub(super) fn accepted(done: &Completion) -> Option<(JsValue, Option<(SocketAddr, SocketAddr)>)> {
    let (handle, ends) = done.bytes.split_first_chunk::<4>()?;
    let value = JsValue::from_handle(u32::from_le_bytes(*handle));
    let ends = std::str::from_utf8(ends).ok().and_then(|text| {
        let (from, to) = text.split_once('\n')?;
        Some((to.parse().ok()?, from.parse().ok()?))
    });
    Some((value, ends))
}

/// Connects to `to` outside the page with `network.connect`.
pub(super) fn connect(to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
    let op = wait::begin();
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        // The address without brackets: the port is apart
        let address = to.ip().to_string();
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe {
            crate::imports::puy_sock_connect(
                op.id(),
                address.as_ptr(),
                address.len(),
                u32::from(to.port()),
            )
        };
    }
    connected(op, to)
}

/// Waits for the completion of `puy_sock_connect` to `to` started as `op`. A pair of streams that
/// came as the connect was given up (a deadline in the same turn) is closed and released.
fn connected(op: Operation, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
    let op = Settled::new(op, move |done| drop(stream_of(done, to)));
    Box::pin(async move { stream_of(op.await, to) })
}

/// The connection of a completion of `puy_sock_connect` to `to`: its own address is not known
/// (the unspecified address of the family, port 0).
fn stream_of(done: Completion, to: SocketAddr) -> Result<Box<dyn TcpStream>, HostError> {
    match done.status {
        0 => {
            let handle = done
                .bytes
                .first_chunk::<4>()
                .ok_or_else(|| HostError::other("the glue gave no streams"))?;
            let local = match to.ip() {
                IpAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
                IpAddr::V6(_) => SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
            };
            let value = JsValue::from_handle(u32::from_le_bytes(*handle));
            Ok(Box::new(GlueStream::new(value, local, to)))
        }
        NOT_STREAMS => Err(HostError::other(String::from_utf8_lossy(&done.bytes))),
        _ => Err(HostError::new(
            HostErrorKind::ConnectionRefused,
            format!("network.connect refused {to}"),
        )),
    }
}

/// Resolves `name` with `network.resolve`.
pub(super) fn resolve(name: &str) -> HostFuture<Vec<IpAddr>> {
    let op = wait::begin();
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    // SAFETY: the glue reads `len` bytes at the pointer during the call
    unsafe {
        crate::imports::puy_sock_resolve(op.id(), name.as_ptr(), name.len())
    };
    let name = name.to_string();
    Box::pin(async move { addresses(op.await, &name) })
}

/// The addresses of a completion of `puy_sock_resolve` for `name`: one per line. None, or the
/// failure of the function, is a name not found.
fn addresses(done: Completion, name: &str) -> Result<Vec<IpAddr>, HostError> {
    let not_found = || {
        HostError::new(
            HostErrorKind::HostNotFound,
            format!("network.resolve found no address of {name}"),
        )
    };
    match done.status {
        0 => {
            let text = String::from_utf8_lossy(&done.bytes);
            let ips = text
                .lines()
                .map(|line| {
                    line.parse::<IpAddr>().map_err(|_| {
                        HostError::other(format!(
                            "network.resolve gave what is not an address: {line}"
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            if ips.is_empty() {
                Err(not_found())
            } else {
                Ok(ips)
            }
        }
        NOT_ADDRESSES => Err(HostError::other(String::from_utf8_lossy(&done.bytes))),
        _ => Err(not_found()),
    }
}

/// What a read given up got, for the next read: the bytes past what was asked for, and the end.
#[derive(Default)]
struct Kept {
    bytes: VecDeque<u8>,
    ended: bool,
}

impl Kept {
    /// At most `max` of the bytes kept, or the end once they are read.
    fn take(&mut self, max: usize) -> Option<Vec<u8>> {
        if !self.bytes.is_empty() {
            let n = self.bytes.len().min(max);
            return Some(self.bytes.drain(..n).collect());
        }
        self.ended.then(Vec::new)
    }

    /// Keeps a piece the glue gave (none: the end).
    fn keep(&mut self, piece: Vec<u8>) {
        if piece.is_empty() {
            self.ended = true;
        } else {
            self.bytes.extend(piece);
        }
    }
}

fn lock(kept: &Mutex<Kept>) -> MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A connection over a pair of streams in the glue's table (also a standard stream of a child
/// process, whose other direction is not used; `crate::process`).
pub(crate) struct GlueStream {
    // The imports that use it exist only in the browser
    #[cfg_attr(
        not(all(target_arch = "wasm32", target_os = "unknown")),
        allow(dead_code)
    )]
    value: JsValue,
    local: SocketAddr,
    peer: SocketAddr,
    options: TcpOptions,
    // Behind a `Mutex` as the connections of the page are, one of which may become this
    kept: Arc<Mutex<Kept>>,
}

impl GlueStream {
    pub(crate) fn new(value: JsValue, local: SocketAddr, peer: SocketAddr) -> GlueStream {
        GlueStream {
            value,
            local,
            peer,
            options: TcpOptions::default(),
            kept: Arc::default(),
        }
    }

    /// The number of the pair in the glue's table.
    #[cfg_attr(any(unix, windows), allow(dead_code))]
    pub(crate) fn number(&self) -> u32 {
        self.value.handle()
    }

    /// At most `max` of the bytes the glue gave and nobody has read, or the end after them; `None`
    /// when the glue has to be asked.
    pub(crate) fn unread(&self, max: usize) -> Option<Vec<u8>> {
        lock(&self.kept).take(max)
    }

    /// Whether [`unread`](Self::unread) gives something.
    pub(crate) fn has_unread(&self) -> bool {
        let kept = lock(&self.kept);
        kept.ended || !kept.bytes.is_empty()
    }

    /// Takes the bytes the glue gave and nobody has read, for the next holder of the pair.
    #[cfg_attr(any(unix, windows), allow(dead_code))]
    pub(crate) fn take_unread(&self) -> Vec<u8> {
        std::mem::take(&mut lock(&self.kept).bytes).into()
    }

    /// Waits for the completion of `puy_sock_read` started as `op`, for at most `max` bytes. The
    /// rest of the piece, and a piece that came as the read was given up, stay for the next read.
    fn reading(&self, op: Operation, max: usize) -> HostFuture<Vec<u8>> {
        let kept = Arc::clone(&self.kept);
        let late = Arc::clone(&self.kept);
        let op = Settled::new(op, move |done| {
            if done.status == 0 {
                lock(&late).keep(done.bytes);
            }
        });
        Box::pin(async move {
            let done = op.await;
            if done.status != 0 {
                return Err(HostError::new(
                    HostErrorKind::ConnectionReset,
                    String::from_utf8_lossy(&done.bytes),
                ));
            }
            let mut kept = lock(&kept);
            kept.keep(done.bytes);
            Ok(kept.take(max).unwrap_or_default())
        })
    }
}

impl ByteStream for GlueStream {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        if let Some(bytes) = self.unread(max) {
            return puy_host::ready(Ok(bytes));
        }
        let op = wait::begin();
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        // SAFETY: an import without pointers
        unsafe {
            crate::imports::puy_sock_read(op.id(), self.value.handle())
        };
        self.reading(op, max)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let op = wait::begin();
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        // SAFETY: the glue copies the bytes at the pointer during the call
        unsafe {
            crate::imports::puy_sock_write(
                op.id(),
                self.value.handle(),
                bytes.as_ptr(),
                bytes.len(),
            )
        };
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        let _ = bytes;
        Box::pin(async move {
            let done = op.await;
            if done.status == FAILED {
                Err(HostError::new(
                    HostErrorKind::BrokenPipe,
                    String::from_utf8_lossy(&done.bytes),
                ))
            } else {
                Ok(())
            }
        })
    }
}

impl TcpStream for GlueStream {
    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.local)
    }

    fn peer_addr(&self) -> Result<SocketAddr, HostError> {
        Ok(self.peer)
    }

    fn shutdown_write(&mut self) -> Result<(), HostError> {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        // SAFETY: an import without pointers
        unsafe {
            crate::imports::puy_sock_shutdown(self.value.handle())
        };
        Ok(())
    }

    fn option(&self, option: SocketOption) -> Result<SocketOptionValue, HostError> {
        self.options.get(option)
    }

    fn set_option(&mut self, value: SocketOptionValue) -> Result<(), HostError> {
        self.options.set(value)
    }
}

/// Closes the streams; the value is released after.
impl Drop for GlueStream {
    fn drop(&mut self) {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        // SAFETY: an import without pointers
        unsafe {
            crate::imports::puy_sock_close(self.value.handle())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::RELEASED;
    use std::task::{Context, Poll, Waker};

    fn done(status: i32, bytes: &[u8]) -> Completion {
        Completion {
            status,
            bytes: bytes.to_vec(),
        }
    }

    fn poll_now<T>(f: &mut HostFuture<T>) -> Poll<Result<T, HostError>> {
        f.as_mut().poll(&mut Context::from_waker(Waker::noop()))
    }

    fn addr(text: &str) -> SocketAddr {
        text.parse().expect("a socket address")
    }

    fn stream(handle: u32) -> GlueStream {
        GlueStream::new(
            JsValue::from_handle(handle),
            addr("0.0.0.0:0"),
            addr("192.0.2.10:7"),
        )
    }

    // A piece larger than a read asks for is given over the next reads without asking the glue
    // (outside the browser, asking would wait forever), then the end is read and stays.
    #[test]
    fn pieces_larger_than_a_read() {
        let mut s = stream(1);
        let op = wait::begin();
        let id = op.id();
        let mut read = s.reading(op, 3);
        assert!(poll_now(&mut read).is_pending());
        wait::complete(id, done(0, b"hello"));
        assert!(matches!(poll_now(&mut read), Poll::Ready(Ok(b)) if b == b"hel"));
        assert!(matches!(poll_now(&mut s.read(10)), Poll::Ready(Ok(b)) if b == b"lo"));
        let op = wait::begin();
        let id = op.id();
        let mut end = s.reading(op, 10);
        wait::complete(id, done(0, b""));
        assert!(matches!(poll_now(&mut end), Poll::Ready(Ok(b)) if b.is_empty()));
        assert!(matches!(poll_now(&mut s.read(10)), Poll::Ready(Ok(b)) if b.is_empty()));
    }

    // A read given up after the glue completed it keeps the piece for the next read; a failed
    // read is a reset connection.
    #[test]
    fn piece_of_a_dropped_read_is_kept() {
        let mut s = stream(2);
        let op = wait::begin();
        let id = op.id();
        let read = s.reading(op, 10);
        wait::complete(id, done(0, b"late"));
        drop(read);
        assert!(matches!(poll_now(&mut s.read(10)), Poll::Ready(Ok(b)) if b == b"late"));
        let op = wait::begin();
        let id = op.id();
        let mut failed = s.reading(op, 10);
        wait::complete(id, done(FAILED, b"cut"));
        assert!(matches!(
            poll_now(&mut failed),
            Poll::Ready(Err(e)) if e.kind == HostErrorKind::ConnectionReset
        ));
    }

    // A connection outside the page has the peer it was made to and an unspecified address of
    // the same family; a refusal is a refused connection, and what is not a pair of streams an
    // error with the glue's text.
    #[test]
    fn completions_of_a_connect() {
        let to = addr("[2001:db8::1]:443");
        let s = stream_of(done(0, &5u32.to_le_bytes()), to).expect("a connection");
        assert_eq!(s.peer_addr().unwrap(), to);
        assert_eq!(s.local_addr().unwrap(), addr("[::]:0"));
        let refused = stream_of(done(FAILED, b""), to).err().expect("refused");
        assert_eq!(refused.kind, HostErrorKind::ConnectionRefused);
        let wrong = stream_of(done(NOT_STREAMS, b"no streams"), to)
            .err()
            .expect("not streams");
        assert_eq!(
            (wrong.kind, wrong.message.as_str()),
            (HostErrorKind::Other, "no streams")
        );
    }

    // An accepted connection comes with the addresses of its ends, the connecting one first; one of
    // JavaScript has none, and a closed listener gives no connection.
    #[test]
    fn completions_of_an_accept() {
        let bytes = [&3u32.to_le_bytes()[..], b"127.0.0.1:32768\n[::1]:80"].concat();
        let (value, ends) = accepted(&done(0, &bytes)).expect("a connection");
        assert_eq!(value.handle(), 3);
        assert_eq!(ends, Some((addr("[::1]:80"), addr("127.0.0.1:32768"))));
        let (_, ends) = accepted(&done(0, &4u32.to_le_bytes())).expect("a connection");
        assert_eq!(ends, None);
        assert!(accepted(&done(FAILED, b"")).is_none());
    }

    // A connect given up after the glue completed it closes and releases the streams, instead of
    // leaving them in the glue's table.
    #[test]
    fn streams_of_a_dropped_connect_are_released() {
        let op = wait::begin();
        let id = op.id();
        let connect = connected(op, addr("192.0.2.10:7"));
        wait::complete(id, done(0, &9u32.to_le_bytes()));
        drop(connect);
        assert_eq!(RELEASED.with_borrow(Vec::clone), [9]);
    }

    // The addresses of `network.resolve` come one per line; none is a name not found, and a line
    // that is not an address an error.
    #[test]
    fn completions_of_a_resolve() {
        assert_eq!(
            addresses(done(0, b"192.0.2.10\n2001:db8::1"), "a").unwrap(),
            [
                "192.0.2.10".parse::<IpAddr>().unwrap(),
                "2001:db8::1".parse().unwrap()
            ]
        );
        for (idx, (status, bytes, kind)) in [
            (0, &b""[..], HostErrorKind::HostNotFound),
            (FAILED, b"", HostErrorKind::HostNotFound),
            (0, b"nowhere", HostErrorKind::Other),
            (NOT_ADDRESSES, b"not an array", HostErrorKind::Other),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                addresses(done(status, bytes), "a").err().unwrap().kind,
                kind,
                "{idx}"
            );
        }
    }
}
