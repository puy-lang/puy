//! The Rust part of `Puy.Browser`: the calls of Pascal functions from JavaScript
//! (`docs/spec/stdlib/Puy.Browser/README.md`, `docs/design/wasm.md` 4.8).
//!
//! A runtime that takes calls from JavaScript (the browser's, `puy-runtime-web`) adds its source
//! of calls to the `HostSet` of the isolates as a [`BrowserCalls`] in `HostSet::extras`
//! (`docs/design/host-interface.md` 3.1). The Pascal side keeps the functions exposed, starts a
//! task for each call and turns the values into `TJSONValue`; the source only carries the calls
//! and their answers, as the text of JSON and the byte arrays that text refers to.

use puy_ext::HostFuture;

/// The source of calls of an isolate, as a runtime adds it to `HostSet::extras`.
pub struct BrowserCalls(pub Box<dyn CallSource>);

/// The calls JavaScript makes, and the answers to them.
pub trait CallSource {
    /// The next call, once one comes; `None` once [`CallSource::stop`] was called (until
    /// [`CallSource::resume`]). A call is taken only when the future gives it: dropping the
    /// future leaves the calls for the next one.
    fn receive(&mut self) -> HostFuture<Option<IncomingCall>>;
    /// Ends the receive that waits, and those that come after, with `None`.
    fn stop(&mut self);
    /// Lets the receives wait for calls again.
    fn resume(&mut self);
    /// Answers the call `id`.
    fn reply(&mut self, id: u32, reply: CallReply);
}

/// A call from JavaScript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingCall {
    /// The number the answer goes back with.
    pub id: u32,
    /// The name of the function.
    pub name: String,
    /// The arguments: the text of a JSON array, in which an object whose only key is `"\u0000"`
    /// stands for the byte array of that index of `bytes`.
    pub args: String,
    pub bytes: Vec<Vec<u8>>,
}

/// The answer to a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallReply {
    /// The result: the text of a JSON value in the form of [`IncomingCall::args`] (empty for
    /// none, which is `undefined` in JavaScript), and its byte arrays.
    Value { json: String, bytes: Vec<Vec<u8>> },
    /// The exception the function raised: its class name and message.
    Error { class_name: String, message: String },
}

#[puy_ext::pascal_module(unit = "Puy.Browser.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;

    use super::{BrowserCalls, CallReply};

    /// A call as `ReceiveCall` gives it; `Received` is false once the receiving was stopped.
    #[pascal_record(name = "TIncomingCall")]
    pub struct Incoming {
        pub received: bool,
        pub id: i64,
        pub name: String,
        pub args: String,
        pub bytes: Vec<Vec<u8>>,
    }

    /// Whether the isolate's host takes calls from JavaScript.
    #[pascal_function]
    pub fn has_calls(ctx: &mut CallCtx<'_>) -> bool {
        ctx.host().extras.get::<BrowserCalls>().is_some()
    }

    fn source<'a>(ctx: &'a mut CallCtx<'_>) -> Result<&'a mut BrowserCalls, PasError> {
        ctx.host().extras.get_mut::<BrowserCalls>().ok_or_else(|| {
            PasError::new(
                "EInvalidOperation",
                "the host takes no calls from JavaScript",
            )
        })
    }

    /// The next call (`HasCalls` must be true).
    #[pascal_function(cancel = "drop", watch = false)]
    pub fn receive_call(
        ctx: &mut CallCtx<'_>,
    ) -> impl Future<Output = Result<Incoming, PasError>> + 'static {
        let call = source(ctx).map(|s| s.0.receive());
        async move {
            let incoming = call?
                .await
                .map_err(|e| PasError::new("EInvalidOperation", e.message))?;
            Ok(match incoming {
                Some(c) => Incoming {
                    received: true,
                    id: i64::from(c.id),
                    name: c.name,
                    args: c.args,
                    bytes: c.bytes,
                },
                None => Incoming {
                    received: false,
                    id: 0,
                    name: String::new(),
                    args: String::new(),
                    bytes: Vec::new(),
                },
            })
        }
    }

    /// Ends the receive that waits (and those after it) without a call.
    #[pascal_function]
    pub fn stop_receiving(ctx: &mut CallCtx<'_>) -> Result<(), PasError> {
        source(ctx)?.0.stop();
        Ok(())
    }

    /// Lets the receives wait for calls again.
    #[pascal_function]
    pub fn resume_receiving(ctx: &mut CallCtx<'_>) -> Result<(), PasError> {
        source(ctx)?.0.resume();
        Ok(())
    }

    fn call_id(id: i64) -> Result<u32, PasError> {
        u32::try_from(id).map_err(|_| PasError::range_error("the number of a call is out of range"))
    }

    /// Answers the call `Id` with a value (`Json` empty for none).
    #[pascal_function]
    pub fn reply_value(
        ctx: &mut CallCtx<'_>,
        id: i64,
        json: String,
        bytes: Vec<Vec<u8>>,
    ) -> Result<(), PasError> {
        let id = call_id(id)?;
        source(ctx)?.0.reply(id, CallReply::Value { json, bytes });
        Ok(())
    }

    /// Answers the call `Id` with the exception the function raised.
    #[pascal_function]
    pub fn reply_error(
        ctx: &mut CallCtx<'_>,
        id: i64,
        class_name: String,
        message: String,
    ) -> Result<(), PasError> {
        let id = call_id(id)?;
        source(ctx)?.0.reply(
            id,
            CallReply::Error {
                class_name,
                message,
            },
        );
        Ok(())
    }
}
