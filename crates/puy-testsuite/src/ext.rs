//! The extensions the test cases use (`docs/design/testing.md` 3.7): `TestExt`, a small
//! extension written with the attributes of `puy-ext` (`docs/spec/extensions.md` chapter 7) that
//! exercises the calls, the values, the exceptions, the classes and the callbacks of the
//! extension mechanism, `TestExtBad`, a registration table written by hand whose
//! declarations break the rules of `native` (for the diagnostics E0771–E0773; the attributes
//! cannot write such declarations), `TestExt.OSHandle`, which uses the OS handles that
//! streams lend and hand over (`docs/design/net.md` 10), `TestExt.Nullable`, which passes
//! `Option` of value types as `Nullable<T>`, `TestExt.Files`, which uses the files of
//! the program, `TestExt.Host`, which reads the host, and `TestExt.Receiver`, a receiver of requests in
//! memory that sends whole requests to `THttpServer` the way the Playground's page does
//! (`docs/spec/stdlib/Puy.Net.HttpServer/README.md` 3.3).

use puy_core::ext::{Extension, ExtensionSet, fingerprint};

mod basic;
mod files;
mod nullable;
mod offload;
mod refused;

use basic::test_ext;
use files::{test_ext_files, test_ext_files_unsaid};
use nullable::test_ext_nullable;
use offload::test_ext_offload;
use refused::test_ext_refused;
pub use test_ext::{EXTENSION as TEST_EXT, SOURCE};

/// The extensions of the test runtime: the standard library's, as every runtime registers them,
/// and the test extensions.
pub fn extensions() -> ExtensionSet {
    puy_stdlib_ext::extensions()
        .with(&TEST_EXT)
        .with(test_ext_cfg::extension())
        .with(&TEST_EXT_BAD)
        .with(test_ext_files::extension())
        .with(test_ext_files_unsaid::extension())
        .with(test_ext_host::extension())
        .with(test_ext_offload::extension())
        .with(test_ext_refused::extension())
        .with(test_ext_os_handle::extension())
        .with(test_ext_nullable::extension())
        .with(test_ext_receiver::extension())
}

#[puy_ext::pascal_module(unit = "TestExt.Host")]
mod test_ext_host {
    use std::future::Future;
    use std::task::Poll;

    use puy_ext::prelude::*;

    #[pascal_callback(name = "THostFunc")]
    pub type HostFunc = fn(x: i32) -> i32;

    /// Models host I/O that can finish inline when the extension is called and polled.
    #[pascal_function]
    pub fn inline_or_later(ctx: &mut CallCtx<'_>, x: i32) -> impl Future<Output = i32> + 'static {
        let inline = ctx.host().inline.clone();
        let inline_at_call = inline.get();
        let mut first_poll = true;
        std::future::poll_fn(move |cx| {
            if std::mem::take(&mut first_poll) && !(inline_at_call && inline.get()) {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            Poll::Ready(x + 1)
        })
    }

    /// Reads the host hint after returning from a Pascal callback.
    #[pascal_function]
    pub fn apply_then_read_inline(
        ctx: &mut CallCtx<'_>,
        f: PasFn<HostFunc>,
        x: i32,
    ) -> Result<bool, PasError> {
        ctx.call(&f, vec![Value::from(x)])?;
        Ok(ctx.host().inline.get())
    }
}

const BAD_SOURCE: &str = r#"unit TestExtBad;

interface

type
  TPoint = record
    X, Y: Integer;
    Corners: array[0..1] of Integer;
  end;

  TNode = record
    Kids: TArray<TNode>;
  end;

  // Each level doubles the fields of the shape: `TWide12` has 12287 nodes, more than a shape may
  // have; `TWide10` has 3071
  TWide0 = record A: Integer; end;
  TWide1 = record A, B: TWide0; end;
  TWide2 = record A, B: TWide1; end;
  TWide3 = record A, B: TWide2; end;
  TWide4 = record A, B: TWide3; end;
  TWide5 = record A, B: TWide4; end;
  TWide6 = record A, B: TWide5; end;
  TWide7 = record A, B: TWide6; end;
  TWide8 = record A, B: TWide7; end;
  TWide9 = record A, B: TWide8; end;
  TWide10 = record A, B: TWide9; end;
  TWide11 = record A, B: TWide10; end;
  TWide12 = record A, B: TWide11; end;

  TOpen = class(TRefObject)
  public
    Count: Integer;
    procedure Run; native;
    procedure Plain;
    procedure Spin; virtual; native;
  end;

  TByRef = reference to procedure(var X: Integer);
  TArrayFunc = reference to function(const A: TArray<Integer>): Integer;

procedure Twice(var X: Integer); native;
procedure TakePoint(const P: TPoint); native;
procedure TakeByRef(const F: TByRef); native;
function MakePoint: TPoint; native;
procedure TakeObjects(const A: TArray<TRefObject>); native;
procedure TakeNode(const N: TNode); native;
procedure TakeWide(const W: TWide12); native;
procedure TakeNarrow(const W: TWide10); native;
function TakeArrays(const F: TArrayFunc): Integer; native;
procedure Same(A: Integer); overload; native;
procedure Same(A: string); overload; native;
procedure Later; forward; native;
procedure Bodied; native;
procedure Again;

implementation

procedure Hidden; forward; native;

procedure Again; native;

procedure TOpen.Plain;
begin
end;

procedure Bodied;
begin
end;

procedure Later;
begin
end;

end.
"#;

/// An extension that receives `TOSHandle` as a user's extension does: through the alias of the
/// class that `Puy.IO` names (`docs/spec/extensions.md` 7.2).
#[puy_ext::pascal_module(unit = "TestExt.OSHandle")]
mod test_ext_os_handle {
    use std::io::Write;

    use puy_ext::prelude::*;
    use puy_ext::{BorrowedOsHandle, OwnedOsHandle};

    #[pascal_class(name = "TOSHandle", unit = "Puy.IO")]
    pub type OsHandle = puy_ext::OsHandle;

    #[pascal_callback(name = "THandleProc")]
    pub type HandleProc = fn();

    fn io_error(err: std::io::Error) -> PasError {
        PasError::in_out(err.to_string(), 0)
    }

    /// A socket of our own on the same OS socket as `handle`.
    fn socket_of(handle: BorrowedOsHandle<'_>) -> Result<std::net::TcpStream, PasError> {
        match handle {
            #[cfg(unix)]
            BorrowedOsHandle::Fd(fd) => fd.try_clone_to_owned().map(Into::into).map_err(io_error),
            #[cfg(windows)]
            BorrowedOsHandle::Socket(socket) => socket
                .try_clone_to_owned()
                .map(Into::into)
                .map_err(io_error),
            #[cfg(windows)]
            BorrowedOsHandle::Handle(_) => Err(PasError::argument("not a socket")),
            #[cfg(not(any(unix, windows)))]
            BorrowedOsHandle::Host(..) => Err(PasError::argument("not a socket")),
        }
    }

    /// Whether the handle can be borrowed.
    #[pascal_function]
    pub fn handle_open(handle: PasObj<OsHandle>) -> Result<bool, PasError> {
        Ok(handle.borrow()?.raw().is_ok())
    }

    /// Borrows the handle, raising what borrowing raises.
    #[pascal_function]
    pub fn handle_check(handle: PasObj<OsHandle>) -> Result<(), PasError> {
        handle.borrow()?.raw().map(|_| ())
    }

    /// The local port of the socket behind the borrowed handle, asked of the OS.
    #[pascal_function]
    pub fn handle_socket_port(handle: PasObj<OsHandle>) -> Result<i32, PasError> {
        let handle = handle.borrow()?;
        let raw = handle.raw()?;
        let port = socket_of(raw.get())?.local_addr().map_err(io_error)?.port();
        Ok(i32::from(port))
    }

    /// Borrows the handle, calls `f`, and tells whether the OS handle was still open after it.
    #[pascal_function]
    pub fn hold_during(
        ctx: &mut CallCtx<'_>,
        handle: PasObj<OsHandle>,
        f: PasFn<HandleProc>,
    ) -> Result<bool, PasError> {
        let handle = handle.borrow()?;
        let raw = handle.raw()?;
        ctx.call(&f, vec![])?;
        Ok(socket_of(raw.get()).is_ok())
    }

    /// Takes the handle that was handed over and writes `data` to it before closing it; false
    /// when there is nothing to take.
    #[pascal_function]
    pub fn take_and_write(handle: PasObj<OsHandle>, data: &[u8]) -> Result<bool, PasError> {
        let Some(owned) = handle.borrow_mut()?.take() else {
            return Ok(false);
        };
        let mut writer: Box<dyn Write> = match owned {
            // A file writes to a socket and to a pipe alike.
            #[cfg(unix)]
            OwnedOsHandle::Fd(fd) => Box::new(std::fs::File::from(fd)),
            #[cfg(windows)]
            OwnedOsHandle::Socket(socket) => {
                let stream = std::net::TcpStream::from(socket);
                stream.set_nonblocking(false).map_err(io_error)?;
                Box::new(stream)
            }
            #[cfg(windows)]
            OwnedOsHandle::Handle(handle) => Box::new(std::fs::File::from(handle)),
            #[cfg(not(any(unix, windows)))]
            OwnedOsHandle::Host(_) => return Err(PasError::argument("not a socket or a pipe")),
        };
        writer.write_all(data).map_err(io_error)?;
        Ok(true)
    }
}

/// An extension whose declarations break the rules of `native` (E0771–E0773).
pub static TEST_EXT_BAD: Extension = Extension {
    unit: "TestExtBad",
    source: BAD_SOURCE,
    fingerprint: fingerprint(BAD_SOURCE),
    functions: &[],
    classes: &[],
    capabilities: &[],
};

/// `Option` of value types passed as `Nullable<T>` (`docs/spec/extensions.md` 7.7): as
/// parameters and results of functions and methods, and as fields of records.
/// A receiver of requests in memory (`docs/spec/stdlib/Puy.Net.HttpServer/README.md` 3.3, 7):
/// `Install` adds it to the isolate's host, and `Send` hands a request to the server that
/// listens on a port, or answers 503 itself when none does (as the Playground's page does).
#[puy_ext::pascal_module(unit = "TestExt.Receiver")]
mod test_ext_receiver {
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::future::{Future, poll_fn};
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use puy_ext::prelude::*;
    use puy_ext::{HostError, HostErrorKind, HostFuture};
    use puy_stdlib_ext::puy_net_http_server::{
        HttpReceiver, ReceivedRequest, RequestBody, RequestQueue, RequestReceiver, Responder,
        ResponseSink,
    };

    /// The open queues by port, shared by the receiver and `Send`.
    #[derive(Default)]
    struct Board {
        lanes: HashMap<u16, Rc<RefCell<Lane>>>,
        /// Who waits for a queue to open (`WaitOpen`)
        wakers: Vec<Waker>,
    }

    /// The board of the isolate, as `Install` adds it to the host's extras.
    struct SharedBoard(Rc<RefCell<Board>>);

    /// The requests sent to one port that the server has not taken yet.
    #[derive(Default)]
    struct Lane {
        pending: VecDeque<ReceivedRequest>,
        /// The next take fails (`FailQueue`)
        failing: bool,
        wakers: Vec<Waker>,
    }

    fn wake_all(wakers: &mut Vec<Waker>) {
        for waker in wakers.drain(..) {
            waker.wake();
        }
    }

    struct Receiver(Rc<RefCell<Board>>);

    impl RequestReceiver for Receiver {
        fn open(&mut self, port: u16) -> Option<Box<dyn RequestQueue>> {
            let lane = Rc::new(RefCell::new(Lane::default()));
            let mut board = self.0.borrow_mut();
            board.lanes.insert(port, Rc::clone(&lane));
            wake_all(&mut board.wakers);
            Some(Box::new(Queue {
                board: Rc::clone(&self.0),
                port,
                lane,
            }))
        }
    }

    struct Queue {
        board: Rc<RefCell<Board>>,
        port: u16,
        lane: Rc<RefCell<Lane>>,
    }

    impl RequestQueue for Queue {
        fn next(&mut self) -> HostFuture<Option<ReceivedRequest>> {
            let lane = Rc::clone(&self.lane);
            Box::pin(poll_fn(move |cx: &mut Context<'_>| {
                let mut lane = lane.borrow_mut();
                if lane.failing {
                    return Poll::Ready(Err(HostError::new(
                        HostErrorKind::Other,
                        "the test receiver failed",
                    )));
                }
                match lane.pending.pop_front() {
                    Some(request) => Poll::Ready(Ok(Some(request))),
                    None => {
                        lane.wakers.push(cx.waker().clone());
                        Poll::Pending
                    }
                }
            }))
        }
    }

    // The server takes no more requests: the ones it did not take are answered as a request to a
    // port without a server.
    impl Drop for Queue {
        fn drop(&mut self) {
            let mut board = self.board.borrow_mut();
            if board
                .lanes
                .get(&self.port)
                .is_some_and(|l| Rc::ptr_eq(l, &self.lane))
            {
                board.lanes.remove(&self.port);
            }
            drop(board);
            let pending: Vec<_> = self.lane.borrow_mut().pending.drain(..).collect();
            for request in pending {
                answer_unserved(request.responder, self.port);
            }
        }
    }

    /// The answer of the receiver itself to a request no server takes.
    fn answer_unserved(responder: Box<dyn Responder>, port: u16) {
        let mut sink = responder.respond(503, vec![("Content-Type".into(), "text/plain".into())]);
        drop(sink.write(format!("No server listens on port {port}").into_bytes()));
        sink.finish();
    }

    /// The body of a sent request: its pieces in order. A piece `!fail` fails the read and a
    /// piece `!hang` never arrives.
    struct Body(VecDeque<String>);

    impl RequestBody for Body {
        fn read(&mut self) -> HostFuture<Vec<u8>> {
            match self.0.pop_front() {
                None => Box::pin(std::future::ready(Ok(Vec::new()))),
                Some(piece) if piece == "!fail" => {
                    Box::pin(std::future::ready(Err(HostError::new(
                        HostErrorKind::ConnectionReset,
                        "the client reset the request",
                    ))))
                }
                Some(piece) if piece == "!hang" => Box::pin(std::future::pending()),
                Some(piece) => Box::pin(std::future::ready(Ok(piece.into_bytes()))),
            }
        }
    }

    /// What the client of one request sees.
    #[derive(Default)]
    struct Seen {
        status: Option<u16>,
        headers: Vec<String>,
        pieces: VecDeque<Vec<u8>>,
        /// How the response ended: `finished`, `cut` (the sink was dropped) or `unanswered`
        outcome: Option<&'static str>,
        gone: bool,
        wakers: Vec<Waker>,
    }

    impl Seen {
        fn end(&mut self, outcome: &'static str) {
            if self.outcome.is_none() {
                self.outcome = Some(outcome);
            }
            wake_all(&mut self.wakers);
        }
    }

    struct FakeResponder(Rc<RefCell<Seen>>);

    impl Responder for FakeResponder {
        fn respond(
            self: Box<Self>,
            status: u16,
            headers: Vec<(String, String)>,
        ) -> Box<dyn ResponseSink> {
            {
                let mut seen = self.0.borrow_mut();
                seen.status = Some(status);
                seen.headers = headers
                    .into_iter()
                    .map(|(n, v)| format!("{n}: {v}"))
                    .collect();
                wake_all(&mut seen.wakers);
            }
            Box::new(FakeSink(Rc::clone(&self.0)))
        }
    }

    impl Drop for FakeResponder {
        fn drop(&mut self) {
            let mut seen = self.0.borrow_mut();
            if seen.status.is_none() {
                seen.end("unanswered");
            }
        }
    }

    struct FakeSink(Rc<RefCell<Seen>>);

    impl ResponseSink for FakeSink {
        fn write(&mut self, piece: Vec<u8>) -> HostFuture<()> {
            let mut seen = self.0.borrow_mut();
            if seen.gone {
                return Box::pin(std::future::ready(Err(HostError::new(
                    HostErrorKind::BrokenPipe,
                    "the client went away",
                ))));
            }
            seen.pieces.push_back(piece);
            wake_all(&mut seen.wakers);
            Box::pin(std::future::ready(Ok(())))
        }

        fn finish(self: Box<Self>) {
            self.0.borrow_mut().end("finished");
        }

        fn closed(&mut self) -> HostFuture<()> {
            let seen = Rc::clone(&self.0);
            Box::pin(poll_fn(move |cx: &mut Context<'_>| {
                let mut seen = seen.borrow_mut();
                if seen.gone {
                    Poll::Ready(Ok(()))
                } else {
                    seen.wakers.push(cx.waker().clone());
                    Poll::Pending
                }
            }))
        }
    }

    impl Drop for FakeSink {
        fn drop(&mut self) {
            self.0.borrow_mut().end("cut");
        }
    }

    /// A request sent with `Send`, as its client sees the answer.
    #[pascal_class(name = "TTestExchange")]
    pub struct TestExchange {
        seen: Rc<RefCell<Seen>>,
    }

    fn port_of(port: i32) -> Result<u16, PasError> {
        u16::try_from(port).map_err(|_| PasError::range_error("the port is not in 0..65535"))
    }

    fn board(ctx: &mut CallCtx<'_>) -> Result<Rc<RefCell<Board>>, PasError> {
        match ctx.host().extras.get::<SharedBoard>() {
            Some(b) => Ok(Rc::clone(&b.0)),
            None => Err(PasError::new(
                "EInvalidOperation",
                "the test receiver is not installed",
            )),
        }
    }

    /// Adds the receiver to the isolate's host: `THttpServer.Run` takes its requests from then on.
    #[pascal_function]
    pub fn install(ctx: &mut CallCtx<'_>) {
        let board = Rc::new(RefCell::new(Board::default()));
        ctx.host().extras.insert(SharedBoard(Rc::clone(&board)));
        ctx.host()
            .extras
            .insert(HttpReceiver(Box::new(Receiver(board))));
    }

    /// Returns once a server takes the requests of `Port`.
    #[pascal_function(cancel = "drop")]
    pub fn wait_open(
        ctx: &mut CallCtx<'_>,
        port: i32,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let board = board(ctx).and_then(|b| Ok((b, port_of(port)?)));
        async move {
            let (board, port) = board?;
            poll_fn(move |cx: &mut Context<'_>| {
                let mut board = board.borrow_mut();
                if board.lanes.contains_key(&port) {
                    Poll::Ready(Ok(()))
                } else {
                    board.wakers.push(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await
        }
    }

    /// Sends a request to the server of `Port`: the headers as two arrays, the body in pieces.
    #[allow(clippy::too_many_arguments)]
    #[pascal_function]
    pub fn send(
        ctx: &mut CallCtx<'_>,
        port: i32,
        method: String,
        path_with_query: String,
        authority: String,
        names: Vec<String>,
        values: Vec<String>,
        pieces: Vec<String>,
    ) -> Result<TestExchange, PasError> {
        let board = board(ctx)?;
        let port = port_of(port)?;
        let seen = Rc::new(RefCell::new(Seen::default()));
        let request = ReceivedRequest {
            method,
            scheme: "http".into(),
            authority,
            path_with_query,
            headers: names.into_iter().zip(values).collect(),
            body: (!pieces.is_empty())
                .then(|| Box::new(Body(pieces.into())) as Box<dyn RequestBody>),
            responder: Box::new(FakeResponder(Rc::clone(&seen))),
        };
        let lane = board.borrow().lanes.get(&port).cloned();
        match lane {
            Some(lane) => {
                let mut lane = lane.borrow_mut();
                lane.pending.push_back(request);
                wake_all(&mut lane.wakers);
            }
            None => answer_unserved(request.responder, port),
        }
        Ok(TestExchange { seen })
    }

    /// Makes the next take of the requests of `Port` fail, as a broken receiver does.
    #[pascal_function]
    pub fn fail_queue(ctx: &mut CallCtx<'_>, port: i32) -> Result<(), PasError> {
        let board = board(ctx)?;
        let port = port_of(port)?;
        let lane = board.borrow().lanes.get(&port).cloned();
        if let Some(lane) = lane {
            let mut lane = lane.borrow_mut();
            lane.failing = true;
            wake_all(&mut lane.wakers);
        }
        Ok(())
    }

    #[pascal_methods]
    impl TestExchange {
        /// The status of the answer, once its head arrived; -1 for a request left unanswered.
        #[pascal_function(cancel = "drop")]
        pub fn status(&mut self) -> impl Future<Output = Result<i32, PasError>> + 'static {
            let seen = Rc::clone(&self.seen);
            poll_fn(move |cx: &mut Context<'_>| {
                let mut seen = seen.borrow_mut();
                if let Some(status) = seen.status {
                    Poll::Ready(Ok(i32::from(status)))
                } else if seen.outcome.is_some() {
                    Poll::Ready(Ok(-1))
                } else {
                    seen.wakers.push(cx.waker().clone());
                    Poll::Pending
                }
            })
        }

        /// The headers of the answer, as `Name: Value`.
        #[pascal_function]
        pub fn headers(&self) -> Vec<String> {
            self.seen.borrow().headers.clone()
        }

        /// The next piece of the body as text; empty once it ended.
        #[pascal_function(cancel = "drop")]
        pub fn read_piece(&mut self) -> impl Future<Output = Result<String, PasError>> + 'static {
            let seen = Rc::clone(&self.seen);
            poll_fn(move |cx: &mut Context<'_>| {
                let mut seen = seen.borrow_mut();
                if let Some(piece) = seen.pieces.pop_front() {
                    Poll::Ready(Ok(String::from_utf8_lossy(&piece).into_owned()))
                } else if seen.outcome.is_some() {
                    Poll::Ready(Ok(String::new()))
                } else {
                    seen.wakers.push(cx.waker().clone());
                    Poll::Pending
                }
            })
        }

        /// How the answer ended (`finished`, `cut`, `unanswered`), or '' while it goes on.
        #[pascal_function]
        pub fn outcome(&self) -> String {
            self.seen.borrow().outcome.unwrap_or("").to_string()
        }

        /// The client goes away: later pieces fail, and the server learns it.
        #[pascal_function]
        pub fn leave(&mut self) {
            let mut seen = self.seen.borrow_mut();
            seen.gone = true;
            wake_all(&mut seen.wakers);
        }
    }
}

// Exercise both cfg outcomes independently of the target and enabled features.
#[allow(clippy::non_minimal_cfg)]
#[puy_ext::pascal_module(unit = "TestExt.Cfg")]
mod test_ext_cfg {
    #[cfg(any())]
    #[pascal_const]
    pub const HIDDEN: i32 = 1;

    #[cfg(any())]
    #[pascal_class(name = "TForeign", unit = "Missing")]
    pub type Foreign = crate::Missing;

    #[cfg(any())]
    #[pascal_class(name = "THidden")]
    pub struct Hidden;

    #[cfg(any())]
    #[pascal_record(name = "THiddenRecord")]
    pub struct HiddenRecord {
        pub x: i32,
    }

    #[cfg(any())]
    #[pascal_enum(name = "THiddenEnum")]
    pub enum HiddenEnum {
        First,
    }

    #[cfg(any())]
    #[pascal_exception(name = "EHidden")]
    pub struct HiddenError;

    #[cfg(any())]
    #[pascal_callback(name = "THiddenCallback")]
    pub type HiddenCallback = fn(x: i32);

    #[cfg(all())]
    #[pascal_function]
    pub fn answer() -> i32 {
        42
    }

    /// Disabled documentation.
    #[cfg(all())]
    #[cfg(any())]
    #[pascal_function]
    pub fn disabled() {}

    #[cfg(all())]
    #[pascal_class(name = "TProbe")]
    pub struct Probe;

    #[pascal_methods]
    impl Probe {
        #[pascal_constructor]
        pub fn new() -> Self {
            Self
        }

        #[cfg(all())]
        #[pascal_function(getter = "Number")]
        pub fn read_number(&self) -> i32 {
            7
        }

        #[cfg(any())]
        #[pascal_function(setter = "Number")]
        pub fn write_number(&self, value: i32) {}
    }

    #[cfg(any())]
    #[pascal_methods]
    impl Probe {
        pub fn skipped(&self) {}
    }
}

// Disabled declarations, their docs and incomplete properties must leave no source behind.
#[test]
fn cfg_filters_unit_source() {
    assert_eq!(
        test_ext_cfg::SOURCE,
        "unit TestExt.Cfg;

interface

type
  TProbe = class;

  TProbe = class sealed(TRefObject)
  public
    constructor Create; native;
    function ReadNumber: Integer; native;
  end;

function Answer: Integer; native;

implementation

end.
"
    );
}

// Native lookup must see exactly the enabled routines in declaration order.
#[test]
fn cfg_filters_registration() {
    let names: Vec<_> = test_ext_cfg::EXTENSION
        .functions
        .iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(names, ["Answer", "TProbe.Create", "TProbe.ReadNumber"]);
}

// A disabled alias must not reserve a position or spelling in the uses clause.
#[test]
fn cfg_orders_units_by_first_enabled_alias() {
    #[allow(dead_code)]
    #[puy_ext::pascal_module(unit = "TestExt.Aliases")]
    mod aliases {
        #[cfg(any())]
        #[pascal_class(name = "TFirst", unit = "ALPHA")]
        pub type First = Missing;

        #[pascal_class(name = "TSecond", unit = "Beta")]
        pub type Second = i32;

        #[pascal_class(name = "TThird", unit = "Alpha")]
        pub type Third = i64;

        #[pascal_class(name = "TFourth", unit = "BETA")]
        pub type Fourth = u32;
    }

    assert_eq!(
        aliases::SOURCE,
        "unit TestExt.Aliases;\n\ninterface\n\nuses\n  Beta, Alpha;\n\nimplementation\n\nend.\n"
    );
}

// No type heading or routine separator should survive an entirely disabled module body.
#[test]
fn cfg_omits_empty_sections() {
    #[puy_ext::pascal_module(unit = "TestExt.Empty")]
    mod empty {
        #[cfg(any())]
        #[pascal_class(name = "THidden")]
        pub struct Hidden;

        #[cfg(any())]
        #[pascal_function]
        pub fn disabled() {}
    }

    assert_eq!(
        empty::extension().source,
        "unit TestExt.Empty;\n\ninterface\n\nimplementation\n\nend.\n"
    );
}

// Keep an unused alias, but omit units referenced only by disabled signatures.
#[test]
fn cfg_filters_units_by_enabled_signatures() {
    #[allow(dead_code)]
    #[puy_ext::pascal_module(unit = "TestExt.Signatures")]
    mod signatures {
        use puy_ext::PasObj;

        #[pascal_class(name = "TInput", unit = "Inputs")]
        pub type Input = i32;
        #[pascal_class(name = "TOutput", unit = "Outputs")]
        pub type Output = i64;
        #[pascal_class(name = "TUnused", unit = "Unused")]
        pub type Unused = u32;

        #[cfg(any())]
        #[pascal_function]
        pub fn make() -> Output {
            1
        }

        #[cfg(any())]
        #[pascal_callback(name = "TVisit")]
        pub type Visit = fn(x: PasObj<Input>, y: PasObj<Output>);

        // One enabled reference keeps Inputs even though Visit is disabled.
        #[pascal_function]
        pub fn consume(x: PasObj<Input>) {
            let _ = x;
        }
    }

    assert_eq!(
        signatures::SOURCE,
        "unit TestExt.Signatures;\n\ninterface\n\nuses\n  Inputs, Unused;\n\nprocedure Consume(const X: TInput); native;\n\nimplementation\n\nend.\n"
    );
}
