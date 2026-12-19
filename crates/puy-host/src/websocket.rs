//! A WebSocket client that the host provides itself (`docs/design/wasm.md` 4.7): the browser's
//! `WebSocket`, which does the opening handshake, the framing and the closing handshake. Where
//! the host has none (`HostSet::websocket` is `None`), `Puy.Net.WebSocket` speaks the protocol
//! itself over the `Net` capability.

use crate::HostFuture;

/// Opens connections with the host's WebSocket client.
pub trait WebSocketClient {
    /// Connects to `url` (`ws://` or `wss://`), offering `protocols` in `Sec-WebSocket-Protocol`.
    /// A message larger than `max_message_size` bytes ends the connection
    /// ([`WebSocketEvent::TooBig`]). Fails with `HostErrorKind::InvalidInput` when the host does
    /// not take the URL or the protocols, and with another kind when the connection or the
    /// handshake fails (the browser does not tell why). Dropping the pending future gives up the
    /// connection.
    fn connect(
        &mut self,
        url: &str,
        protocols: &[String],
        max_message_size: u32,
    ) -> HostFuture<Box<dyn WebSocketConnection>>;
}

/// One open connection of [`WebSocketClient::connect`]. Dropping it ends the connection without
/// waiting for the closing handshake.
pub trait WebSocketConnection {
    /// The subprotocol the server chose (empty for none).
    fn protocol(&self) -> String;

    /// Sends one message (`text`: a text message of the UTF-8 bytes `data`), after waiting while
    /// more than the connection's limit of bytes is queued to be sent. Sending on a connection
    /// that is closing or closed fails (`HostErrorKind::BrokenPipe`).
    fn send(&mut self, data: &[u8], text: bool) -> HostFuture<()>;

    /// The next event, in the order they came: a message, or the end of the connection (the last
    /// event; receiving after it gives it again). Dropping the pending future leaves the next
    /// event for the next call.
    fn receive(&mut self) -> HostFuture<WebSocketEvent>;

    /// Starts the closing handshake with `code` and `reason` (`code` `None`: a close frame
    /// without a status code). Does not wait: the end comes as [`WebSocketEvent::Closed`].
    fn close(&mut self, code: Option<u16>, reason: &str);
}

/// What [`WebSocketConnection::receive`] gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebSocketEvent {
    /// A whole message (`text`: its bytes are UTF-8).
    Message { text: bool, data: Vec<u8> },
    /// The connection ended: `clean` when the closing handshake completed, with the code
    /// (1005 when the close frame had none) and the reason the peer sent; else 1006.
    Closed {
        code: u16,
        reason: String,
        clean: bool,
    },
    /// A message of `size` bytes, more than the limit, came: the connection is being closed.
    TooBig { size: u64 },
}
