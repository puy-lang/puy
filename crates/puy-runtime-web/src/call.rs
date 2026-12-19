//! The section `call` (M6-57): the calls of Pascal functions from JavaScript (`Puy.Browser`;
//! `docs/design/wasm.md` 4.8, `docs/spec/web.md` 3.6).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `call` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! The glue keeps the calls JavaScript made (`run.call(name, …args)`) in a queue. [`install`]
//! adds a source of calls (`puy_stdlib_ext::puy_browser`) to `HostSet::extras`, and
//! `TBrowser.Run` receives through it: a receive takes the first call of the queue
//! (`puy_call_take`) only when it gives it to the task, so a receive given up (a canceled or
//! stopped `Run`) loses none; while the queue is empty, it waits for the operation
//! `puy_call_wait`. The answer goes back with `puy_call_reply`.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use puy_host::{HostError, HostErrorKind, HostFuture};
use puy_stdlib_ext::puy_browser::{BrowserCalls, CallReply, CallSource, IncomingCall};

use crate::wait::{self, Operation};

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut puy_host::HostSet) {
    host.extras
        .insert(BrowserCalls(Box::new(GlueCalls::default())));
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

// The statuses of `puy_call_reply` (`docs/spec/web.md` 3.6)
const REPLY_VALUE: u32 = 0;
const REPLY_ERROR: u32 = 1;

/// The calls of the glue's queue, for the isolate of one `HostSet`.
#[derive(Default)]
struct GlueCalls {
    state: Rc<RefCell<Receiving>>,
}

/// Whether the receives of an isolate were stopped, and the task of the one that waits.
#[derive(Default)]
struct Receiving {
    stopped: bool,
    waker: Option<Waker>,
}

impl CallSource for GlueCalls {
    fn receive(&mut self) -> HostFuture<Option<IncomingCall>> {
        Box::pin(Receive {
            state: Rc::clone(&self.state),
            wait: None,
            waker: None,
        })
    }

    fn stop(&mut self) {
        let waker = {
            let mut s = self.state.borrow_mut();
            s.stopped = true;
            s.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    fn resume(&mut self) {
        self.state.borrow_mut().stopped = false;
    }

    fn reply(&mut self, id: u32, reply: CallReply) {
        let (status, bytes) = encode_reply(&reply);
        // SAFETY: the glue reads `len` bytes at the pointer during the call
        unsafe { crate::imports::puy_call_reply(id, status, bytes.as_ptr(), bytes.len()) }
    }
}

/// A receive: the first call of the glue's queue, `None` once stopped.
struct Receive {
    state: Rc<RefCell<Receiving>>,
    /// The operation `puy_call_wait` while the queue is empty.
    wait: Option<Operation>,
    /// The waker this receive left in `state` for `stop`.
    waker: Option<Waker>,
}

impl Receive {
    /// The receive ends: its waker leaves `state` (another receive's stays), so that a later
    /// `stop` wakes no task that does not wait here.
    fn forget_waker(&mut self) {
        if let Some(mine) = self.waker.take() {
            let mut s = self.state.borrow_mut();
            if s.waker.as_ref().is_some_and(|w| w.will_wake(&mine)) {
                s.waker = None;
            }
        }
    }
}

impl Drop for Receive {
    fn drop(&mut self) {
        self.forget_waker();
    }
}

impl Future for Receive {
    type Output = Result<Option<IncomingCall>, HostError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        loop {
            if self.state.borrow().stopped {
                // Dropping the wait tells the glue (`puy_cancel`)
                self.wait = None;
                self.forget_waker();
                return Poll::Ready(Ok(None));
            }
            if let Some(bytes) = take_call() {
                self.wait = None;
                self.forget_waker();
                return Poll::Ready(decode_call(&bytes).map(Some).ok_or_else(|| {
                    HostError::new(HostErrorKind::Other, "the glue gave a malformed call")
                }));
            }
            let op = self.wait.get_or_insert_with(|| {
                let op = wait::begin();
                // SAFETY: an import without pointers
                unsafe { crate::imports::puy_call_wait(op.id()) };
                op
            });
            match Pin::new(op).poll(cx) {
                // A call is in the queue: take it on the next turn of the loop
                Poll::Ready(_) => self.wait = None,
                Poll::Pending => {
                    let waker = cx.waker().clone();
                    self.state.borrow_mut().waker = Some(waker.clone());
                    self.waker = Some(waker);
                    return Poll::Pending;
                }
            }
        }
    }
}

/// The first call of the glue's queue, taken out of it; `None` if the queue is empty.
fn take_call() -> Option<Vec<u8>> {
    // SAFETY: with no room, the glue writes nothing and only gives the length
    let len = unsafe { crate::imports::puy_call_take(std::ptr::null_mut(), 0) };
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    // SAFETY: the glue writes at most `buf.len()` bytes at the pointer
    let taken = unsafe { crate::imports::puy_call_take(buf.as_mut_ptr(), buf.len()) };
    // Nothing else runs between the two imports: the first call is the same one
    debug_assert_eq!(taken, len, "the first call of the queue did not change");
    Some(buf)
}

/// Reads the bytes of a call as `puy_call_take` writes them: the number of the call (4 bytes,
/// least significant first), the name, the arguments (the text of a JSON array) and the count of
/// the byte arrays and each of them. A text or a byte array is its length (4 bytes) and its
/// bytes (UTF-8); so is a count, without the bytes. `None` if they are malformed.
pub fn decode_call(bytes: &[u8]) -> Option<IncomingCall> {
    let mut r = Reader(bytes);
    let id = r.u32()?;
    let name = r.text()?;
    let args = r.text()?;
    let count = r.u32()?;
    let mut blobs = Vec::new();
    for _ in 0..count {
        blobs.push(r.bytes()?.to_vec());
    }
    r.0.is_empty().then_some(IncomingCall {
        id,
        name,
        args,
        bytes: blobs,
    })
}

/// The status and the bytes of `puy_call_reply` for `reply`: [`REPLY_VALUE`] and the JSON (empty
/// for none) with the count of the byte arrays and each of them, or [`REPLY_ERROR`] and the class
/// name and the message, in the form of [`decode_call`].
pub fn encode_reply(reply: &CallReply) -> (u32, Vec<u8>) {
    let mut out = Vec::new();
    match reply {
        CallReply::Value { json, bytes } => {
            put_bytes(&mut out, json.as_bytes());
            put_len(&mut out, bytes.len());
            for b in bytes {
                put_bytes(&mut out, b);
            }
            (REPLY_VALUE, out)
        }
        CallReply::Error {
            class_name,
            message,
        } => {
            put_bytes(&mut out, class_name.as_bytes());
            put_bytes(&mut out, message.as_bytes());
            (REPLY_ERROR, out)
        }
    }
}

fn put_len(out: &mut Vec<u8>, len: usize) {
    let len = u32::try_from(len).expect("the parts of an answer are under 4 GiB in wasm32");
    out.extend_from_slice(&len.to_le_bytes());
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_len(out, bytes.len());
    out.extend_from_slice(bytes);
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(part)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = usize::try_from(self.u32()?).ok()?;
        self.take(n)
    }

    fn text(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?.to_vec()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A call as the glue writes it: the number, the name, the JSON of the arguments and the byte
    // arrays, each length least significant byte first.
    #[test]
    fn call_is_decoded() {
        let bytes = [
            &[7, 0, 0, 0][..],
            &[3, 0, 0, 0],
            b"add",
            &[3, 0, 0, 0],
            b"[1]",
            &[1, 0, 0, 0],
            &[2, 0, 0, 0, 0xff, 0x00],
        ]
        .concat();
        assert_eq!(
            decode_call(&bytes),
            Some(IncomingCall {
                id: 7,
                name: "add".into(),
                args: "[1]".into(),
                bytes: vec![vec![0xff, 0x00]],
            })
        );
    }

    // Bytes cut short or with more after them are not a call.
    #[test]
    fn malformed_call_is_refused() {
        let call = [&[1, 0, 0, 0][..], &[0; 4], &[2, 0, 0, 0], b"[]", &[0; 4]].concat();
        assert!(decode_call(&call).is_some());
        for (idx, bad) in [&call[..call.len() - 1], &[call.as_slice(), &[0]].concat()]
            .into_iter()
            .enumerate()
        {
            assert_eq!(decode_call(bad), None, "{idx}");
        }
    }

    // A value is its JSON and its byte arrays; an exception its class name and message.
    #[test]
    fn replies_are_encoded() {
        let value = CallReply::Value {
            json: "{}".into(),
            bytes: vec![vec![1, 2]],
        };
        assert_eq!(
            encode_reply(&value),
            (
                0,
                vec![2, 0, 0, 0, b'{', b'}', 1, 0, 0, 0, 2, 0, 0, 0, 1, 2]
            )
        );
        let error = CallReply::Error {
            class_name: "E".into(),
            message: "no".into(),
        };
        assert_eq!(
            encode_reply(&error),
            (1, vec![1, 0, 0, 0, b'E', 2, 0, 0, 0, b'n', b'o'])
        );
    }
}
