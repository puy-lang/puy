//! The section `websocket` (M6-56): the WebSocket client over the browser's `WebSocket`
//! (`docs/design/wasm.md` 4.7, `docs/spec/web.md` 3.5).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `websocket` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! The glue keeps each `WebSocket` in its table of values, with the messages that came and were
//! not received yet; `Puy.Net.WebSocket` reaches it through `HostSet::websocket`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use puy_host::{
    HostError, HostErrorKind, HostFuture, WebSocketClient, WebSocketConnection, WebSocketEvent,
};

use crate::value::JsValue;
use crate::wait::{self, Completion, Settled};

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut puy_host::HostSet) {
    host.websocket = Some(Box::new(BrowserWebSocket));
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

// The statuses of the completions (`docs/spec/web.md` 3.5)
const CONNECTED: i32 = 0;
const REFUSED: i32 = 1;
const SENT: i32 = 0;
const TEXT: i32 = 0;
const BINARY: i32 = 1;
const CLOSED: i32 = 2;
const TOO_BIG: i32 = 3;
// The code of `puy_ws_close` that gives the connection up
const ABORT: u32 = u32::MAX;

/// The browser's `WebSocket`.
struct BrowserWebSocket;

impl WebSocketClient for BrowserWebSocket {
    fn connect(
        &mut self,
        url: &str,
        protocols: &[String],
        max_message_size: u32,
    ) -> HostFuture<Box<dyn WebSocketConnection>> {
        let op = wait::begin();
        let protocols = protocols.join("\n");
        start_connect(op.id(), url, &protocols, max_message_size);
        // A connection that opened as the call was given up is closed and released
        let op = Settled::new(op, |done| drop(connected(done)));
        Box::pin(async move { connected(op.await) })
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn start_connect(op: u32, url: &str, protocols: &str, max: u32) {
    // SAFETY: the glue reads the bytes at the pointers during the call
    unsafe {
        crate::imports::puy_ws_connect(
            op,
            url.as_ptr(),
            url.len(),
            protocols.as_ptr(),
            protocols.len(),
            max,
        );
    }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn start_connect(op: u32, url: &str, protocols: &str, max: u32) {
    let _ = (op, url, protocols, max);
    unreachable!("the browser's WebSocket exists only in the browser")
}

/// The connection of a completion of `puy_ws_connect`.
fn connected(done: Completion) -> Result<Box<dyn WebSocketConnection>, HostError> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    match done.status {
        CONNECTED => {
            let (handle, protocol) = done
                .bytes
                .split_first_chunk::<4>()
                .ok_or_else(|| HostError::other("the glue gave no WebSocket"))?;
            Ok(Box::new(BrowserConnection {
                value: JsValue::from_handle(u32::from_le_bytes(*handle)),
                protocol: text(protocol),
                kept: Rc::default(),
            }))
        }
        REFUSED => Err(HostError::new(
            HostErrorKind::InvalidInput,
            text(&done.bytes),
        )),
        _ => Err(HostError::new(
            HostErrorKind::ConnectionRefused,
            "the WebSocket connection failed",
        )),
    }
}

/// One `WebSocket` of the glue's table.
struct BrowserConnection {
    value: JsValue,
    protocol: String,
    // The events a receive given up got from the glue, for the next receive
    kept: Rc<RefCell<VecDeque<WebSocketEvent>>>,
}

impl WebSocketConnection for BrowserConnection {
    fn protocol(&self) -> String {
        self.protocol.clone()
    }

    fn send(&mut self, data: &[u8], text: bool) -> HostFuture<()> {
        let op = wait::begin();
        start_send(op.id(), self.value.handle(), text, data);
        Box::pin(async move {
            match op.await.status {
                SENT => Ok(()),
                _ => Err(HostError::new(
                    HostErrorKind::BrokenPipe,
                    "the WebSocket is closing or closed",
                )),
            }
        })
    }

    fn receive(&mut self) -> HostFuture<WebSocketEvent> {
        if let Some(e) = self.kept.borrow_mut().pop_front() {
            return puy_host::ready(Ok(e));
        }
        let op = wait::begin();
        start_receive(op.id(), self.value.handle());
        // An event that came as the receive was given up stays for the next one
        let kept = Rc::clone(&self.kept);
        let op = Settled::new(op, move |done| {
            if let Ok(e) = event(done) {
                kept.borrow_mut().push_back(e);
            }
        });
        Box::pin(async move { event(op.await) })
    }

    fn close(&mut self, code: Option<u16>, reason: &str) {
        close(self.value.handle(), code.map_or(0, u32::from), reason);
    }
}

impl Drop for BrowserConnection {
    fn drop(&mut self) {
        // The value is released after: the glue gives the WebSocket up while it still has it,
        // which ends a receive that waits
        close(self.value.handle(), ABORT, "");
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn start_send(op: u32, handle: u32, text: bool, data: &[u8]) {
    // SAFETY: the glue copies the bytes at the pointer during the call
    unsafe { crate::imports::puy_ws_send(op, handle, u32::from(text), data.as_ptr(), data.len()) }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn start_receive(op: u32, handle: u32) {
    // SAFETY: an import without pointers
    unsafe { crate::imports::puy_ws_receive(op, handle) }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn close(handle: u32, code: u32, reason: &str) {
    // SAFETY: the glue reads the bytes at the pointer during the call
    unsafe { crate::imports::puy_ws_close(handle, code, reason.as_ptr(), reason.len()) }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn start_send(op: u32, handle: u32, text: bool, data: &[u8]) {
    let _ = (op, handle, text, data);
    unreachable!("the browser's WebSocket exists only in the browser")
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn start_receive(op: u32, handle: u32) {
    let _ = (op, handle);
    unreachable!("the browser's WebSocket exists only in the browser")
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn close(handle: u32, code: u32, reason: &str) {
    let _ = (handle, code, reason);
}

/// The event of a completion of `puy_ws_receive`.
fn event(done: Completion) -> Result<WebSocketEvent, HostError> {
    let bad = || HostError::other("the glue gave a malformed WebSocket event");
    match done.status {
        TEXT | BINARY => Ok(WebSocketEvent::Message {
            text: done.status == TEXT,
            data: done.bytes,
        }),
        CLOSED => {
            let (head, reason) = done.bytes.split_first_chunk::<3>().ok_or_else(bad)?;
            Ok(WebSocketEvent::Closed {
                code: u16::from_le_bytes([head[0], head[1]]),
                clean: head[2] == 1,
                reason: String::from_utf8_lossy(reason).into_owned(),
            })
        }
        TOO_BIG => {
            let size = done.bytes.first_chunk::<8>().ok_or_else(bad)?;
            Ok(WebSocketEvent::TooBig {
                size: u64::from_le_bytes(*size),
            })
        }
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    fn done(status: i32, bytes: &[u8]) -> Completion {
        Completion {
            status,
            bytes: bytes.to_vec(),
        }
    }

    // The completions of `puy_ws_receive` read as the events of `docs/spec/web.md` 3.5: the
    // messages, the end with its code, cleanness and reason, and the size over the limit.
    #[test]
    fn receive_completions_are_events() {
        assert_eq!(
            event(done(TEXT, b"hi")).expect("a message"),
            WebSocketEvent::Message {
                text: true,
                data: b"hi".to_vec()
            }
        );
        assert_eq!(
            event(done(BINARY, &[1, 2])).expect("a message"),
            WebSocketEvent::Message {
                text: false,
                data: vec![1, 2]
            }
        );
        assert_eq!(
            event(done(CLOSED, &[0xE8, 0x03, 1, b'b', b'y', b'e'])).expect("the end"),
            WebSocketEvent::Closed {
                code: 1000,
                reason: "bye".into(),
                clean: true
            }
        );
        assert_eq!(
            event(done(TOO_BIG, &2_000_000u64.to_le_bytes())).expect("too big"),
            WebSocketEvent::TooBig { size: 2_000_000 }
        );
    }

    // A completion the glue cut short or of an unknown status is an error, not a panic.
    #[test]
    fn malformed_completions_are_errors() {
        for (idx, (status, bytes)) in [(CLOSED, &[1u8, 2][..]), (TOO_BIG, &[1][..]), (9, &[][..])]
            .into_iter()
            .enumerate()
        {
            assert!(event(done(status, bytes)).is_err(), "{idx}");
        }
    }

    // A receive given up after the glue completed it keeps the event for the next receive,
    // which gives it without asking the glue (outside the browser, asking would panic).
    #[test]
    fn event_of_a_dropped_receive_is_kept() {
        let kept: Rc<RefCell<VecDeque<WebSocketEvent>>> = Rc::default();
        let op = wait::begin();
        let id = op.id();
        let sink = Rc::clone(&kept);
        let settled = Settled::new(op, move |done| {
            sink.borrow_mut().push_back(event(done).expect("an event"));
        });
        wait::complete(id, done(TEXT, b"late"));
        drop(settled);
        let message = WebSocketEvent::Message {
            text: true,
            data: b"late".to_vec(),
        };
        assert_eq!(kept.borrow().front(), Some(&message));
        let mut conn = BrowserConnection {
            value: JsValue::from_handle(1),
            protocol: String::new(),
            kept,
        };
        let mut next = conn.receive();
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(next.as_mut().poll(&mut cx), Poll::Ready(Ok(e)) if e == message));
    }

    // A connection that failed is refused with the glue's text for a URL the browser does not
    // take, and as a failed connection otherwise.
    #[test]
    fn failed_connections_are_errors() {
        let e = connected(done(REFUSED, b"bad URL")).err().expect("refused");
        assert_eq!(
            (e.kind, e.message.as_str()),
            (HostErrorKind::InvalidInput, "bad URL")
        );
        let e = connected(done(2, b"")).err().expect("failed");
        assert_eq!(e.kind, HostErrorKind::ConnectionRefused);
    }
}
