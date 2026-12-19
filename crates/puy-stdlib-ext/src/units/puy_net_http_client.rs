//! The sender of requests of `THTTPClient` (`docs/design/wasm.md` 3.5): where a runtime cannot
//! open sockets for the client (the browser), it gives one operation that sends a whole request
//! and gives back the status, the headers and the body to read. `Puy.Net.HttpClient` sends over
//! it when the isolate's host has one, and over its own HTTP/1.1 on sockets elsewhere.
//!
//! A runtime adds its sender to the `HostSet` of each isolate as an [`HttpSender`] in
//! `HostSet::extras` (`docs/design/host-interface.md` 3.1): the browser's is `fetch`
//! (`puy-runtime-web`, `docs/spec/web.md` 2). The Pascal side keeps the rules of the client
//! (the headers it builds, the settings it refuses, the timeouts, the limits); the sender only
//! carries the request.

use std::cell::RefCell;
use std::rc::Rc;

use puy_ext::{HostFuture, PasError};

/// The sender of an isolate, as a runtime adds it to `HostSet::extras`.
pub struct HttpSender(pub Box<dyn RequestSender>);

/// The mark of a host whose sockets reach the listeners of its loopback addresses although it
/// has a client of its own (the network inside the browser's page; `docs/design/wasm.md` 4.13.3,
/// 5.12.4), as a runtime adds it to `HostSet::extras`.
pub struct LoopbackNet;

/// Whether a client of the host's own (the sender of `THTTPClient`, the WebSocket client of
/// `HostSet::websocket`) leaves `url` to the host's sockets: the host has the mark
/// [`LoopbackNet`] and the host of the URL is a loopback one (`localhost`, `127.0.0.0/8`,
/// `[::1]`). The network inside the browser's page reaches the listeners of the page so, and the
/// other URLs still go to the host's clients; so do the loopback URLs of a host whose `Net` only
/// reaches outside (the glue's `network.connect` without `loopback`).
pub fn loopback_over_net(host: &puy_ext::HostSet, url: &str) -> bool {
    host.extras.get::<LoopbackNet>().is_some() && is_loopback_url(url)
}

/// Whether the host of the absolute `url` (`scheme://[userinfo@]host[:port]…`) is `localhost`, an
/// IPv4 address of `127.0.0.0/8` or `[::1]`.
fn is_loopback_url(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if let Some(bracketed) = host_port.strip_prefix('[') {
        return bracketed
            .split_once(']')
            .and_then(|(ip, _)| ip.parse::<std::net::Ipv6Addr>().ok())
            .is_some_and(|ip| ip.is_loopback());
    }
    let host = host_port.split(':').next().unwrap_or_default();
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Sends a whole request and gives back the head of the response, its body to be read.
pub trait RequestSender {
    /// Sends `request`. The future fails with the error of the transport (the text the
    /// client's exception carries); dropping it stops the request.
    fn send(&mut self, request: SendRequest) -> HostFuture<SentResponse>;
}

/// A request as the client built it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRequest {
    pub method: String,
    pub url: String,
    /// The headers in their order; a name may come more than once.
    pub headers: Vec<(String, String)>,
    /// The whole body; `None` for a request without one.
    pub body: Option<Vec<u8>>,
    /// Whether the sender follows the redirects itself (else it gives back the redirect).
    pub follow_redirects: bool,
    /// Whether the sender may send and keep the cookies of its own store.
    pub with_cookies: bool,
}

/// The head of a response, and its body.
pub struct SentResponse {
    /// The status code; 0 for a redirect the sender cannot show (the browser's opaque one).
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    /// `None` for a response without a body.
    pub body: Option<Box<dyn ResponseBody>>,
}

/// The body of a response, read a piece at a time as it arrives. Dropping it stops the rest.
pub trait ResponseBody {
    /// The next piece of the body; empty at its end.
    fn read(&mut self) -> HostFuture<Vec<u8>>;
}

/// A body read a piece at a time, as Pascal reads it: the rest of the last piece, and the body
/// to read more from (`None` once it ended or was closed). The body of a sent response and the
/// body of a received request (`puy_net_http_server`) are read alike.
#[derive(Default)]
pub(crate) struct Pieces {
    source: Option<Box<dyn ResponseBody>>,
    pending: Vec<u8>,
    at: usize,
}

impl Pieces {
    pub(crate) fn new(source: Option<Box<dyn ResponseBody>>) -> Rc<RefCell<Pieces>> {
        Rc::new(RefCell::new(Pieces {
            source,
            ..Pieces::default()
        }))
    }

    /// Up to `count` bytes of the rest of the last piece.
    fn take(&mut self, count: usize) -> Vec<u8> {
        let end = self.pending.len().min(self.at + count);
        let out = self.pending[self.at..end].to_vec();
        self.at = end;
        if self.at == self.pending.len() {
            self.pending.clear();
            self.at = 0;
        }
        out
    }

    /// Up to `count` bytes of the body, as soon as some have arrived; none at its end. A failure
    /// of the body becomes the exception `fail` makes of its message.
    pub(crate) async fn read(
        body: Rc<RefCell<Pieces>>,
        count: i32,
        fail: fn(String) -> PasError,
    ) -> Result<Vec<u8>, PasError> {
        let count =
            usize::try_from(count).map_err(|_| PasError::range_error("negative read count"))?;
        if count == 0 {
            return Ok(Vec::new());
        }
        loop {
            let call = {
                let mut b = body.borrow_mut();
                if b.at < b.pending.len() {
                    return Ok(b.take(count));
                }
                match b.source.as_mut() {
                    Some(source) => source.read(),
                    None => return Ok(Vec::new()),
                }
            };
            match call.await {
                Ok(piece) if piece.is_empty() => {
                    body.borrow_mut().source = None;
                    return Ok(Vec::new());
                }
                Ok(piece) => {
                    let mut b = body.borrow_mut();
                    // Closed while the piece was on its way: the body gives none
                    if b.source.is_none() {
                        return Ok(Vec::new());
                    }
                    b.pending = piece;
                    b.at = 0;
                }
                Err(e) => {
                    body.borrow_mut().source = None;
                    return Err(fail(e.message));
                }
            }
        }
    }

    /// Stops the rest of the body: the next read gives none.
    pub(crate) fn close(&mut self) {
        self.source = None;
        self.pending.clear();
        self.at = 0;
    }
}

#[puy_ext::pascal_module(unit = "Puy.Net.HttpClient.Native")]
pub mod native {
    use std::cell::RefCell;
    use std::future::Future;
    use std::rc::Rc;

    use puy_ext::prelude::*;

    use super::{HttpSender, Pieces, SendRequest};

    /// The sender failed to send the request or to read its body: the message of the
    /// transport. `Puy.Net.HttpClient` raises `ENetHTTPClientException` with it.
    #[pascal_exception(name = "EHttpSenderError")]
    pub struct SenderError;

    /// A request for the sender: the headers as two arrays of the same length.
    #[pascal_record(name = "TSenderRequest")]
    pub struct SenderRequest {
        pub method: String,
        pub url: String,
        pub header_names: Vec<String>,
        pub header_values: Vec<String>,
        pub has_body: bool,
        pub body: Vec<u8>,
        pub follow_redirects: bool,
        pub with_cookies: bool,
    }

    /// The response of the sender: its head, and its body read through `Read`.
    #[pascal_class(name = "TSenderResponse")]
    pub struct SenderResponse {
        status: i32,
        status_text: String,
        header_names: Vec<String>,
        header_values: Vec<String>,
        body: Rc<RefCell<Pieces>>,
    }

    /// Whether the isolate's host sends the request to `URL` of `THTTPClient` itself: it has a
    /// sender, and the URL is not one its sockets reach (`loopback_over_net`).
    #[pascal_function]
    pub fn has_sender(ctx: &mut CallCtx<'_>, url: &str) -> bool {
        let host = ctx.host();
        host.extras.get::<HttpSender>().is_some() && !super::loopback_over_net(host, url)
    }

    /// Sends the request over the host's sender (`HasSender` must be true).
    #[pascal_function(cancel = "drop")]
    pub fn send_request(
        ctx: &mut CallCtx<'_>,
        request: SenderRequest,
    ) -> impl Future<Output = Result<SenderResponse, PasError>> + 'static {
        let call = match ctx.host().extras.get_mut::<HttpSender>() {
            Some(sender) => Ok(sender.0.send(SendRequest {
                method: request.method,
                url: request.url,
                headers: request
                    .header_names
                    .into_iter()
                    .zip(request.header_values)
                    .collect(),
                body: request.has_body.then_some(request.body),
                follow_redirects: request.follow_redirects,
                with_cookies: request.with_cookies,
            })),
            None => Err(PasError::new(
                "EInvalidOperation",
                "the host has no sender of HTTP requests",
            )),
        };
        async move {
            let response = call?.await.map_err(|e| SenderError::error(e.message))?;
            let (header_names, header_values) = response.headers.into_iter().unzip();
            Ok(SenderResponse {
                status: i32::from(response.status),
                status_text: response.status_text,
                header_names,
                header_values,
                body: Pieces::new(response.body),
            })
        }
    }

    #[pascal_methods]
    impl SenderResponse {
        #[pascal_function]
        pub fn status(&self) -> i32 {
            self.status
        }

        #[pascal_function]
        pub fn status_text(&self) -> String {
            self.status_text.clone()
        }

        #[pascal_function]
        pub fn header_names(&self) -> Vec<String> {
            self.header_names.clone()
        }

        #[pascal_function]
        pub fn header_values(&self) -> Vec<String> {
            self.header_values.clone()
        }

        /// Up to `Count` bytes of the body, as soon as some have arrived; none at its end.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn read(&mut self, count: i32) -> impl Future<Output = Result<Vec<u8>, PasError>> + 'static {
            Pieces::read(Rc::clone(&self.body), count, SenderError::error)
        }

        /// Stops the rest of the body: the next `Read` gives none.
        #[pascal_function]
        pub fn close(&mut self) {
            self.body.borrow_mut().close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The loopback URLs stay on the sockets only with the mark of the network inside the page
    // (a `Net` of `network.connect` alone leaves them to the host's own client); the other URLs
    // never do.
    #[test]
    fn loopback_needs_the_mark() {
        let url = "http://localhost:8080/";
        let mut host = puy_ext::HostSet::empty();
        assert!(!loopback_over_net(&host, url));
        host.extras.insert(LoopbackNet);
        assert!(loopback_over_net(&host, url));
        assert!(!loopback_over_net(&host, "http://example.com/"));
    }

    // The loopback hosts of a URL (`localhost`, 127.0.0.0/8, [::1]) are the page's; other hosts,
    // and text that is not an absolute URL, are not.
    #[test]
    fn loopback_hosts_of_urls() {
        for (idx, (url, loopback)) in [
            ("http://localhost/", true),
            ("ws://LOCALHOST:8080/chat", true),
            ("http://127.0.0.1:80", true),
            ("http://127.200.3.4/a?b#c", true),
            ("https://[::1]:8443/", true),
            ("http://user:pw@localhost:1/", true),
            ("http://localhost?x", true),
            ("http://example.com/localhost", false),
            ("http://localhost.example.com/", false),
            ("http://128.0.0.1/", false),
            ("http://[::2]/", false),
            ("http://[::ffff:127.0.0.1]/", false),
            ("http://localhost@example.com/", false),
            ("localhost:8080", false),
            ("/relative", false),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(is_loopback_url(url), loopback, "{idx} {url}");
        }
    }
}
