//! The isolate's side of one SQLite connection (`docs/design/data.md` 5.1): the lane its
//! worker lives on, the bindings gathered for the next run of each statement, and the batch of
//! rows each query has read last. Only the operations whose answer the Pascal side needs wait
//! for the lane; ending a query early and closing a statement are put on it without waiting
//! (the lane runs its jobs in order, so they come before the next operation).
//!
//! An operation the program waits for is given up when its future is dropped (a deadline or a
//! cancel; `docs/design/data.md` 5.2): the drop marks it in the [`Interrupt`] the worker shares,
//! which stops its statement on the lane or keeps it from starting, and puts on the lane what
//! the statement needs to be left in order.
//!
//! A connection of `puy-fs` (`docs/design/data.md` 7.2) answers the requests of its VFS: the
//! future of an operation ends with the operation's result or with the next request the lane
//! waits on (`NativeResult::request`), which the Pascal side carries out on its `IFileSystem` and
//! answers with `Answer`, whose future ends the same way. A second lane of the connection waits
//! for either, so that the isolate's other tasks run meanwhile.
//!
//! A connection of `ssInMemory` (`docs/spec/stdlib/Puy.Data.Sqlite/README.md` 1.2) holds its
//! database in memory: after each job that a transaction committed in, the lane leaves the
//! database taken out in [`Session::images`], which the Pascal side takes and writes back.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use puy_ext::{CallCtx, ExtLane, PasError};
use rusqlite::ffi;

use super::enabled::{Batch, Failure, Images, InMemory, Interrupt, OpenOptions, Param, SqlValue, Worker};
use super::native::NativeResult;
use super::vfs::{ANSWER_FAILED, Answer, Bridge, Context, Request};

/// The future of an operation the Pascal side waits for.
type Waited = Pin<Box<dyn Future<Output = Result<NativeResult, PasError>>>>;

/// An operation of a `puy-fs` connection that has posted a request: its own future, and the
/// number of its job, whose end the waiter's lane waits for.
struct Pending {
    done: Waited,
    seq: u64,
}

/// The isolate's side of the VFS of a `puy-fs` connection.
struct FsSide {
    bridge: Arc<Bridge>,
    /// The lane that waits for a request or the end of a job.
    waiter: Rc<ExtLane>,
    /// The operation the Pascal side carries out the requests of.
    op: Rc<RefCell<Option<Pending>>>,
    /// The request the Pascal side carries out (0: none).
    serving: Rc<Cell<u64>>,
}

/// The columns of a query and the batch of rows read last.
struct Cursor {
    columns: Vec<String>,
    batch: Batch,
}

type Shared = Arc<Mutex<Option<Worker>>>;

/// What is put on the lane after an operation given up.
type Cleanup = Box<dyn FnOnce(&mut Worker) + Send>;

/// The characters of the SQL that a warning of a long operation names (W0029).
const TARGET_CHARS: usize = 60;

pub struct Session {
    lane: Rc<ExtLane>,
    worker: Shared,
    interrupt: Arc<Interrupt>,
    next_id: i64,
    next_op: u64,
    pending: HashMap<i64, Vec<(Param, SqlValue)>>,
    cursors: Rc<RefCell<HashMap<i64, Cursor>>>,
    /// The start of each statement's SQL, as W0029 names it.
    targets: HashMap<i64, String>,
    /// What the connection's VFS reads (once opened).
    context: Option<Arc<Context>>,
    /// The number of the next job the isolate waits for.
    next_seq: u64,
    fs: Option<FsSide>,
    /// The database the lane took out after a commit (`ssInMemory`), until the Pascal side
    /// takes it.
    images: Images,
}

fn closed() -> Failure {
    Failure::new(ffi::SQLITE_MISUSE, "the connection is closed")
}

fn answer(result: Result<NativeResult, Failure>) -> NativeResult {
    result.unwrap_or_else(|failure| NativeResult {
        code: failure.extended_code & 0xff,
        extended_code: failure.extended_code,
        message: failure.message,
        ..NativeResult::default()
    })
}

/// The start of `sql` that W0029 names (`docs/spec/stdlib/Puy.Data.Sqlite/README.md` 5.1): its
/// blanks (line breaks included) made one space, cut after 60 characters with `...` (a blank
/// before the cut dropped). It holds no value of a parameter.
pub fn target(sql: &str) -> String {
    let text = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(TARGET_CHARS) {
        None => text,
        Some((end, _)) => format!("{}...", text[..end].trim_end()),
    }
}

/// Whether `path` names an in-memory database, which opens without the file system. It reads a
/// URI as SQLite does where that makes a database in memory (the text before `#`, the option
/// names and values compared case-sensitively, the last `mode` winning); what it does not decode
/// (`%XX`) counts as a file, so that a string that SQLite opens as a file never passes.
pub fn is_memory(path: &str) -> bool {
    if path == ":memory:" {
        return true;
    }
    let Some(uri) = path.strip_prefix("file:") else {
        return false;
    };
    let uri = uri.split_once('#').map_or(uri, |(uri, _)| uri);
    let (name, query) = uri.split_once('?').unwrap_or((uri, ""));
    let mode = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .rfind(|(key, _)| *key == "mode")
        .map(|(_, value)| value);
    name == ":memory:" || mode == Some("memory")
}

/// Whether `path` is a `file:` URI with the parameter `vfs`, which would open the database
/// past the connection's VFS (`docs/spec/stdlib/Puy.Data.Sqlite/README.md` 1). It reads the
/// URI as SQLite does where that names a VFS: the text before `#`, and the names decoded from
/// `%XX` before they are compared (`v%66s` is `vfs`), case-sensitively. Unlike [`is_memory`],
/// decoding here leans to refusing.
pub fn names_vfs(path: &str) -> bool {
    let Some(uri) = path.strip_prefix("file:") else {
        return false;
    };
    let uri = uri.split_once('#').map_or(uri, |(uri, _)| uri);
    let query = uri.split_once('?').map_or("", |(_, query)| query);
    query
        .split('&')
        .any(|pair| percent_decoded(pair.split_once('=').map_or(pair, |(key, _)| key)) == b"vfs")
}

/// `text` with each `%XX` (two hexadecimal digits) made the byte it names; other bytes as they
/// are.
fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|_| bytes[i] == b'%')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match hex {
            Some(byte) => {
                decoded.push(byte);
                i += 3;
            }
            None => {
                decoded.push(bytes[i]);
                i += 1;
            }
        }
    }
    decoded
}

/// What the Pascal side reads of a request of the VFS.
fn request_result(request: Request) -> NativeResult {
    let mut result = NativeResult {
        request: request.kind(),
        ..NativeResult::default()
    };
    match request {
        Request::Open { file, path, flags } => {
            result.file_id = file;
            result.path = path;
            result.flags = flags;
        }
        Request::Read { file, offset, count } => {
            result.file_id = file;
            result.offset = offset;
            result.size = count;
        }
        Request::Write { file, offset, data } => {
            result.file_id = file;
            result.offset = offset;
            result.data = data;
        }
        Request::Truncate { file, size } => {
            result.file_id = file;
            result.size = size;
        }
        Request::Sync { file } | Request::Size { file } | Request::Close { file } => {
            result.file_id = file;
        }
        Request::Delete { path } | Request::Access { path } => result.path = path,
    }
    result
}

/// Drops the waiting operation (giving it up) unless disarmed: the future that waited for its
/// next event was dropped.
struct DropPending(Option<Rc<RefCell<Option<Pending>>>>);

impl Drop for DropPending {
    fn drop(&mut self) {
        if let Some(op) = self.0.take() {
            let pending = op.borrow_mut().take();
            drop(pending);
        }
    }
}

/// The future of the next event of the operation `fs.op`: the request the lane posts, or the
/// operation's result once its job has ended.
fn next_event(fs: &FsSide) -> Waited {
    let op = Rc::clone(&fs.op);
    let bridge = Arc::clone(&fs.bridge);
    let waiter = Rc::clone(&fs.waiter);
    let serving = Rc::clone(&fs.serving);
    Box::pin(async move {
        let mut guard = DropPending(Some(Rc::clone(&op)));
        let Some(seq) = op.borrow().as_ref().map(|pending| pending.seq) else {
            guard.0 = None;
            return Err(PasError::invalid_operation(
                "no operation of the connection waits for an answer",
            ));
        };
        loop {
            let waiting = Arc::clone(&bridge);
            waiter.run(move || waiting.wait_event(seq)).await?;
            if let Some((id, request)) = bridge.take_request() {
                guard.0 = None;
                serving.set(id);
                return Ok(request_result(request));
            }
            // A request withdrawn before it was taken (its operation was given up) wakes the
            // waiter too: the job may still post one
            if bridge.has_finished(seq) {
                break;
            }
        }
        guard.0 = None;
        let pending = op
            .borrow_mut()
            .take()
            .expect("the operation waits until its job has ended");
        pending.done.await
    })
}

/// Puts `f` on the lane without waiting for it.
fn put_on(lane: &ExtLane, worker: &Shared, f: impl FnOnce(&mut Worker) + Send + 'static) {
    let worker = Arc::clone(worker);
    drop(lane.run(move || {
        if let Some(worker) = worker
            .lock()
            .expect("a job on the lane does not panic")
            .as_mut()
        {
            f(worker);
            worker.settle();
        }
    }));
}

/// Tells the isolate's side of `puy-fs` that the job `seq` has ended.
fn finish(bridge: Option<&Bridge>, seq: u64) {
    if let Some(bridge) = bridge {
        bridge.finish(seq);
    }
}

/// Gives up the operation `op` if it is dropped before it is disarmed.
struct GiveUp {
    interrupt: Arc<Interrupt>,
    op: u64,
    lane: Rc<ExtLane>,
    worker: Shared,
    cleanup: Option<Cleanup>,
}

impl GiveUp {
    /// The operation has given its answer.
    fn disarm(mut self) {
        self.cleanup = None;
        self.op = 0;
    }
}

impl Drop for GiveUp {
    fn drop(&mut self) {
        if self.op == 0 {
            return;
        }
        self.interrupt.cancel(self.op);
        if let Some(cleanup) = self.cleanup.take() {
            put_on(&self.lane, &self.worker, cleanup);
        }
    }
}

/// Runs `f` on the lane as the operation `op`, unless it was given up before it starts.
fn begin<T>(interrupt: &Interrupt, op: u64, f: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    if !interrupt.begin(op) {
        return Err(Failure::new(ffi::SQLITE_INTERRUPT, "interrupted"));
    }
    let result = f();
    interrupt.end();
    result
}

impl Session {
    pub fn new(ctx: &mut CallCtx<'_>) -> Result<Self, PasError> {
        Ok(Self {
            lane: Rc::new(ctx.lane()?),
            worker: Arc::new(Mutex::new(None)),
            interrupt: Arc::default(),
            next_id: 1,
            next_op: 1,
            pending: HashMap::new(),
            cursors: Rc::default(),
            targets: HashMap::new(),
            context: None,
            next_seq: 1,
            fs: None,
            images: Images::default(),
        })
    }

    /// Gives the connection's VFS the time of the isolate's clock layer.
    fn tick(&self, ctx: &mut CallCtx<'_>) {
        if let Some(context) = &self.context {
            context.set_clock(ctx.wall_clock());
        }
    }

    /// The number of the next job the isolate waits for, and the bridge its end is told on.
    fn ending(&mut self) -> (u64, Option<Arc<Bridge>>) {
        let seq = self.next_seq;
        self.next_seq += 1;
        (seq, self.fs.as_ref().map(|fs| Arc::clone(&fs.bridge)))
    }

    /// The future the Pascal side waits on for the operation `done` (the job `seq`): `done`
    /// itself, or for `puy-fs` the next event of the operation.
    fn drive(&mut self, seq: u64, done: impl Future<Output = Result<NativeResult, PasError>> + 'static) -> Waited {
        if self.fs.is_none() {
            return Box::pin(done);
        }
        // An operation left waiting (the Pascal side neither answered nor gave it up) is given
        // up now
        self.abandon();
        let fs = self.fs.as_ref().expect("a connection of puy-fs");
        *fs.op.borrow_mut() = Some(Pending {
            done: Box::pin(done),
            seq,
        });
        next_event(fs)
    }

    /// Answers the request the Pascal side carried out, and waits for the next event of the
    /// operation.
    pub fn answer(&mut self, ctx: &mut CallCtx<'_>, answer: Answer) -> Waited {
        self.tick(ctx);
        let Some(fs) = &self.fs else {
            return Box::pin(std::future::ready(Err(PasError::invalid_operation(
                "the connection has no request to answer",
            ))));
        };
        let id = fs.serving.replace(0);
        if id != 0 {
            fs.bridge.answer(id, answer);
        }
        next_event(fs)
    }

    /// Gives up the operation whose request the Pascal side failed to carry out: the request
    /// fails, and the operation is stopped (`docs/design/data.md` 5.2).
    pub fn abandon(&mut self) {
        let Some(fs) = &self.fs else {
            return;
        };
        let id = fs.serving.replace(0);
        if id != 0 {
            fs.bridge.answer(id, Answer {
                code: ANSWER_FAILED,
                ..Answer::default()
            });
        }
        let pending = fs.op.borrow_mut().take();
        drop(pending);
    }

    /// The guard that gives up the next operation when dropped, and the operation's number.
    fn give_up(&mut self, cleanup: Option<Cleanup>) -> GiveUp {
        let op = self.next_op;
        self.next_op += 1;
        GiveUp {
            interrupt: Arc::clone(&self.interrupt),
            op,
            lane: Rc::clone(&self.lane),
            worker: Arc::clone(&self.worker),
            cleanup,
        }
    }

    /// Runs `f` on the worker on the lane as an operation that dropping the future gives up;
    /// `cleanup` is then put on the lane after it. The number of the job comes first.
    fn job<T: Send + 'static>(
        &mut self,
        cleanup: Option<Cleanup>,
        f: impl FnOnce(&mut Worker) -> Result<T, Failure> + Send + 'static,
    ) -> (u64, impl Future<Output = Result<Result<T, Failure>, PasError>> + 'static) {
        let (seq, bridge) = self.ending();
        let guard = self.give_up(cleanup);
        let (interrupt, op) = (Arc::clone(&self.interrupt), guard.op);
        let worker = Arc::clone(&self.worker);
        let done = self.lane.run(move || {
            let result = begin(&interrupt, op, || {
                match worker
                    .lock()
                    .expect("a job on the lane does not panic")
                    .as_mut()
                {
                    Some(worker) => {
                        let result = f(worker);
                        worker.settle();
                        result
                    }
                    None => Err(closed()),
                }
            });
            finish(bridge.as_deref(), seq);
            result
        });
        let done = async move {
            let result = done.await;
            guard.disarm();
            result
        };
        (seq, done)
    }

    /// Runs `f` on the worker on the lane to its end, even when the future is dropped.
    fn job_to_end<T: Send + 'static>(
        &mut self,
        f: impl FnOnce(&mut Worker) -> Result<T, Failure> + Send + 'static,
    ) -> (u64, impl Future<Output = Result<Result<T, Failure>, PasError>> + 'static) {
        let (seq, bridge) = self.ending();
        let worker = Arc::clone(&self.worker);
        let done = self.lane.run(move || {
            let result = match worker
                .lock()
                .expect("a job on the lane does not panic")
                .as_mut()
            {
                Some(worker) => {
                    let result = f(worker);
                    worker.settle();
                    result
                }
                None => Err(closed()),
            };
            finish(bridge.as_deref(), seq);
            result
        });
        (seq, done)
    }

    /// Puts `f` on the lane without waiting for it.
    fn put(&self, f: impl FnOnce(&mut Worker) + Send + 'static) {
        put_on(&self.lane, &self.worker, f);
    }

    /// Names the statement `id` in a warning of a long operation (W0029).
    fn watch(&self, ctx: &mut CallCtx<'_>, id: i64) {
        if let Some(target) = self.targets.get(&id) {
            ctx.set_wait_target(target.clone());
        }
    }

    /// Opens the database. `fs`: its files go through the Pascal side (`puy-fs`), else the OS's.
    /// `in_memory`: the bytes the Pascal side read and the limit of the size (`ssInMemory`); the
    /// database is then in memory, opened without a file system.
    pub fn open(
        &mut self,
        ctx: &mut CallCtx<'_>,
        path: &str,
        mut options: OpenOptions,
        fs: bool,
        in_memory: Option<(Vec<u8>, i64)>,
    ) -> Waited {
        let memory = is_memory(path) || in_memory.is_some();
        let fs = fs && !memory;
        options.in_memory = in_memory.map(|(image, limit)| InMemory {
            image,
            limit,
            images: Arc::clone(&self.images),
        });
        let check = if names_vfs(path) {
            Err(PasError::new(
                "ENotSupportedException",
                "the URI parameter vfs is not supported",
            ))
        } else if fs {
            // The waiter's lane needs a thread of its own, and the host's threads. `TSqliteDriver`
            // opens such a database with `ssInMemory` on a host without threads (`HostHasThreads`;
            // docs/spec/stdlib/Puy.Data.Sqlite/README.md 1.2), so this only guards other callers
            match ctx.host().offload {
                Some(_) => ctx.lane().map(|waiter| Some(Rc::new(waiter))),
                None => Err(PasError::new(
                    "ENotSupportedException",
                    "a database file of the program's file system needs the host's threads",
                )),
            }
        } else if memory {
            Ok(None)
        } else {
            match ctx.host().fs() {
                Err(e) => Err(PasError::host(&e, e.to_string())),
                Ok(fs) if !fs.is_native_os() => Err(PasError::new(
                    "ENotSupportedException",
                    "a database file can only be opened on the file system of the OS",
                )),
                Ok(_) => Ok(None),
            }
        };
        let waiter = match check {
            Ok(waiter) => waiter,
            Err(e) => return Box::pin(std::future::ready(Err(e))),
        };
        let context = match waiter {
            Some(waiter) => {
                let bridge = Arc::new(Bridge::default());
                self.fs = Some(FsSide {
                    bridge: Arc::clone(&bridge),
                    waiter,
                    op: Rc::default(),
                    serving: Rc::default(),
                });
                Context::fs(Arc::clone(&self.interrupt), bridge)
            }
            None => Context::os(Arc::clone(&self.interrupt)),
        };
        self.context = Some(Arc::clone(&context));
        self.tick(ctx);
        ctx.set_wait_target(path);
        let path = path.to_owned();
        let worker = Arc::clone(&self.worker);
        let interrupt = Arc::clone(&self.interrupt);
        let (seq, bridge) = self.ending();
        let guard = self.give_up(None);
        let op = guard.op;
        let opened = self.lane.run(move || {
            let result = begin(&interrupt, op, || {
                Worker::open(&path, &options, context).map(|opened| {
                    *worker.lock().expect("a job on the lane does not panic") = Some(opened);
                })
            });
            finish(bridge.as_deref(), seq);
            result
        });
        let done = async move {
            let opened = opened.await?;
            guard.disarm();
            Ok(answer(opened.map(|()| NativeResult::default())))
        };
        self.drive(seq, done)
    }

    pub fn prepare(
        &mut self,
        ctx: &mut CallCtx<'_>,
        sql: &str,
    ) -> Waited {
        let id = self.next_id;
        // 64 bits never wrap, so a number is never given to two statements
        self.next_id += 1;
        self.targets.insert(id, target(sql));
        self.tick(ctx);
        self.watch(ctx, id);
        let sql = sql.to_owned();
        // Given up, the statement may have been prepared all the same
        let forget: Cleanup = Box::new(move |worker| worker.finalize(id));
        let (seq, done) = self.job(Some(forget), move |worker| worker.prepare(id, &sql));
        self.drive(seq, async move {
            let count = done.await?;
            Ok(answer(count.map(|param_count| NativeResult {
                id,
                param_count,
                ..NativeResult::default()
            })))
        })
    }

    pub fn bind(&mut self, id: i64, index: i32, name: &str, value: SqlValue) {
        let param = if name.is_empty() {
            Param::Index(index)
        } else {
            Param::Name(name.to_owned())
        };
        self.pending.entry(id).or_default().push((param, value));
    }

    pub fn execute(
        &mut self,
        ctx: &mut CallCtx<'_>,
        id: i64,
    ) -> Waited {
        self.tick(ctx);
        self.watch(ctx, id);
        let params = self.pending.remove(&id).unwrap_or_default();
        self.cursors.borrow_mut().remove(&id);
        let (seq, done) = self.job(None, move |worker| worker.execute(id, params));
        self.drive(seq, async move {
            let run = done.await?;
            Ok(answer(run.map(|(changes, last_insert_id)| NativeResult {
                changes,
                last_insert_id,
                ..NativeResult::default()
            })))
        })
    }

    pub fn query(
        &mut self,
        ctx: &mut CallCtx<'_>,
        id: i64,
    ) -> Waited {
        self.tick(ctx);
        self.watch(ctx, id);
        let params = self.pending.remove(&id).unwrap_or_default();
        self.cursors.borrow_mut().remove(&id);
        let cursors = Rc::clone(&self.cursors);
        // Given up after it read rows, the query would keep its read lock without the reset
        let reset: Cleanup = Box::new(move |worker| worker.reset(id));
        let (seq, done) = self.job(Some(reset), move |worker| worker.query(id, params));
        self.drive(seq, async move {
            let started = done.await?;
            Ok(answer(started.map(|(columns, batch)| {
                cursors.borrow_mut().insert(id, Cursor { columns, batch });
                NativeResult::default()
            })))
        })
    }

    pub fn fetch(
        &mut self,
        ctx: &mut CallCtx<'_>,
        id: i64,
    ) -> Waited {
        self.tick(ctx);
        self.watch(ctx, id);
        let cursors = Rc::clone(&self.cursors);
        let reset: Cleanup = Box::new(move |worker| worker.reset(id));
        let (seq, done) = self.job(Some(reset), move |worker| worker.fetch(id));
        self.drive(seq, async move {
            let fetched = done.await?;
            Ok(answer(fetched.map(|batch| {
                if let Some(cursor) = cursors.borrow_mut().get_mut(&id) {
                    cursor.batch = batch;
                }
                NativeResult::default()
            })))
        })
    }

    pub fn reset(&mut self, id: i64) {
        self.pending.remove(&id);
        let unfinished = self
            .cursors
            .borrow_mut()
            .remove(&id)
            .is_some_and(|cursor| !cursor.batch.done);
        if unfinished {
            self.put(move |worker| worker.reset(id));
        }
    }

    pub fn finalize(&mut self, id: i64) {
        self.pending.remove(&id);
        self.targets.remove(&id);
        self.cursors.borrow_mut().remove(&id);
        self.put(move |worker| worker.finalize(id));
    }

    pub fn exec_sql(
        &mut self,
        ctx: &mut CallCtx<'_>,
        sql: &str,
    ) -> Waited {
        self.tick(ctx);
        ctx.set_wait_target(target(sql));
        let sql = sql.to_owned();
        let (seq, done) = self.job(None, move |worker| worker.exec_sql(&sql));
        self.drive(seq, async move { Ok(answer(done.await?.map(|()| NativeResult::default()))) })
    }

    pub fn rollback(&mut self, ctx: &mut CallCtx<'_>) -> Waited {
        self.tick(ctx);
        ctx.set_wait_target("ROLLBACK");
        let (seq, done) = self.job_to_end(|worker| worker.rollback());
        self.drive(seq, async move { Ok(answer(done.await?.map(|()| NativeResult::default()))) })
    }

    /// Puts on the lane a rollback of the open transaction (nothing when none is open), and
    /// `PRAGMA query_only = OFF` when `query_only_off`: after an operation of a transaction was
    /// given up (`docs/design/data.md` 5.2).
    pub fn rollback_later(&mut self, query_only_off: bool) {
        self.put(move |worker| {
            // A rollback that fails leaves nothing to do: SQLite has rolled back
            let _ = worker.rollback();
            if query_only_off {
                let _ = worker.exec_sql("PRAGMA query_only = OFF");
            }
        });
    }

    /// Whether a transaction is open, after the operations put on the lane before.
    pub fn in_transaction(&mut self, ctx: &mut CallCtx<'_>) -> Waited {
        self.tick(ctx);
        let (seq, done) = self.job_to_end(|worker| Ok(worker.in_transaction()));
        self.drive(seq, async move {
            Ok(NativeResult {
                in_transaction: done.await?.unwrap_or(false),
                ..NativeResult::default()
            })
        })
    }

    pub fn close(&mut self, ctx: &mut CallCtx<'_>) -> Waited {
        self.tick(ctx);
        self.pending.clear();
        self.targets.clear();
        self.cursors.borrow_mut().clear();
        let worker = Arc::clone(&self.worker);
        let (seq, bridge) = self.ending();
        let done = self.lane.run(move || {
            let taken = worker
                .lock()
                .expect("a job on the lane does not panic")
                .take();
            let result = taken.map_or(Ok(()), Worker::close);
            finish(bridge.as_deref(), seq);
            result
        });
        self.drive(seq, async move { Ok(answer(done.await?.map(|()| NativeResult::default()))) })
    }

    /// Whether the lane has taken out the database after a commit (`ssInMemory`).
    pub fn has_image(&self) -> bool {
        self.images.lock().expect("a job on the lane does not panic").is_some()
    }

    /// The database the lane took out after the last commit (`ssInMemory`; empty when none),
    /// which the Pascal side writes back.
    pub fn take_image(&mut self) -> Vec<u8> {
        self.images
            .lock()
            .expect("a job on the lane does not panic")
            .take()
            .unwrap_or_default()
    }

    fn with_cursor<T>(&self, id: i64, f: impl FnOnce(&Cursor) -> T) -> Result<T, PasError> {
        self.cursors
            .borrow()
            .get(&id)
            .map(f)
            .ok_or_else(|| PasError::invalid_operation("the statement has no rows"))
    }

    pub fn column_count(&self, id: i64) -> Result<i32, PasError> {
        self.with_cursor(id, |cursor| cursor.columns.len() as i32)
    }

    pub fn column_name(&self, id: i64, index: i32) -> Result<String, PasError> {
        self.with_cursor(id, |cursor| {
            usize::try_from(index)
                .ok()
                .and_then(|index| cursor.columns.get(index).cloned())
        })?
        .ok_or_else(|| PasError::invalid_operation("no such column"))
    }

    pub fn row_count(&self, id: i64) -> Result<i32, PasError> {
        self.with_cursor(id, |cursor| cursor.batch.rows as i32)
    }

    pub fn done(&self, id: i64) -> Result<bool, PasError> {
        self.with_cursor(id, |cursor| cursor.batch.done)
    }

    pub fn value<T>(&self, id: i64, row: i32, column: i32, f: impl FnOnce(&SqlValue) -> T) -> Result<T, PasError> {
        self.with_cursor(id, |cursor| {
            let columns = cursor.columns.len();
            let row = usize::try_from(row).ok().filter(|&row| row < cursor.batch.rows)?;
            let column = usize::try_from(column).ok().filter(|&column| column < columns)?;
            cursor.batch.values.get(row * columns + column).map(f)
        })?
        .ok_or_else(|| PasError::invalid_operation("no such value"))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Nobody answers the requests of puy-fs any more: they fail
        if let Some(fs) = &self.fs {
            fs.bridge.close();
        }
        // A connection the program did not close closes on its lane, after the jobs before
        let worker = Arc::clone(&self.worker);
        drop(self.lane.run(move || {
            drop(
                worker
                    .lock()
                    .expect("a job on the lane does not panic")
                    .take(),
            );
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{is_memory, names_vfs, target};

    // W0029 names the start of the SQL: blanks made one space, cut after 60 characters.
    #[test]
    fn targets_of_long_operations() {
        for (idx, (sql, expected)) in [
            ("select 1", "select 1"),
            ("  select\n\t x\r\n  from t  ", "select x from t"),
            ("", ""),
            (&"a".repeat(60), &"a".repeat(60)),
            (&"a".repeat(61), &format!("{}...", "a".repeat(60))),
            (&"é".repeat(70), &format!("{}...", "é".repeat(60))),
            (&format!("{} b", "a".repeat(59)), &format!("{}...", "a".repeat(59))),
            (&format!("{} b", "a".repeat(58)), &format!("{} b", "a".repeat(58))),
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(target(sql), *expected, "{idx}");
        }
    }

    // The connection strings that name an in-memory database, which opens without a file
    // system, and some that name files.
    #[test]
    fn memory_databases() {
        for (idx, (path, memory)) in [
            (":memory:", true),
            ("file::memory:", true),
            ("file::memory:?cache=shared", true),
            ("file:x?mode=memory", true),
            ("file:x?cache=private&mode=memory", true),
            ("file:x?mode=rwc&mode=memory", true),
            ("file:x?mode=ro", false),
            ("file:x#mode=memory", false),
            // SQLite opens these as the file x: names and values are case-sensitive, the last
            // mode wins, and the URI ends at `#`
            ("file:x?MODE=MEMORY", false),
            ("file:x?mode=MEMORY", false),
            ("file:x?mode=memory&mode=rwc", false),
            ("file:x#?mode=memory", false),
            ("file:x?#mode=memory", false),
            // Not decoded, so taken as a file (SQLite would open memory)
            ("file:x?mod%65=memory", false),
            (":memory", false),
            ("app.db", false),
            ("", false),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(is_memory(path), memory, "{idx}: {path}");
        }
    }

    // The connection strings that name a VFS, which Connect refuses; read as is_memory reads a
    // URI.
    #[test]
    fn uris_naming_a_vfs() {
        for (idx, (path, named)) in [
            ("file:app.db?vfs=unix", true),
            ("file:app.db?mode=ro&vfs=unix-none", true),
            ("file:app.db?vfs", true),
            ("file:app.db?vfs=", true),
            ("file:app.db?VFS=unix", false),
            ("file:app.db#?vfs=unix", false),
            ("file:app.db?x=1#&vfs=unix", false),
            ("file:app.db?myvfs=unix", false),
            // SQLite decodes the names before it compares them
            ("file:app.db?v%66s=unix", true),
            ("file:app.db?%76%46%53=unix", false),
            ("file:app.db?%76%66%73=unix", true),
            ("file:app.db?v%6=unix", false),
            ("file:app.db?v%zzs=unix", false),
            ("app.db?vfs=unix", false),
            (":memory:", false),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(names_vfs(path), named, "{idx}: {path}");
        }
    }
}
