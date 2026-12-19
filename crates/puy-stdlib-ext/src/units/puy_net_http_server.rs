//! The receiver of requests of `THttpServer` (`docs/design/wasm.md` 3.6, 5.12.4): where a host
//! hands a server whole requests instead of connections of bytes (the Playground's page, the
//! `wasi:http` handler of WASI 0.3), it gives a queue of requests for a listener. `THttpServer.Run`
//! takes the requests of the queue of each of its listeners besides the connections, and answers
//! each with a status, headers and the pieces of the body. The pair of the sender of
//! `THTTPClient` (`puy_net_http_client`).
//!
//! A runtime adds its receiver to the `HostSet` of each isolate as an [`HttpReceiver`] in
//! `HostSet::extras` (`docs/design/host-interface.md` 3.1). The Pascal side keeps the rules of the
//! server (the limits and the refusals of the head, the timeouts, the shutdown); the receiver only
//! carries the request and the response (`docs/spec/stdlib/Puy.Net.HttpServer/README.md` 3.3).

use puy_ext::HostFuture;

pub use super::puy_net_http_client::ResponseBody as RequestBody;

/// The receiver of an isolate, as a runtime adds it to `HostSet::extras`.
pub struct HttpReceiver(pub Box<dyn RequestReceiver>);

/// Gives the requests a host addresses to the listeners of the isolate.
pub trait RequestReceiver {
    /// The queue of the requests addressed to the listener on `port`; `None` when none come to
    /// it. `THttpServer.Run` opens it as it starts and drops it as it stops taking requests (its
    /// shutdown, its end): the host then answers what it would send to the port itself.
    fn open(&mut self, port: u16) -> Option<Box<dyn RequestQueue>>;
}

/// The requests of one listener, in the order they arrive.
pub trait RequestQueue {
    /// The next request; `None` once the host sends no more. Dropping the future takes none.
    fn next(&mut self) -> HostFuture<Option<ReceivedRequest>>;
}

/// A request as the host received it: the parts of `wasi:http`'s `incoming-request`.
pub struct ReceivedRequest {
    pub method: String,
    /// `http` or `https`; empty when the host does not know.
    pub scheme: String,
    /// The host and port the request was sent to (the value of `Host`); empty when the host does
    /// not know.
    pub authority: String,
    /// The path and the query (`/a/b?c=d`), as the request target of HTTP/1.1.
    pub path_with_query: String,
    /// The headers in their order; a name may come more than once.
    pub headers: Vec<(String, String)>,
    /// The body, read a piece at a time; `None` for a request without one.
    pub body: Option<Box<dyn RequestBody>>,
    /// Where the response goes. Dropping it without answering leaves the request unanswered:
    /// the host fails it (the server closed without an answer).
    pub responder: Box<dyn Responder>,
}

/// Answers one request.
pub trait Responder {
    /// Sends the head of the response: the status and the headers (the server leaves out
    /// `Connection` and `Transfer-Encoding`, and gives `Content-Length` when it knows the length).
    /// The body follows through the sink.
    fn respond(self: Box<Self>, status: u16, headers: Vec<(String, String)>) -> Box<dyn ResponseSink>;
}

/// The body of a response, sent a piece at a time.
pub trait ResponseSink {
    /// Sends the next piece. The future fails when the client is gone (the text of the
    /// exception); dropping it stops the write.
    fn write(&mut self, piece: Vec<u8>) -> HostFuture<()>;
    /// Ends the body. Dropping the sink without it cuts the body short: the client sees a broken
    /// response.
    fn finish(self: Box<Self>);
    /// Completes when the client went away (it stops reading the body). Never fails.
    fn closed(&mut self) -> HostFuture<()>;
}

#[puy_ext::pascal_module(unit = "Puy.Net.HttpServer.Native")]
pub mod native {
    use std::cell::RefCell;
    use std::future::Future;
    use std::rc::Rc;

    use puy_ext::prelude::*;

    use super::super::puy_net_http_client::Pieces;
    use super::{HttpReceiver, ReceivedRequest, RequestQueue, Responder, ResponseSink};

    /// The receiver failed to read the body of a request or to send a piece of the response:
    /// the message of the host. The server treats it as a failure of a connection.
    #[pascal_exception(name = "EHttpReceiverError")]
    pub struct ReceiverError;

    /// The requests of one listener (`OpenReceiver`).
    #[pascal_class(name = "TReceiverQueue")]
    pub struct ReceiverQueue {
        queue: Rc<RefCell<Option<Box<dyn RequestQueue>>>>,
    }

    /// One received request, and its answer.
    #[pascal_class(name = "TReceivedRequest")]
    pub struct Received {
        method: String,
        scheme: String,
        authority: String,
        path_with_query: String,
        header_names: Vec<String>,
        header_values: Vec<String>,
        body: Rc<RefCell<Pieces>>,
        responder: Option<Box<dyn Responder>>,
        sink: Rc<RefCell<Option<Box<dyn ResponseSink>>>>,
    }

    impl Received {
        fn new(request: ReceivedRequest) -> Received {
            let (header_names, header_values) = request.headers.into_iter().unzip();
            Received {
                method: request.method,
                scheme: request.scheme,
                authority: request.authority,
                path_with_query: request.path_with_query,
                header_names,
                header_values,
                body: Pieces::new(request.body),
                responder: Some(request.responder),
                sink: Rc::default(),
            }
        }
    }

    /// The queue of the requests the host addresses to the listener on `Port`; nil when the
    /// host has no receiver or sends none to the port.
    #[pascal_function]
    pub fn open_receiver(ctx: &mut CallCtx<'_>, port: i32) -> Option<ReceiverQueue> {
        let port = u16::try_from(port).ok()?;
        let queue = ctx.host().extras.get_mut::<HttpReceiver>()?.0.open(port)?;
        Some(ReceiverQueue {
            queue: Rc::new(RefCell::new(Some(queue))),
        })
    }

    fn receiver_error(message: String) -> PasError {
        ReceiverError::error(message)
    }

    #[pascal_methods]
    impl ReceiverQueue {
        /// The next request; nil once the host sends no more or the queue was closed.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn next_request(&mut self) -> impl Future<Output = Result<Option<Received>, PasError>> + 'static {
            let call = self.queue.borrow_mut().as_mut().map(|q| q.next());
            async move {
                let Some(call) = call else {
                    return Ok(None);
                };
                let request = call.await.map_err(|e| receiver_error(e.message))?;
                Ok(request.map(Received::new))
            }
        }

        /// Takes no more requests: the host answers the later ones itself.
        #[pascal_function]
        pub fn close(&mut self) {
            self.queue.borrow_mut().take();
        }
    }

    #[pascal_methods]
    impl Received {
        #[pascal_function]
        pub fn method(&self) -> String {
            self.method.clone()
        }

        #[pascal_function]
        pub fn scheme(&self) -> String {
            self.scheme.clone()
        }

        #[pascal_function]
        pub fn authority(&self) -> String {
            self.authority.clone()
        }

        #[pascal_function]
        pub fn path_with_query(&self) -> String {
            self.path_with_query.clone()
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
            Pieces::read(Rc::clone(&self.body), count, receiver_error)
        }

        /// Sends the head of the response (once; `Write` and `Finish` send the body).
        #[pascal_function]
        pub fn respond(
            &mut self,
            status: i32,
            names: Vec<String>,
            values: Vec<String>,
        ) -> Result<(), PasError> {
            let status = u16::try_from(status)
                .map_err(|_| PasError::range_error("the HTTP status code is out of range"))?;
            let Some(responder) = self.responder.take() else {
                return Err(PasError::new(
                    "EInvalidOperation",
                    "the request was already answered",
                ));
            };
            let sink = responder.respond(status, names.into_iter().zip(values).collect());
            *self.sink.borrow_mut() = Some(sink);
            Ok(())
        }

        /// Sends a piece of the body of the response.
        #[pascal_function(cancel = "drop")]
        pub fn write(&mut self, piece: Vec<u8>) -> impl Future<Output = Result<(), PasError>> + 'static {
            let call = self.sink.borrow_mut().as_mut().map(|s| s.write(piece));
            async move {
                match call {
                    Some(call) => call.await.map_err(|e| receiver_error(e.message)),
                    None => Err(PasError::new(
                        "EInvalidOperation",
                        "the response has no head or has ended",
                    )),
                }
            }
        }

        /// Ends the body of the response.
        #[pascal_function]
        pub fn finish(&mut self) {
            if let Some(sink) = self.sink.borrow_mut().take() {
                sink.finish();
            }
        }

        /// Returns when the client went away; at once when the response has no body to send.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn wait_closed(&mut self) -> impl Future<Output = Result<(), PasError>> + 'static {
            let call = self.sink.borrow_mut().as_mut().map(|s| s.closed());
            async move {
                if let Some(call) = call {
                    // The future never fails; an error ends the wait all the same
                    let _ = call.await;
                }
                Ok(())
            }
        }

        /// Leaves the request: an unanswered one is failed by the host, a body being sent is cut
        /// short, and the rest of the request's body is not read.
        #[pascal_function]
        pub fn abort(&mut self) {
            self.responder = None;
            self.sink.borrow_mut().take();
            self.body.borrow_mut().close();
        }
    }
}
