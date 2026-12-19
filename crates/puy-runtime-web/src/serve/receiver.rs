//! The receiver of the requests the page sends to the listeners of the network inside the page
//! (`docs/design/wasm.md` 4.13.4, 5.12.4 2, `docs/spec/web.md` 3.7): the requests of
//! `run.network.fetch(port, request)`, which the Playground's Service Worker relays from the
//! preview's `iframe`.
//!
//! The glue keeps the requests of each open port in a queue. A take of the queue takes the first
//! request (`puy_serve_take`) only when it gives it to the task, so a take given up loses none;
//! while the queue is empty it waits for the operation `puy_serve_wait`. The request is a value
//! of the glue's table: the body is read a piece at a time (`puy_serve_read`), the head of the
//! response and the pieces of its body go back with `puy_serve_respond` and
//! `puy_serve_write`, and `puy_serve_finish` ends it. A response left without a head or cut
//! short is given up with `puy_serve_abandon`.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use puy_host::{HostError, HostErrorKind, HostFuture};
use puy_stdlib_ext::puy_net_http_server::{
    ReceivedRequest, RequestBody, RequestQueue, RequestReceiver, Responder, ResponseSink,
};

use crate::fetch::{Reader, put_bytes, put_len};
use crate::value::JsValue;
use crate::wait::{self, Operation};

/// The flag of a request that has a body.
const HAS_BODY: u8 = 1;
/// The status of a completion that failed: its bytes are the text of the failure.
const FAILED: i32 = 1;
/// The status of `puy_serve_wait` when the queue ended: no request will come.
const CLOSED: i32 = 1;

/// The receiver of an isolate: each queue it opens is a port of the glue.
pub(crate) struct GlueReceiver;

impl RequestReceiver for GlueReceiver {
    fn open(&mut self, port: u16) -> Option<Box<dyn RequestQueue>> {
        // SAFETY: an import without pointers
        let lane = unsafe { crate::imports::puy_serve_open(u32::from(port)) };
        Some(Box::new(Lane(lane)))
    }
}

/// The requests of one port, in the glue's queue.
struct Lane(u32);

impl RequestQueue for Lane {
    fn next(&mut self) -> HostFuture<Option<ReceivedRequest>> {
        Box::pin(Take {
            lane: self.0,
            wait: None,
        })
    }
}

/// The server takes no more requests on the port: the glue answers them itself (503).
impl Drop for Lane {
    fn drop(&mut self) {
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_serve_close(self.0) }
    }
}

/// A take of the first request of a lane.
struct Take {
    lane: u32,
    /// The operation `puy_serve_wait` while the queue is empty.
    wait: Option<Operation>,
}

impl Future for Take {
    type Output = Result<Option<ReceivedRequest>, HostError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        loop {
            if let Some(bytes) = take_request(self.lane) {
                self.wait = None;
                return Poll::Ready(decode_request(&bytes).map(Some).ok_or_else(|| {
                    HostError::new(HostErrorKind::Other, "the glue gave a malformed request")
                }));
            }
            let lane = self.lane;
            let op = self.wait.get_or_insert_with(|| {
                let op = wait::begin();
                // SAFETY: an import without pointers
                unsafe { crate::imports::puy_serve_wait(op.id(), lane) };
                op
            });
            match Pin::new(op).poll(cx) {
                Poll::Ready(done) if done.status == CLOSED => {
                    self.wait = None;
                    return Poll::Ready(Ok(None));
                }
                // A request is in the queue: take it on the next turn of the loop
                Poll::Ready(_) => self.wait = None,
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// The first request of the lane, taken out of its queue; `None` if the queue is empty.
fn take_request(lane: u32) -> Option<Vec<u8>> {
    // SAFETY: with no room, the glue writes nothing and only gives the length
    let len = unsafe { crate::imports::puy_serve_take(lane, std::ptr::null_mut(), 0) };
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    // SAFETY: the glue writes at most `buf.len()` bytes at the pointer
    let taken = unsafe { crate::imports::puy_serve_take(lane, buf.as_mut_ptr(), buf.len()) };
    // Nothing else runs between the two imports: the first request is the same one
    debug_assert_eq!(taken, len, "the first request of the queue did not change");
    Some(buf)
}

/// The parts of a request as `puy_serve_take` writes them.
#[derive(Debug, PartialEq, Eq)]
pub struct RequestHead {
    /// The number of the request in the glue's table.
    pub handle: u32,
    pub has_body: bool,
    pub method: String,
    pub scheme: String,
    pub authority: String,
    pub path_with_query: String,
    pub headers: Vec<(String, String)>,
}

/// Reads the bytes of a request: its number (4 bytes, least significant first), a byte of flags
/// ([`HAS_BODY`]), the method, the scheme, the authority, the path with the query, the count of
/// the headers and each name and value, in the form of `crate::fetch::encode_request`. `None`
/// if they are cut short or have more after them.
pub fn decode_head(bytes: &[u8]) -> Option<RequestHead> {
    let mut r = Reader(bytes);
    let handle = u32::from_le_bytes(r.take(4)?.try_into().ok()?);
    let flags = r.take(1)?[0];
    let method = r.text()?;
    let scheme = r.text()?;
    let authority = r.text()?;
    let path_with_query = r.text()?;
    let count = r.len()?;
    let mut headers = Vec::new();
    for _ in 0..count {
        headers.push((r.text()?, r.text()?));
    }
    r.0.is_empty().then_some(RequestHead {
        handle,
        has_body: flags & HAS_BODY != 0,
        method,
        scheme,
        authority,
        path_with_query,
        headers,
    })
}

/// The request of the bytes of `puy_serve_take`, which takes over its value of the table.
fn decode_request(bytes: &[u8]) -> Option<ReceivedRequest> {
    let head = decode_head(bytes)?;
    let request = Rc::new(JsValue::from_handle(head.handle));
    Some(ReceivedRequest {
        method: head.method,
        scheme: head.scheme,
        authority: head.authority,
        path_with_query: head.path_with_query,
        headers: head.headers,
        body: head
            .has_body
            .then(|| Box::new(Body(Rc::clone(&request))) as Box<dyn RequestBody>),
        responder: Box::new(GlueResponder(Some(request))),
    })
}

/// The bytes of the headers of a response for `puy_serve_respond`: their count and each name
/// and value, in the form of [`decode_head`].
pub fn encode_headers(headers: &[(String, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    put_len(&mut out, headers.len());
    for (name, value) in headers {
        put_bytes(&mut out, name.as_bytes());
        put_bytes(&mut out, value.as_bytes());
    }
    out
}

/// The failure of a completion with the status [`FAILED`], or of a status the glue got wrong.
fn failure(status: i32, bytes: &[u8], what: &str) -> HostError {
    if status == FAILED {
        HostError::new(HostErrorKind::Other, String::from_utf8_lossy(bytes))
    } else {
        HostError::new(
            HostErrorKind::Other,
            format!("internal error: the glue completed {what} with status {status}"),
        )
    }
}

/// The body of a request.
struct Body(Rc<JsValue>);

impl RequestBody for Body {
    fn read(&mut self) -> HostFuture<Vec<u8>> {
        let op = wait::begin();
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_serve_read(op.id(), self.0.handle()) };
        Box::pin(async move {
            let c = op.await;
            if c.status == 0 {
                Ok(c.bytes)
            } else {
                Err(failure(c.status, &c.bytes, "a read of a request"))
            }
        })
    }
}

/// Answers a request; `None` once it answered.
struct GlueResponder(Option<Rc<JsValue>>);

impl Responder for GlueResponder {
    fn respond(
        mut self: Box<Self>,
        status: u16,
        headers: Vec<(String, String)>,
    ) -> Box<dyn ResponseSink> {
        let request = self.0.take().expect("a request is answered once");
        let bytes = encode_headers(&headers);
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe {
            crate::imports::puy_serve_respond(
                request.handle(),
                u32::from(status),
                bytes.as_ptr(),
                bytes.len(),
            )
        };
        Box::new(GlueSink(Some(request)))
    }
}

/// Unanswered: the glue fails the request.
impl Drop for GlueResponder {
    fn drop(&mut self) {
        if let Some(request) = self.0.take() {
            abandon(&request);
        }
    }
}

fn abandon(request: &JsValue) {
    // SAFETY: an import without pointers
    unsafe { crate::imports::puy_serve_abandon(request.handle()) }
}

/// The body of a response; `None` once finished.
struct GlueSink(Option<Rc<JsValue>>);

impl GlueSink {
    fn request(&self) -> &JsValue {
        self.0.as_ref().expect("the sink is used until it finishes")
    }
}

impl ResponseSink for GlueSink {
    fn write(&mut self, piece: Vec<u8>) -> HostFuture<()> {
        let op = wait::begin();
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe {
            crate::imports::puy_serve_write(
                op.id(),
                self.request().handle(),
                piece.as_ptr(),
                piece.len(),
            )
        };
        Box::pin(async move {
            let c = op.await;
            if c.status == 0 {
                Ok(())
            } else {
                Err(failure(c.status, &c.bytes, "a write of a response"))
            }
        })
    }

    fn finish(mut self: Box<Self>) {
        if let Some(request) = self.0.take() {
            // SAFETY: an import without pointers
            unsafe { crate::imports::puy_serve_finish(request.handle()) }
        }
    }

    fn closed(&mut self) -> HostFuture<()> {
        let op = wait::begin();
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_serve_closed(op.id(), self.request().handle()) };
        Box::pin(async move {
            op.await;
            Ok(())
        })
    }
}

/// Cut short: the glue fails the body of the response.
impl Drop for GlueSink {
    fn drop(&mut self) {
        if let Some(request) = self.0.take() {
            abandon(&request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A request crosses as its number, its flags, the method, the scheme, the authority, the
    // path and the headers, each text preceded by its length; bytes cut short or with more after
    // them are not a request.
    #[test]
    fn request_head_bytes() {
        let bytes = [
            &[9u8, 0, 0, 0][..],
            &[1],
            &[4, 0, 0, 0],
            b"POST",
            &[4, 0, 0, 0],
            b"http",
            &[14, 0, 0, 0],
            b"localhost:8080",
            &[5, 0, 0, 0],
            b"/a?b=",
            &[1, 0, 0, 0],
            &[1, 0, 0, 0],
            b"x",
            &[2, 0, 0, 0],
            "é".as_bytes(),
        ]
        .concat();
        assert_eq!(
            decode_head(&bytes),
            Some(RequestHead {
                handle: 9,
                has_body: true,
                method: "POST".into(),
                scheme: "http".into(),
                authority: "localhost:8080".into(),
                path_with_query: "/a?b=".into(),
                headers: vec![("x".into(), "é".into())],
            })
        );
        assert!(decode_head(&bytes[..bytes.len() - 1]).is_none());
        assert!(decode_head(&[bytes.as_slice(), &[0]].concat()).is_none());
    }

    // The headers of a response cross as their count and each name and value.
    #[test]
    fn response_header_bytes() {
        assert_eq!(
            encode_headers(&[("A".into(), "1".into()), ("B".into(), String::new())]),
            [
                &[2u8, 0, 0, 0][..],
                &[1, 0, 0, 0],
                b"A",
                &[1, 0, 0, 0],
                b"1",
                &[1, 0, 0, 0],
                b"B",
                &[0, 0, 0, 0],
            ]
            .concat()
        );
        assert_eq!(encode_headers(&[]), [0, 0, 0, 0]);
    }
}
