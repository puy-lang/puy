//! The masking of WebSocket frames (RFC 6455 5.3) and the UTF-8 check of text fragments for the
//! Pascal unit `Puy.Net.WebSocket` (docs/design/websocket.md 3.1). `TWebSocket` keeps the I/O,
//! the framing and the checks; the XOR of the payload with the 4-byte key, a loop over every byte
//! of every frame a client sends and a server receives, is done here (M6-9: about 11 ms per MiB
//! in Pascal), and so is the UTF-8 check of each fragment of a text message (M6-30).
//!
//! Where the host has a WebSocket client of its own (`HostSet::websocket`: the browser's;
//! docs/design/wasm.md 4.7, M6-56), `TWebSocket` connects through it instead
//! (`TWebSocketBrowserConnection`): the host does the handshake, the framing and the closing
//! handshake. The declarations are the same on every target (the fingerprint of the set of
//! extensions is), and the functions fail where the host has none.

#[puy_ext::pascal_module(unit = "Puy.Net.WebSocket.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use puy_ext::{HostError, HostErrorKind, WebSocketConnection, WebSocketEvent};
    use std::future::Future;

    /// `head` followed by `data` masked with `key` (byte `i` of `data` XOR byte `i mod 4` of
    /// `key`). Masking twice with the same key gives the data back, so the same function masks
    /// what a client sends (`head` is the frame's header) and unmasks what a server receives
    /// (`head` is empty).
    #[pascal_function]
    pub fn mask(head: &[u8], data: &[u8], key: &[u8]) -> Result<Vec<u8>, PasError> {
        let key: [u8; 4] = key
            .try_into()
            .map_err(|_| PasError::argument("a WebSocket mask key has 4 bytes"))?;
        let mut out = Vec::with_capacity(head.len() + data.len());
        out.extend_from_slice(head);
        out.extend_from_slice(data);
        xor(&mut out[head.len()..], key);
        Ok(out)
    }

    /// How many of the bytes `Index..Index + Count` of `Bytes` are whole characters of UTF-8,
    /// when the rest are the start of a character cut at the end; -1 if the bytes have an
    /// invalid sequence, or a start that no bytes after it can make valid. The rules are those
    /// of `TEncoding.UTF8Strict` (overlong forms, encoded surrogates and code points above
    /// U+10FFFF are invalid). `TWebSocket` checks each fragment of a text message from where the
    /// last check stopped, so a sequence cut between fragments is checked once its end comes.
    #[pascal_function]
    pub fn utf8_prefix(bytes: &[u8], index: i32, count: i32) -> Result<i32, PasError> {
        let part = usize::try_from(index)
            .ok()
            .zip(usize::try_from(count).ok())
            .and_then(|(i, c)| bytes.get(i..i.checked_add(c)?))
            .ok_or_else(|| {
                PasError::argument(format!(
                    "byte index {index} and count {count} are out of the bounds of {} bytes",
                    bytes.len()
                ))
            })?;
        Ok(match std::str::from_utf8(part) {
            Ok(_) => count,
            // `error_len` is None only when the rest is the start of a character cut at the end
            Err(e) if e.error_len().is_none() => {
                i32::try_from(e.valid_up_to()).expect("the prefix is shorter than count")
            }
            Err(_) => -1,
        })
    }

    /// Whether `Connect` to `Url` uses the host's WebSocket client of its own: the host has one,
    /// and the URL is not one its sockets reach (`loopback_over_net`).
    #[pascal_function]
    pub fn browser_available(ctx: &mut CallCtx<'_>, url: &str) -> bool {
        let host = ctx.host();
        host.websocket.is_some()
            && !crate::puy_net_http_client::loopback_over_net(host, url)
    }

    /// What `TWebSocketBrowserConnection.Receive` gives: `Kind` 0 a text message and 1 a binary
    /// one (`Data`), 2 the end of the connection (`Code`, `Reason`, `Clean`), 3 a message of
    /// `Size` bytes over the limit (the connection is being closed).
    #[pascal_record(name = "TWebSocketBrowserEvent")]
    #[derive(Default)]
    pub struct BrowserEvent {
        pub kind: i32,
        pub data: Vec<u8>,
        pub code: i32,
        pub reason: String,
        pub clean: bool,
        pub size: i64,
    }

    /// A connection of the host's WebSocket client.
    #[pascal_class(name = "TWebSocketBrowserConnection")]
    pub struct BrowserConnection {
        // None once aborted
        inner: Option<Box<dyn WebSocketConnection>>,
    }

    /// Connects with the host's WebSocket client to `url`, offering `protocols`; `nil` when the
    /// connection or the handshake failed (the browser does not tell why). A URL or protocols
    /// the host does not take are an `EArgumentException`. Abandoning the call gives up the
    /// connection.
    #[pascal_function(cancel = "drop")]
    pub fn browser_connect(
        ctx: &mut CallCtx<'_>,
        url: &str,
        protocols: &[String],
        max_message_size: i32,
    ) -> impl Future<Output = Result<Option<BrowserConnection>, PasError>> + 'static {
        let max = u32::try_from(max_message_size).unwrap_or(0);
        let call = match ctx.host().websocket.as_deref_mut() {
            Some(client) => Ok(client.connect(url, protocols, max)),
            None => Err(no_client()),
        };
        async move {
            match call?.await {
                Ok(inner) => Ok(Some(BrowserConnection { inner: Some(inner) })),
                Err(e) if e.kind == HostErrorKind::InvalidInput => {
                    Err(PasError::argument(format!("TWebSocket.Connect: {}", e.message)))
                }
                Err(_) => Ok(None),
            }
        }
    }

    #[pascal_methods]
    impl BrowserConnection {
        /// The subprotocol the server chose ('' for none).
        #[pascal_function]
        pub fn protocol(&self) -> String {
            self.inner.as_ref().map(|c| c.protocol()).unwrap_or_default()
        }

        /// Sends a message (`text`: UTF-8 bytes) once no more than the limit is queued; `False`
        /// when the connection is closing or closed (nothing is sent).
        #[pascal_function(cancel = "drop")]
        pub fn send(
            &mut self,
            data: &[u8],
            text: bool,
        ) -> impl Future<Output = Result<bool, PasError>> + 'static {
            let call = self.inner.as_mut().map(|c| c.send(data, text));
            async move {
                let Some(call) = call else {
                    return Ok(false);
                };
                match call.await {
                    Ok(()) => Ok(true),
                    Err(e) if e.kind == HostErrorKind::BrokenPipe => Ok(false),
                    Err(e) => Err(e.into()),
                }
            }
        }

        /// The next event. Abandoning the call leaves it for the next one.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn receive(&mut self) -> impl Future<Output = Result<BrowserEvent, PasError>> + 'static {
            let call = self.inner.as_mut().map(|c| c.receive());
            async move {
                let event = match call {
                    Some(call) => call.await?,
                    None => WebSocketEvent::Closed {
                        code: 1006,
                        reason: String::new(),
                        clean: false,
                    },
                };
                Ok(match event {
                    WebSocketEvent::Message { text, data } => BrowserEvent {
                        kind: if text { 0 } else { 1 },
                        data,
                        ..BrowserEvent::default()
                    },
                    WebSocketEvent::Closed { code, reason, clean } => BrowserEvent {
                        kind: 2,
                        code: i32::from(code),
                        reason,
                        clean,
                        ..BrowserEvent::default()
                    },
                    WebSocketEvent::TooBig { size } => BrowserEvent {
                        kind: 3,
                        size: i64::try_from(size).unwrap_or(i64::MAX),
                        ..BrowserEvent::default()
                    },
                })
            }
        }

        /// Starts the closing handshake (`code` 0: a close frame without a status code).
        pub fn close(&mut self, code: i32, reason: &str) {
            if let Some(c) = self.inner.as_mut() {
                c.close(u16::try_from(code).ok().filter(|&c| c != 0), reason);
            }
        }

        /// Ends the connection without waiting for the closing handshake.
        pub fn abort(&mut self) {
            self.inner = None;
        }
    }

    fn no_client() -> PasError {
        HostError::unsupported("the host has no WebSocket client of its own").into()
    }

    /// XORs `bytes` with `key` repeated from its first byte, 8 bytes at a time.
    fn xor(bytes: &mut [u8], key: [u8; 4]) {
        let wide = u64::from_ne_bytes([key[0], key[1], key[2], key[3], key[0], key[1], key[2], key[3]]);
        let (chunks, rest) = bytes.as_chunks_mut::<8>();
        for chunk in chunks {
            *chunk = (u64::from_ne_bytes(*chunk) ^ wide).to_ne_bytes();
        }
        // The rest starts at a multiple of 8, so at the key's first byte
        for (byte, k) in rest.iter_mut().zip(key.into_iter().cycle()) {
            *byte ^= k;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::native::{mask, utf8_prefix};

    // The masked bytes are the payload XOR the key from its first byte, for lengths around the
    // 8-byte steps, after a header of any length: the example of RFC 6455 5.7 ("Hello") and
    // longer runs of one byte.
    #[test]
    fn mask_xors_each_byte_with_the_key() {
        let key = [0x37, 0xfa, 0x21, 0x3d];
        let hello = mask(&[0x81, 0x85], b"Hello", &key).expect("the key has 4 bytes");
        assert_eq!(hello, [0x81, 0x85, 0x7f, 0x9f, 0x4d, 0x51, 0x58]);
        let expected = [0x37 ^ 0x61, 0xfa ^ 0x61, 0x21 ^ 0x61, 0x3d ^ 0x61];
        for len in [0, 1, 7, 8, 9, 15, 16, 17] {
            let data = vec![0x61; len];
            let masked = mask(&[1, 2, 3], &data, &key).expect("the key has 4 bytes");
            assert_eq!(masked[..3], [1, 2, 3], "{len}");
            for (i, &byte) in masked[3..].iter().enumerate() {
                assert_eq!(byte, expected[i % 4], "{len} {i}");
            }
        }
    }

    // Masking the masked bytes again with the same key gives the payload back (a server
    // unmasks with the function a client masks with).
    #[test]
    fn mask_twice_gives_the_data_back() {
        let data: Vec<u8> = (0..=255).collect();
        let key = [0xde, 0xad, 0xbe, 0xef];
        let once = mask(&[], &data, &key).expect("the key has 4 bytes");
        assert_ne!(once, data);
        assert_eq!(mask(&[], &once, &key).expect("the key has 4 bytes"), data);
    }

    // A key of another length is an argument error, not a panic.
    #[test]
    fn mask_rejects_a_key_of_another_length() {
        assert!(mask(&[], b"x", &[1, 2, 3]).is_err());
        assert!(mask(&[], b"x", &[1, 2, 3, 4, 5]).is_err());
    }

    // The whole characters before a character cut at the end are counted, and the cut start is
    // left for the next fragment; the check starts at the index.
    #[test]
    fn utf8_prefix_leaves_a_cut_character() {
        let euro = "€".as_bytes(); // E2 82 AC
        let cases: [(&[u8], i32); 6] = [
            (b"", 0),
            (b"abc", 3),
            (&[0x61, 0xE2], 1),
            (&[0x61, 0xE2, 0x82], 1),
            (&[0x61, 0xE2, 0x82, 0xAC], 4),
            (&[0xF0, 0x9F, 0x98], 0),
        ];
        for (idx, (bytes, expected)) in cases.into_iter().enumerate() {
            let count = i32::try_from(bytes.len()).expect("short");
            assert_eq!(utf8_prefix(bytes, 0, count).expect("in bounds"), expected, "{idx}");
        }
        let joined = [b"x", euro].concat();
        assert_eq!(utf8_prefix(&joined, 1, 3).expect("in bounds"), 3);
        assert_eq!(utf8_prefix(&joined, 1, 2).expect("in bounds"), 0);
        assert_eq!(utf8_prefix(&joined, 2, 2).expect("in bounds"), -1);
    }

    // An invalid sequence, and a cut start that no bytes after it can make valid, are -1
    // wherever they are (the rules of TEncoding.UTF8Strict).
    #[test]
    fn utf8_prefix_rejects_invalid_sequences() {
        let cases: [&[u8]; 9] = [
            &[0xC3, 0x28],             // a lead byte without its continuation
            &[0x80],                   // a lone continuation byte
            &[0xC0, 0xAF],             // an overlong form
            &[0xED, 0xA0, 0x80],       // an encoded surrogate
            &[0xED, 0xA0],             // the start of an encoded surrogate
            &[0xF4, 0x90],             // the start of a code point above U+10FFFF
            &[0xE0, 0x80],             // the start of an overlong form
            &[0xFF],                   // a byte UTF-8 never has
            &[0x61, 0xCE, 0xBA, 0xF5], // a valid start, then an invalid byte
        ];
        for (idx, bytes) in cases.into_iter().enumerate() {
            let count = i32::try_from(bytes.len()).expect("short");
            assert_eq!(utf8_prefix(bytes, 0, count).expect("in bounds"), -1, "{idx}");
        }
    }

    // A range outside the bytes is an argument error, not a panic.
    #[test]
    fn utf8_prefix_rejects_a_range_out_of_bounds() {
        assert!(utf8_prefix(b"abc", 2, 2).is_err());
        assert!(utf8_prefix(b"abc", -1, 1).is_err());
        assert!(utf8_prefix(b"abc", 0, -1).is_err());
    }
}
