//! The section `fetch` (M6-55): the sender of the requests of `THTTPClient` over `fetch`
//! (`docs/design/wasm.md` 3.5, 4.6; `docs/spec/web.md` 2).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `fetch` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! [`install`] adds the sender of the standard library (`puy_stdlib_ext::puy_net_http_client`)
//! to `HostSet::extras`, and `Puy.Net.HttpClient` sends over it. The request crosses to the glue
//! as the bytes of [`encode_request`]; the glue calls `fetch` and completes the operation with
//! the head of the response ([`decode_response`]) and the number of its body in the table of
//! values, which the runtime reads a piece at a time.

use puy_host::{HostError, HostErrorKind, HostFuture, HostSet};
use puy_stdlib_ext::puy_net_http_client::{
    HttpSender, RequestSender, ResponseBody, SendRequest, SentResponse,
};

use crate::value::JsValue;
use crate::wait::{self, Completion, Settled};

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut HostSet) {
    host.extras.insert(HttpSender(Box::new(FetchSender)));
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The flags of an encoded request.
const FOLLOW_REDIRECTS: u8 = 1;
const WITH_COOKIES: u8 = 2;
const HAS_BODY: u8 = 4;

/// The status of a completion that failed: its bytes are the text of the failure.
const FAILED: i32 = 1;

/// The bytes of a request for the glue's `puy_fetch_send`: a byte of flags, then the method, the
/// URL, the count of the headers and each name and value, then the body if it has one. A text or
/// the body is its length (4 bytes, least significant first) and its bytes (UTF-8); so is a
/// count, without the bytes.
pub fn encode_request(request: &SendRequest) -> Vec<u8> {
    let mut out = Vec::new();
    let mut flags = 0;
    if request.follow_redirects {
        flags |= FOLLOW_REDIRECTS;
    }
    if request.with_cookies {
        flags |= WITH_COOKIES;
    }
    if request.body.is_some() {
        flags |= HAS_BODY;
    }
    out.push(flags);
    put_bytes(&mut out, request.method.as_bytes());
    put_bytes(&mut out, request.url.as_bytes());
    put_len(&mut out, request.headers.len());
    for (name, value) in &request.headers {
        put_bytes(&mut out, name.as_bytes());
        put_bytes(&mut out, value.as_bytes());
    }
    if let Some(body) = &request.body {
        put_bytes(&mut out, body);
    }
    out
}

pub(crate) fn put_len(out: &mut Vec<u8>, len: usize) {
    let len = u32::try_from(len).expect("the parts of a request are under 4 GiB in wasm32");
    out.extend_from_slice(&len.to_le_bytes());
}

pub(crate) fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_len(out, bytes.len());
    out.extend_from_slice(bytes);
}

/// The head of a response as the glue completes `puy_fetch_send`: the number of its body in the
/// table of values (4 bytes; 0 for none), the status (2 bytes), the status text, the count of the
/// headers and each name and value, in the form of [`encode_request`].
pub struct Head {
    pub body: u32,
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
}

/// Reads the bytes of [`Head`]; `None` if they are cut short or have more after them.
pub fn decode_response(bytes: &[u8]) -> Option<Head> {
    let mut r = Reader(bytes);
    let body = u32::from_le_bytes(r.take(4)?.try_into().ok()?);
    let status = u16::from_le_bytes(r.take(2)?.try_into().ok()?);
    let status_text = r.text()?;
    let count = r.len()?;
    let mut headers = Vec::new();
    for _ in 0..count {
        headers.push((r.text()?, r.text()?));
    }
    r.0.is_empty().then_some(Head {
        body,
        status,
        status_text,
        headers,
    })
}

/// Reads the bytes of [`encode_request`]'s form (the section `serve` reads its requests so too).
pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl Reader<'_> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&[u8]> {
        let (part, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(part)
    }

    pub(crate) fn len(&mut self) -> Option<usize> {
        let n = u32::from_le_bytes(self.take(4)?.try_into().ok()?);
        usize::try_from(n).ok()
    }

    pub(crate) fn text(&mut self) -> Option<String> {
        let n = self.len()?;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

/// The failure of a completion with the status [`FAILED`], or of bytes the glue got wrong.
fn failure(c: &Completion) -> HostError {
    if c.status == FAILED {
        HostError::new(HostErrorKind::Other, String::from_utf8_lossy(&c.bytes))
    } else {
        HostError::new(
            HostErrorKind::Other,
            format!(
                "internal error: the glue completed a fetch with status {}",
                c.status
            ),
        )
    }
}

/// The sender over the glue's `fetch`.
struct FetchSender;

impl RequestSender for FetchSender {
    fn send(&mut self, request: SendRequest) -> HostFuture<SentResponse> {
        let op = wait::begin();
        let bytes = encode_request(&request);
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe { crate::imports::puy_fetch_send(op.id(), bytes.as_ptr(), bytes.len()) };
        sent(op)
    }
}

/// Waits for the completion of `puy_fetch_send` started as `op`. A response that came as the
/// send was given up (a deadline in the same turn) is dropped at once, which closes and releases
/// its body.
fn sent(op: wait::Operation) -> HostFuture<SentResponse> {
    let op = Settled::new(op, |done| drop(response(done)));
    Box::pin(async move { response(op.await) })
}

/// The response of a completion of `puy_fetch_send`.
fn response(c: Completion) -> Result<SentResponse, HostError> {
    if c.status != 0 {
        return Err(failure(&c));
    }
    let head = decode_response(&c.bytes).ok_or_else(|| {
        HostError::new(
            HostErrorKind::Other,
            "internal error: the glue completed a fetch with a malformed head",
        )
    })?;
    Ok(SentResponse {
        status: head.status,
        status_text: head.status_text,
        headers: head.headers,
        body: (head.body != 0)
            .then(|| Box::new(FetchBody(JsValue::from_handle(head.body))) as Box<dyn ResponseBody>),
    })
}

/// The body of a response: the reader of its stream in the glue's table.
struct FetchBody(JsValue);

impl ResponseBody for FetchBody {
    fn read(&mut self) -> HostFuture<Vec<u8>> {
        let op = wait::begin();
        // SAFETY: an import without pointers
        unsafe { crate::imports::puy_fetch_read(op.id(), self.0.handle()) };
        Box::pin(async move {
            let c = op.await;
            if c.status == 0 {
                Ok(c.bytes)
            } else {
                Err(failure(&c))
            }
        })
    }
}

impl Drop for FetchBody {
    fn drop(&mut self) {
        // The value itself is released after this (`JsValue`)
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        // SAFETY: an import without pointers
        unsafe {
            crate::imports::puy_fetch_close(self.0.handle())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::RELEASED;

    // The bytes of a head with the body `body` and no headers, as the glue writes them.
    fn head(body: u32) -> Vec<u8> {
        [
            &body.to_le_bytes()[..],
            &[200, 0],
            &[2, 0, 0, 0],
            b"OK",
            &[0, 0, 0, 0],
        ]
        .concat()
    }

    // A send given up after the glue completed it but before it was polled again releases the
    // body the completion carries, instead of leaving it in the glue's table.
    #[test]
    fn body_of_a_dropped_send_is_released() {
        let op = wait::begin();
        let id = op.id();
        let send = sent(op);
        wait::complete(
            id,
            Completion {
                status: 0,
                bytes: head(9),
            },
        );
        drop(send);
        assert_eq!(RELEASED.with_borrow(Vec::clone), [9]);
    }

    // A send polled to the end gives the response with its body, which is released only when
    // the response is dropped.
    #[test]
    fn body_of_a_polled_send_is_kept() {
        let op = wait::begin();
        let id = op.id();
        let mut send = sent(op);
        wait::complete(
            id,
            Completion {
                status: 0,
                bytes: head(4),
            },
        );
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let std::task::Poll::Ready(Ok(response)) = send.as_mut().poll(&mut cx) else {
            panic!("the send is done");
        };
        drop(send);
        assert!(RELEASED.with_borrow(Vec::is_empty));
        assert_eq!(response.status, 200);
        drop(response);
        assert_eq!(RELEASED.with_borrow(Vec::clone), [4]);
    }

    // A request crosses as its flags, the method, the URL, the headers and the body, each text
    // and the body preceded by its length; a request without a body has no length for it.
    #[test]
    fn request_bytes() {
        let mut request = SendRequest {
            method: "POST".into(),
            url: "http://h/".into(),
            headers: vec![("A".into(), "é".into())],
            body: Some(b"xy".to_vec()),
            follow_redirects: true,
            with_cookies: false,
        };
        assert_eq!(
            encode_request(&request),
            [
                &[5u8][..],
                &[4, 0, 0, 0],
                b"POST",
                &[9, 0, 0, 0],
                b"http://h/",
                &[1, 0, 0, 0],
                &[1, 0, 0, 0],
                b"A",
                &[2, 0, 0, 0],
                "é".as_bytes(),
                &[2, 0, 0, 0],
                b"xy",
            ]
            .concat()
        );
        request.body = None;
        request.headers.clear();
        request.follow_redirects = false;
        request.with_cookies = true;
        assert_eq!(
            encode_request(&request),
            [
                &[2u8][..],
                &[4, 0, 0, 0],
                b"POST",
                &[9, 0, 0, 0],
                b"http://h/",
                &[0, 0, 0, 0]
            ]
            .concat()
        );
    }

    // The head of a response is read from the bytes the glue writes; bytes cut short or with
    // more after them are not a head.
    #[test]
    fn response_head_bytes() {
        let bytes = [
            &[7u8, 0, 0, 0][..],
            &[200, 0],
            &[2, 0, 0, 0],
            b"OK",
            &[1, 0, 0, 0],
            &[1, 0, 0, 0],
            b"a",
            &[1, 0, 0, 0],
            b"b",
        ]
        .concat();
        let head = decode_response(&bytes).expect("a whole head");
        assert_eq!(
            (
                head.body,
                head.status,
                head.status_text.as_str(),
                head.headers
            ),
            (7, 200, "OK", vec![("a".to_string(), "b".to_string())])
        );
        assert!(decode_response(&bytes[..bytes.len() - 1]).is_none());
        assert!(decode_response(&[bytes.as_slice(), &[0]].concat()).is_none());
    }
}
