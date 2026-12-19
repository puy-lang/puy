//! The SQLite side of `Puy.Data.Sqlite.Native` (`docs/design/data.md` 5.1, 6.5): one connection
//! and its prepared statements, kept on the connection's lane (its own thread) and used only
//! there. The isolate's side (`super::native::Connection`) sends each operation that needs an
//! answer as one job and keeps what the job gave back (the columns and the rows of a batch).
//!
//! The statements stay prepared between jobs (`Puy.Data` caches them by their SQL), and a query's
//! rows are read a batch per job while other statements of the same connection run in between,
//! so a statement cannot borrow the connection the way `rusqlite::Statement` does: they are
//! the raw handles of the C library, finalized before the connection closes.

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{self, NonNull};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rusqlite::serialize::OwnedData;
use rusqlite::{Connection, FileControl, MAIN_DB, OpenFlags, ffi};

use super::vfs::{Context, Registered};

/// A value of a column or a parameter: the storage classes of SQLite.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    Null,
    Integer(i64),
    Float(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqlValue {
    /// The kind as `TDbValueKind` numbers it.
    pub fn kind(&self) -> i32 {
        match self {
            SqlValue::Null => 0,
            SqlValue::Integer(_) => 1,
            SqlValue::Float(_) => 2,
            SqlValue::Text(_) => 3,
            SqlValue::Blob(_) => 4,
        }
    }
}

/// A placeholder: by its index (from 1), or by its name without the prefix (`:`, `@`, `$`).
#[derive(Debug, Clone)]
pub enum Param {
    Index(i32),
    Name(String),
}

/// An error of SQLite (or of this driver, with a code of SQLite's) for the Pascal side to raise.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub extended_code: i32,
    pub message: String,
}

impl Failure {
    pub fn new(extended_code: i32, message: impl Into<String>) -> Self {
        Self {
            extended_code,
            message: message.into(),
        }
    }

    fn from_rusqlite(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(e, message) => Failure::new(
                e.extended_code.get(),
                message.unwrap_or_else(|| e.to_string()),
            ),
            other => Failure::new(ffi::SQLITE_ERROR, other.to_string()),
        }
    }
}

/// The SQLite VM instructions between two looks at [`Interrupt`] while a statement runs.
const PROGRESS_STEPS: c_int = 1000;

/// The longest the busy handler sleeps before it looks at [`Interrupt`] again.
const BUSY_SLICE: Duration = Duration::from_millis(10);

/// Which operation of a connection runs on its lane and which ones the isolate gave up
/// (`docs/design/data.md` 5.2), shared by the two sides. Operations are numbered from 1 by the
/// isolate's side; 0 is none. Only the operations given up stop: the progress and the busy
/// handlers end what runs when it was given up, and an operation given up before it starts is
/// not run. Other statements of the connection (a query whose rows are half read) are not
/// touched, as `sqlite3_interrupt` would.
///
/// Giving up an operation gives up every operation with a smaller number: the isolate numbers an
/// operation only after the one before has answered or was given up (one task waits for one
/// operation of a connection at a time), so the earlier ones are done or given up already, and
/// a second operation given up while the first still runs keeps the first stopped.
#[derive(Debug, Default)]
pub struct Interrupt {
    running: AtomicU64,
    canceled: AtomicU64,
}

impl Interrupt {
    /// The operation `op` starts on the lane: `false` when it was given up already.
    pub fn begin(&self, op: u64) -> bool {
        // Stored before the look, so that a cancel between the two is seen by the handlers
        self.running.store(op, Ordering::SeqCst);
        if op <= self.canceled.load(Ordering::SeqCst) {
            self.running.store(0, Ordering::SeqCst);
            return false;
        }
        true
    }

    /// The operation that began has ended.
    pub fn end(&self) {
        self.running.store(0, Ordering::SeqCst);
    }

    /// The isolate gave up the operation `op` and those before it (from the isolate's thread).
    pub fn cancel(&self, op: u64) {
        self.canceled.fetch_max(op, Ordering::SeqCst);
    }

    /// Whether the operation that runs was given up.
    pub fn is_interrupted(&self) -> bool {
        let running = self.running.load(Ordering::SeqCst);
        running != 0 && running <= self.canceled.load(Ordering::SeqCst)
    }
}

/// What the progress and the busy handlers of a connection read: kept boxed by the worker, at
/// an address that does not move, until the connection is closed.
struct Handlers {
    interrupt: Arc<Interrupt>,
    busy_timeout: Duration,
    /// When the busy handler began to wait for the current lock (`None` before its first wait;
    /// the clock is read only when it waits, as the browser's target has no `Instant`).
    busy_since: Cell<Option<Instant>>,
    /// A transaction that wrote has committed since the database was last taken out
    /// (`ssInMemory`; set by the commit hook).
    committed: Cell<bool>,
}

/// The progress handler: a nonzero answer ends the statement with `SQLITE_INTERRUPT`.
unsafe extern "C" fn on_progress(data: *mut c_void) -> c_int {
    // SAFETY: `data` is the worker's boxed `Handlers`, which outlives the connection.
    let handlers = unsafe { &*data.cast::<Handlers>() };
    c_int::from(handlers.interrupt.is_interrupted())
}

/// The busy handler: waits for another connection's lock up to the busy timeout, in short
/// sleeps, and gives up at once when the operation is given up (SQLite's own `busy_timeout`
/// sleeps up to 100 ms and does not look at an interrupt). The browser's target has one thread,
/// which cannot sleep, and no other connection to wait for (`ssInMemory` only): it gives up.
unsafe extern "C" fn on_busy(data: *mut c_void, count: c_int) -> c_int {
    if cfg!(all(target_arch = "wasm32", target_os = "unknown")) {
        return 0;
    }
    // SAFETY: as in `on_progress`; the handler runs only on the lane's thread.
    let handlers = unsafe { &*data.cast::<Handlers>() };
    if count == 0 {
        handlers.busy_since.set(Some(Instant::now()));
    }
    if handlers.interrupt.is_interrupted() {
        return 0;
    }
    let waited = handlers.busy_since.get().map_or(Duration::ZERO, |since| since.elapsed());
    let Some(left) = handlers.busy_timeout.checked_sub(waited).filter(|left| !left.is_zero()) else {
        return 0;
    };
    // 1, 2, 4, 8 ms and then 10 ms between the tries, as long as the timeout leaves
    let delay = Duration::from_millis(1 << count.clamp(0, 3)).min(BUSY_SLICE);
    std::thread::sleep(delay.min(left));
    c_int::from(!handlers.interrupt.is_interrupted())
}

/// The commit hook of a database in memory (`ssInMemory`): marks that a transaction that wrote
/// commits, so that the database is taken out for the Pascal side to write back
/// (`docs/spec/stdlib/Puy.Data.Sqlite/README.md` 1.2). SQLite calls it only for a transaction
/// that wrote, and before the commit is done; a commit that fails after it leaves the database
/// as it was, which is written back all the same (no harm).
unsafe extern "C" fn on_commit(data: *mut c_void) -> c_int {
    // SAFETY: as in `on_progress`; the hook runs only on the lane's thread.
    let handlers = unsafe { &*data.cast::<Handlers>() };
    handlers.committed.set(true);
    0
}

/// Where the lane leaves the database taken out after a commit (`ssInMemory`) for the isolate's
/// side to take: the newest one replaces one not yet taken.
pub type Images = Arc<Mutex<Option<Vec<u8>>>>;

/// A database read whole into memory and written back at each commit (`ssInMemory`;
/// `docs/spec/stdlib/Puy.Data.Sqlite/README.md` 1.2).
#[derive(Debug, Clone)]
pub struct InMemory {
    /// The bytes of the file (empty: a new database).
    pub image: Vec<u8>,
    /// The most bytes the database may grow to (`TSqliteOptions.InMemoryLimit`).
    pub limit: i64,
    /// Where a commit leaves the database taken out.
    pub images: Images,
}

/// What the connection is opened with (`TSqliteOptions`).
#[derive(Debug, Clone)]
pub struct OpenOptions {
    pub read_only: bool,
    pub create: bool,
    pub busy_timeout: Duration,
    pub foreign_keys: bool,
    /// The journal mode to set, or `None` to keep the database's.
    pub journal_mode: Option<String>,
    /// The most rows of a batch (at least 1).
    pub fetch_rows: usize,
    /// The bytes of texts and blobs that end a batch (at least 1).
    pub fetch_bytes: usize,
    /// The database is read into memory and written back by the Pascal side (`ssInMemory`).
    pub in_memory: Option<InMemory>,
}

/// A batch of rows: the values row after row, and whether the statement has no more rows.
#[derive(Debug, Default)]
pub struct Batch {
    pub values: Vec<SqlValue>,
    pub rows: usize,
    pub done: bool,
}

/// A prepared statement; `None` for SQL with no statement in it (only blanks or comments).
struct Statement {
    raw: Option<NonNull<ffi::sqlite3_stmt>>,
    /// Stepped and not yet reset: a query whose rows were not all read.
    active: bool,
}

// SAFETY: a statement is used only on the lane's thread, under the worker's lock, and is
// finalized before its connection closes (`Worker` drops `statements` before `connection`).
unsafe impl Send for Statement {}

impl Drop for Statement {
    fn drop(&mut self) {
        if let Some(raw) = self.raw {
            // SAFETY: the handle came from sqlite3_prepare_v3 and is finalized only here.
            unsafe { ffi::sqlite3_finalize(raw.as_ptr()) };
        }
    }
}

/// One open connection and its statements, living on the lane.
pub struct Worker {
    // Declared before `connection`, so that the statements are finalized first
    statements: HashMap<i64, Statement>,
    connection: Connection,
    // Declared after `connection`: the handlers read it through a pointer until the connection
    // is closed
    handlers: Box<Handlers>,
    fetch_rows: usize,
    fetch_bytes: usize,
    /// Where a commit leaves the database taken out (`ssInMemory`), else `None`.
    images: Option<Images>,
    // Declared last: unregistered after the connection is closed
    _vfs: Registered,
}

impl Worker {
    /// Opens the database at `path` (a file name, `:memory:`, or a `file:` URI) and applies the
    /// options (`docs/design/data.md` 6.5), with a VFS of its own that reads `context` (7).
    /// The context's interrupt stops its statements (5.2).
    pub fn open(path: &str, options: &OpenOptions, context: Arc<Context>) -> Result<Worker, Failure> {
        let interrupt = context.interrupt();
        let fs = context.is_fs();
        let vfs = Registered::new(context)?;
        let mut flags = OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        // A database in memory opens as `:memory:` on the connection's VFS (which gives the
        // time), and its main database is then replaced by the bytes read
        let path = if options.in_memory.is_some() { ":memory:" } else { path };
        if options.in_memory.is_some() {
            flags |= OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
        } else if options.read_only {
            flags |= OpenFlags::SQLITE_OPEN_READ_ONLY;
        } else {
            flags |= OpenFlags::SQLITE_OPEN_READ_WRITE;
            if options.create {
                flags |= OpenFlags::SQLITE_OPEN_CREATE;
            }
        }
        // rusqlite adds the path to the message; the Pascal side names the database itself
        let connection = Connection::open_with_flags_and_vfs(path, flags, vfs.name()).map_err(|error| {
            let code = error.sqlite_error().map_or(ffi::SQLITE_ERROR, |e| e.extended_code.get());
            Failure::new(code, describe(code))
        })?;
        let handlers = Box::new(Handlers {
            interrupt,
            busy_timeout: options.busy_timeout,
            busy_since: Cell::new(None),
            committed: Cell::new(false),
        });
        let data = ptr::from_ref::<Handlers>(&handlers).cast_mut().cast::<c_void>();
        // SAFETY: the connection is open; `data` points to the boxed handlers, which the worker
        // keeps until after the connection is closed (and the open connection is dropped
        // before them below if a pragma fails).
        unsafe {
            let db = connection.handle();
            ffi::sqlite3_busy_handler(db, Some(on_busy), data);
            ffi::sqlite3_progress_handler(db, PROGRESS_STEPS, Some(on_progress), data);
        }
        let mut worker = Worker {
            statements: HashMap::new(),
            connection,
            handlers,
            fetch_rows: options.fetch_rows.max(1),
            fetch_bytes: options.fetch_bytes.max(1),
            images: None,
            _vfs: vfs,
        };
        if let Some(in_memory) = &options.in_memory {
            worker.load(in_memory, options.read_only)?;
        }
        if fs {
            // One connection holds a database of puy-fs: its locks do nothing, and it has no
            // shared memory for WAL (docs/design/data.md 7.2)
            worker
                .connection
                .execute_batch("PRAGMA locking_mode = EXCLUSIVE; PRAGMA temp_store = MEMORY")
                .map_err(Failure::from_rusqlite)?;
        }
        worker.configure(options)?;
        Ok(worker)
    }

    /// Replaces the main database of the connection just opened with the bytes read
    /// (`ssInMemory`), bounds its size, and marks its commits.
    fn load(&mut self, in_memory: &InMemory, read_only: bool) -> Result<(), Failure> {
        let image = &in_memory.image;
        if is_wal(image) {
            return Err(Failure::new(
                ffi::SQLITE_CANTOPEN,
                "the database is in WAL mode, which ssInMemory cannot read; open it with ssDirect \
                 and set another journal mode first",
            ));
        }
        // SQLite frees the buffer when the connection closes (or when deserializing fails); it
        // has at least one byte, as sqlite3_malloc64(0) gives none
        let len = image.len();
        let size = u64::try_from(len.max(1)).expect("a length fits in 64 bits");
        // SAFETY: a plain allocation of SQLite's, checked below.
        let raw = unsafe { ffi::sqlite3_malloc64(size) }.cast::<u8>();
        let raw = NonNull::new(raw).ok_or_else(|| Failure::new(ffi::SQLITE_NOMEM, describe(ffi::SQLITE_NOMEM)))?;
        // SAFETY: the buffer holds at least `len` bytes and does not overlap `image`; it is
        // handed to SQLite as `len` bytes of a database, which SQLite may grow (resizeable).
        let data = unsafe {
            ptr::copy_nonoverlapping(image.as_ptr(), raw.as_ptr(), len);
            OwnedData::from_raw_nonnull(raw, len)
        };
        self.connection
            .deserialize(MAIN_DB, data, read_only)
            .map_err(Failure::from_rusqlite)?;
        // The size was checked before reading, so the limit is not below it (SQLite would raise
        // it to the size silently)
        let mut limit = in_memory.limit;
        self.connection
            .file_control(Some(MAIN_DB), FileControl::SizeLimit(&mut limit))
            .map_err(Failure::from_rusqlite)?;
        let data = ptr::from_ref::<Handlers>(&self.handlers).cast_mut().cast::<c_void>();
        // SAFETY: as for the busy and progress handlers in `open`.
        unsafe { ffi::sqlite3_commit_hook(self.db(), Some(on_commit), data) };
        // The temporary tables and sorts stay in memory too, off the OS's files
        self.connection
            .execute_batch("PRAGMA temp_store = MEMORY")
            .map_err(Failure::from_rusqlite)?;
        self.images = Some(Arc::clone(&in_memory.images));
        Ok(())
    }

    /// After a job on the lane: a database in memory that a transaction committed to is taken
    /// out for the isolate's side to write back. A database that cannot be taken out (no
    /// memory) is tried again after the next job.
    pub fn settle(&mut self) {
        let Some(images) = &self.images else {
            return;
        };
        if !self.handlers.committed.replace(false) {
            return;
        }
        match self.connection.serialize(MAIN_DB) {
            Ok(data) => {
                *images.lock().expect("a job on the lane does not panic") = Some(data.to_vec());
            }
            Err(_) => self.handlers.committed.set(true),
        }
    }

    /// Applies the options to the connection just opened.
    fn configure(&mut self, options: &OpenOptions) -> Result<(), Failure> {
        let connection = &self.connection;
        let foreign_keys = if options.foreign_keys { "ON" } else { "OFF" };
        connection
            .execute_batch(&format!("PRAGMA foreign_keys = {foreign_keys}"))
            .map_err(Failure::from_rusqlite)?;
        // Reads the header, so that a file that is not a database fails here rather than at the
        // first statement
        connection
            .query_row("PRAGMA schema_version", [], |_| Ok(()))
            .map_err(Failure::from_rusqlite)?;
        if let Some(mode) = &options.journal_mode {
            connection
                .query_row(&format!("PRAGMA journal_mode = {mode}"), [], |_| Ok(()))
                .map_err(Failure::from_rusqlite)?;
        }
        Ok(())
    }

    fn db(&self) -> *mut ffi::sqlite3 {
        // SAFETY: the handle is only passed to the C library on this thread while the
        // connection lives.
        unsafe { self.connection.handle() }
    }

    /// The error SQLite recorded for the call that returned `rc`.
    fn failure(&self, rc: c_int) -> Failure {
        let db = self.db();
        // SAFETY: `db` is open; sqlite3_errmsg returns a NUL-terminated UTF-8 text owned by
        // the connection, copied before the next call.
        let (extended, message) = unsafe {
            let extended = ffi::sqlite3_extended_errcode(db);
            let text = ffi::sqlite3_errmsg(db);
            let message = if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            };
            (extended, message)
        };
        // The extended code of the connection belongs to the last failed call; a code that
        // does not agree (a statement's code after a reset) is taken as it is
        if extended & 0xff == rc & 0xff {
            Failure::new(extended, message)
        } else {
            Failure::new(rc, message)
        }
    }

    /// Prepares `sql` as the statement `id` and returns the number of its placeholders.
    pub fn prepare(&mut self, id: i64, sql: &str) -> Result<i32, Failure> {
        let db = self.db();
        let len = c_int::try_from(sql.len())
            .map_err(|_| Failure::new(ffi::SQLITE_TOOBIG, "the SQL is too long"))?;
        let mut raw = ptr::null_mut();
        let mut tail: *const c_char = ptr::null();
        // SAFETY: `sql` outlives the call, and `len` is its length in bytes; the out-pointers
        // are valid.
        let rc = unsafe {
            ffi::sqlite3_prepare_v3(
                db,
                sql.as_ptr().cast(),
                len,
                ffi::SQLITE_PREPARE_PERSISTENT,
                &mut raw,
                &mut tail,
            )
        };
        if rc != ffi::SQLITE_OK {
            return Err(self.failure(rc));
        }
        let statement = Statement {
            raw: NonNull::new(raw),
            active: false,
        };
        // SAFETY: on success `tail` points into `sql` (at its end at most).
        let used = unsafe { tail.offset_from(sql.as_ptr().cast()) };
        let rest = usize::try_from(used).map_or("", |used| &sql[used.min(sql.len())..]);
        if self.holds_statement(rest) {
            return Err(Failure::new(
                ffi::SQLITE_ERROR,
                "the SQL holds more than one statement",
            ));
        }
        let count = match statement.raw {
            // SAFETY: a valid statement handle.
            Some(raw) => unsafe { ffi::sqlite3_bind_parameter_count(raw.as_ptr()) },
            None => 0,
        };
        self.statements.insert(id, statement);
        Ok(count)
    }

    /// Whether `rest` (what follows the first statement) holds another statement rather than
    /// only blanks and comments.
    fn holds_statement(&self, rest: &str) -> bool {
        if rest.trim().is_empty() {
            return false;
        }
        let Ok(len) = c_int::try_from(rest.len()) else {
            return true;
        };
        let mut raw = ptr::null_mut();
        // SAFETY: as in `prepare`.
        let rc = unsafe {
            ffi::sqlite3_prepare_v3(
                self.db(),
                rest.as_ptr().cast(),
                len,
                0,
                &mut raw,
                ptr::null_mut(),
            )
        };
        if !raw.is_null() {
            // SAFETY: the handle was just prepared and is not used again.
            unsafe { ffi::sqlite3_finalize(raw) };
            return true;
        }
        rc != ffi::SQLITE_OK
    }

    fn statement(&mut self, id: i64) -> Result<&mut Statement, Failure> {
        self.statements
            .get_mut(&id)
            .ok_or_else(|| Failure::new(ffi::SQLITE_MISUSE, "the statement is closed"))
    }

    /// Binds `params` to the statement `id` (after forgetting the bindings of the last run).
    fn bind(&mut self, id: i64, params: Vec<(Param, SqlValue)>) -> Result<(), Failure> {
        let statement = self.statement(id)?;
        let Some(raw) = statement.raw else {
            return match params.first() {
                None => Ok(()),
                Some(_) => Err(Failure::new(
                    ffi::SQLITE_RANGE,
                    "the statement has no placeholders",
                )),
            };
        };
        let raw = raw.as_ptr();
        if statement.active {
            // SAFETY: a valid statement handle.
            unsafe { ffi::sqlite3_reset(raw) };
            statement.active = false;
        }
        // SAFETY: a valid statement handle.
        unsafe { ffi::sqlite3_clear_bindings(raw) };
        for (param, value) in params {
            let index = match &param {
                Param::Index(index) => *index,
                Param::Name(name) => parameter_index(raw, name).ok_or_else(|| {
                    Failure::new(
                        ffi::SQLITE_RANGE,
                        format!("the statement has no placeholder named '{name}'"),
                    )
                })?,
            };
            // SAFETY: a valid statement handle; SQLITE_TRANSIENT makes SQLite copy the bytes
            // before the call returns.
            let rc = unsafe {
                match &value {
                    SqlValue::Null => ffi::sqlite3_bind_null(raw, index),
                    SqlValue::Integer(v) => ffi::sqlite3_bind_int64(raw, index, *v),
                    SqlValue::Float(v) => ffi::sqlite3_bind_double(raw, index, *v),
                    SqlValue::Text(v) => ffi::sqlite3_bind_text64(
                        raw,
                        index,
                        v.as_ptr().cast(),
                        v.len() as u64,
                        ffi::SQLITE_TRANSIENT(),
                        ffi::SQLITE_UTF8 as u8,
                    ),
                    SqlValue::Blob(v) if v.is_empty() => ffi::sqlite3_bind_zeroblob(raw, index, 0),
                    SqlValue::Blob(v) => ffi::sqlite3_bind_blob64(
                        raw,
                        index,
                        v.as_ptr().cast(),
                        v.len() as u64,
                        ffi::SQLITE_TRANSIENT(),
                    ),
                }
            };
            if rc != ffi::SQLITE_OK {
                if rc == ffi::SQLITE_RANGE {
                    let message = match param {
                        Param::Index(index) => {
                            format!("the statement has no placeholder ?{index}")
                        }
                        Param::Name(name) => {
                            format!("the statement has no placeholder named '{name}'")
                        }
                    };
                    return Err(Failure::new(rc, message));
                }
                return Err(self.failure(rc));
            }
        }
        Ok(())
    }

    /// Steps the statement once; `Ok(true)` for a row.
    fn step(&mut self, id: i64) -> Result<bool, Failure> {
        let statement = self.statement(id)?;
        let Some(raw) = statement.raw else {
            return Ok(false);
        };
        let raw = raw.as_ptr();
        // SAFETY: a valid statement handle.
        let rc = unsafe { ffi::sqlite3_step(raw) };
        match rc {
            ffi::SQLITE_ROW => {
                statement.active = true;
                Ok(true)
            }
            ffi::SQLITE_DONE => {
                // SAFETY: a valid statement handle.
                unsafe { ffi::sqlite3_reset(raw) };
                statement.active = false;
                Ok(false)
            }
            rc => {
                let failure = self.failure(rc);
                // SAFETY: a valid statement handle.
                unsafe { ffi::sqlite3_reset(raw) };
                self.statement(id)?.active = false;
                Err(failure)
            }
        }
    }

    /// Runs the statement `id` to its end with `params`: the rows it changed (0 when it changed
    /// none, whatever SQLite's count of the last change says) and the rowid of the last insert
    /// of the connection.
    pub fn execute(&mut self, id: i64, params: Vec<(Param, SqlValue)>) -> Result<(i64, i64), Failure> {
        self.bind(id, params)?;
        let db = self.db();
        // SAFETY: `db` is open.
        let before = unsafe { ffi::sqlite3_total_changes64(db) };
        while self.step(id)? {}
        // SAFETY: `db` is open.
        let (total, changes, last) = unsafe {
            (
                ffi::sqlite3_total_changes64(db),
                ffi::sqlite3_changes64(db),
                ffi::sqlite3_last_insert_rowid(db),
            )
        };
        Ok((if total == before { 0 } else { changes }, last))
    }

    /// Starts the statement `id` with `params`: the names of its columns and the first batch.
    pub fn query(
        &mut self,
        id: i64,
        params: Vec<(Param, SqlValue)>,
    ) -> Result<(Vec<String>, Batch), Failure> {
        self.bind(id, params)?;
        let columns = match self.statement(id)?.raw {
            Some(raw) => column_names(raw.as_ptr()),
            None => Vec::new(),
        };
        let batch = self.fetch(id)?;
        Ok((columns, batch))
    }

    /// The next batch of rows of the statement `id` (`fetch_rows` rows or `fetch_bytes` bytes).
    pub fn fetch(&mut self, id: i64) -> Result<Batch, Failure> {
        let mut batch = Batch::default();
        let mut bytes = 0;
        while batch.rows < self.fetch_rows && bytes < self.fetch_bytes {
            if !self.step(id)? {
                batch.done = true;
                break;
            }
            let raw = self
                .statement(id)?
                .raw
                .expect("only a statement with a handle gives rows")
                .as_ptr();
            // SAFETY: a valid statement handle on a row.
            let count = unsafe { ffi::sqlite3_column_count(raw) };
            for column in 0..count {
                let value = column_value(raw, column);
                bytes += match &value {
                    SqlValue::Text(text) => text.len(),
                    SqlValue::Blob(blob) => blob.len(),
                    _ => 8,
                };
                batch.values.push(value);
            }
            batch.rows += 1;
        }
        Ok(batch)
    }

    /// Ends a query of the statement `id` whose rows were not all read, so that it holds no
    /// lock. Nothing for a statement already reset.
    pub fn reset(&mut self, id: i64) {
        if let Some(statement) = self.statements.get_mut(&id)
            && statement.active
        {
            if let Some(raw) = statement.raw {
                // SAFETY: a valid statement handle.
                unsafe { ffi::sqlite3_reset(raw.as_ptr()) };
            }
            statement.active = false;
        }
    }

    /// Finalizes the statement `id`.
    pub fn finalize(&mut self, id: i64) {
        self.statements.remove(&id);
    }

    /// Runs SQL that gives no rows to read (`BEGIN`, `COMMIT`, a `PRAGMA`).
    pub fn exec_sql(&mut self, sql: &str) -> Result<(), Failure> {
        self.connection
            .execute_batch(sql)
            .map_err(Failure::from_rusqlite)
    }

    /// Rolls back the transaction, if one is open (SQLite rolls back some failures by itself).
    pub fn rollback(&mut self) -> Result<(), Failure> {
        if self.connection.is_autocommit() {
            return Ok(());
        }
        self.exec_sql("ROLLBACK")
    }

    /// Whether a transaction is open.
    pub fn in_transaction(&self) -> bool {
        !self.connection.is_autocommit()
    }

    /// Finalizes the statements and closes the connection.
    pub fn close(mut self) -> Result<(), Failure> {
        self.statements.clear();
        // Finalizing a statement may commit (a query of an automatic transaction not read to
        // its end)
        self.settle();
        self.connection
            .close()
            .map_err(|(_, error)| Failure::from_rusqlite(error))
    }
}

/// Whether `image` is a database whose header says WAL (the file format versions at bytes 18
/// and 19 are 2), which a database in memory cannot read.
fn is_wal(image: &[u8]) -> bool {
    image.len() >= 100 && image.starts_with(b"SQLite format 3\0") && (image[18] == 2 || image[19] == 2)
}

/// SQLite's description of a result code.
fn describe(code: c_int) -> String {
    // SAFETY: sqlite3_errstr returns a static NUL-terminated text for any code.
    unsafe { CStr::from_ptr(ffi::sqlite3_errstr(code)) }
        .to_string_lossy()
        .into_owned()
}

/// The index of the placeholder `name` written with any of SQLite's prefixes, or `None`.
fn parameter_index(raw: *mut ffi::sqlite3_stmt, name: &str) -> Option<c_int> {
    [':', '@', '$'].iter().find_map(|prefix| {
        let name = CString::new(format!("{prefix}{name}")).ok()?;
        // SAFETY: a valid statement handle and a NUL-terminated name.
        let index = unsafe { ffi::sqlite3_bind_parameter_index(raw, name.as_ptr()) };
        (index > 0).then_some(index)
    })
}

fn column_names(raw: *mut ffi::sqlite3_stmt) -> Vec<String> {
    // SAFETY: a valid statement handle; the names are NUL-terminated UTF-8 owned by the
    // statement, copied at once.
    unsafe {
        (0..ffi::sqlite3_column_count(raw))
            .map(|i| {
                let name = ffi::sqlite3_column_name(raw, i);
                if name.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(name).to_string_lossy().into_owned()
                }
            })
            .collect()
    }
}

fn column_value(raw: *mut ffi::sqlite3_stmt, column: c_int) -> SqlValue {
    // SAFETY: a valid statement handle on a row and a column in range; the text and the blob
    // are copied before the next call on the statement. The length is read after the pointer,
    // as SQLite asks.
    unsafe {
        match ffi::sqlite3_column_type(raw, column) {
            ffi::SQLITE_INTEGER => SqlValue::Integer(ffi::sqlite3_column_int64(raw, column)),
            ffi::SQLITE_FLOAT => SqlValue::Float(ffi::sqlite3_column_double(raw, column)),
            ffi::SQLITE_TEXT => {
                let text = ffi::sqlite3_column_text(raw, column);
                let len = ffi::sqlite3_column_bytes(raw, column) as usize;
                if text.is_null() || len == 0 {
                    SqlValue::Text(String::new())
                } else {
                    let bytes = std::slice::from_raw_parts(text, len);
                    SqlValue::Text(String::from_utf8_lossy(bytes).into_owned())
                }
            }
            ffi::SQLITE_BLOB => {
                let blob = ffi::sqlite3_column_blob(raw, column);
                let len = ffi::sqlite3_column_bytes(raw, column) as usize;
                if blob.is_null() || len == 0 {
                    SqlValue::Blob(Vec::new())
                } else {
                    SqlValue::Blob(std::slice::from_raw_parts(blob.cast::<u8>(), len).to_vec())
                }
            }
            _ => SqlValue::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The defaults of TSqliteOptions.FetchRows and FetchBytes
    const BATCH_ROWS: usize = 256;
    const BATCH_BYTES: usize = 64 * 1024;

    fn memory() -> Worker {
        memory_fetching(BATCH_ROWS, BATCH_BYTES)
    }

    fn options(fetch_rows: usize, fetch_bytes: usize) -> OpenOptions {
        OpenOptions {
            read_only: false,
            create: true,
            busy_timeout: Duration::from_secs(5),
            foreign_keys: true,
            journal_mode: None,
            fetch_rows,
            fetch_bytes,
            in_memory: None,
        }
    }

    fn memory_fetching(fetch_rows: usize, fetch_bytes: usize) -> Worker {
        Worker::open(":memory:", &options(fetch_rows, fetch_bytes), Context::os(Arc::default()))
            .expect("an in-memory database opens")
    }

    // A query that never ends.
    const ENDLESS: &str =
        "with recursive c(x) as (select 1 union all select x + 1 from c) select count(*) from c";

    // Runs `f` on another thread as the operation 1 of `interrupt`, cancels that operation after
    // a while, and gives back what `f` gave.
    fn canceled_while_running<T: Send + 'static>(
        interrupt: &Arc<Interrupt>,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let shared = Arc::clone(interrupt);
        let run = std::thread::spawn(move || {
            assert!(shared.begin(1), "not canceled before it began");
            let result = f();
            shared.end();
            result
        });
        std::thread::sleep(Duration::from_millis(50));
        interrupt.cancel(1);
        run.join().expect("the operation does not panic")
    }

    fn sizes(worker: &mut Worker, sql: &str) -> Vec<(usize, bool)> {
        worker.prepare(1, sql).expect("the SQL is valid");
        let (_, first) = worker.query(1, Vec::new()).expect("the query runs");
        let mut sizes = vec![(first.rows, first.done)];
        while !sizes.last().expect("one batch at least").1 {
            let batch = worker.fetch(1).expect("the rows are read");
            sizes.push((batch.rows, batch.done));
        }
        sizes
    }

    // A batch holds at most BATCH_ROWS rows; the batch after the last row says it is the end.
    #[test]
    fn batches_stop_at_the_row_limit() {
        let mut worker = memory();
        let sql = "with recursive c(x) as (select 1 union all select x + 1 from c where x < 600) \
                   select x from c";
        assert_eq!(sizes(&mut worker, sql), [(256, false), (256, false), (88, true)]);
    }

    // A batch ends once its texts reach BATCH_BYTES, after the row that crossed the limit.
    #[test]
    fn batches_stop_at_the_byte_limit() {
        let mut worker = memory();
        let sql = "with recursive c(x) as (select 1 union all select x + 1 from c where x < 5) \
                   select printf('%.*c', 30000, 'a') from c";
        assert_eq!(sizes(&mut worker, sql), [(3, false), (2, true)]);
    }

    // The limits of a batch come from the options of the connection.
    #[test]
    fn batches_follow_the_options() {
        let rows = "with recursive c(x) as (select 1 union all select x + 1 from c where x < 10) \
                    select x from c";
        assert_eq!(sizes(&mut memory_fetching(4, BATCH_BYTES), rows), [(4, false), (4, false), (2, true)]);
        let texts = "with recursive c(x) as (select 1 union all select x + 1 from c where x < 5) \
                     select printf('%.*c', 1000, 'a') from c";
        assert_eq!(sizes(&mut memory_fetching(BATCH_ROWS, 2000), texts), [(2, false), (2, false), (1, true)]);
    }

    // A name binds the placeholder written with any of SQLite's prefixes; a name the statement
    // does not have is an error of the range.
    #[test]
    fn names_bind_every_prefix() {
        let mut worker = memory();
        assert_eq!(worker.prepare(1, "select :a, @b, $c").expect("valid"), 3);
        let params = ["a", "b", "c"]
            .iter()
            .zip(1..)
            .map(|(name, v)| (Param::Name(name.to_string()), SqlValue::Integer(v)))
            .collect();
        let (_, batch) = worker.query(1, params).expect("the query runs");
        assert_eq!(batch.values, [1, 2, 3].map(SqlValue::Integer));
        let missing = worker
            .query(1, vec![(Param::Name("d".into()), SqlValue::Null)])
            .expect_err("no placeholder d");
        assert_eq!(missing.extended_code, ffi::SQLITE_RANGE);
        assert_eq!(missing.message, "the statement has no placeholder named 'd'");
    }

    // SQL with a second statement is refused; blanks and comments after the first are not.
    #[test]
    fn second_statement_is_refused() {
        let mut worker = memory();
        for (idx, sql) in ["select 1;", "select 1; -- done", "select 1; /* done */ "]
            .iter()
            .enumerate()
        {
            assert!(worker.prepare(1, sql).is_ok(), "{idx}");
        }
        let error = worker.prepare(2, "select 1; select 2").expect_err("two statements");
        assert_eq!(error.message, "the SQL holds more than one statement");
        let error = worker.prepare(3, "select 1; selec 2").expect_err("a broken second");
        assert_eq!(error.message, "the SQL holds more than one statement");
    }

    // Execute counts only the rows the statement changed, not SQLite's count of the last change.
    #[test]
    fn execute_counts_only_its_changes() {
        let mut worker = memory();
        worker.exec_sql("create table t(x)").expect("valid");
        worker.prepare(1, "insert into t values (1), (2)").expect("valid");
        assert_eq!(worker.execute(1, Vec::new()), Ok((2, 2)));
        worker.prepare(2, "create table u(y)").expect("valid");
        assert_eq!(worker.execute(2, Vec::new()), Ok((0, 2)));
    }

    // Canceling the operation that runs stops its statement with SQLITE_INTERRUPT, and leaves a
    // query of the same connection whose rows are half read able to go on (sqlite3_interrupt
    // would stop it too).
    #[test]
    fn cancel_stops_only_the_running_operation() {
        let interrupt = Arc::new(Interrupt::default());
        let mut worker = Worker::open(":memory:", &options(2, BATCH_BYTES), Context::os(Arc::clone(&interrupt)))
            .expect("an in-memory database opens");
        let sql = "with recursive c(x) as (select 1 union all select x + 1 from c where x < 5) \
                   select x from c";
        worker.prepare(1, sql).expect("valid");
        let (_, first) = worker.query(1, Vec::new()).expect("the query runs");
        assert_eq!(first.values, [1, 2].map(SqlValue::Integer));
        worker.prepare(2, ENDLESS).expect("valid");
        let (mut worker, endless) = canceled_while_running(&interrupt, move || {
            let result = worker.execute(2, Vec::new());
            (worker, result)
        });
        let failure = endless.expect_err("the endless query is stopped");
        assert_eq!(failure.extended_code, ffi::SQLITE_INTERRUPT);
        let next = worker.fetch(1).expect("the other query goes on");
        assert_eq!(next.values, [3, 4].map(SqlValue::Integer));
        // A later operation is not stopped by the cancel of an earlier one
        worker.prepare(3, "select 1").expect("valid");
        assert!(interrupt.begin(2));
        assert_eq!(worker.execute(3, Vec::new()), Ok((0, 0)));
        interrupt.end();
    }

    // The busy handler waits for another connection's lock no longer than the busy timeout,
    // and gives up at once when the operation is canceled.
    #[test]
    fn busy_wait_ends_at_the_timeout_or_the_cancel() {
        let dir = std::env::temp_dir().join(format!("puy-sqlite-busy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary directory");
        let path = dir.join("busy.db");
        let path = path.to_str().expect("a UTF-8 path");
        let mut holder = Worker::open(path, &options(BATCH_ROWS, BATCH_BYTES), Context::os(Arc::default()))
            .expect("the file opens");
        holder.exec_sql("BEGIN IMMEDIATE").expect("the lock is taken");
        let short = OpenOptions {
            busy_timeout: Duration::from_millis(100),
            ..options(BATCH_ROWS, BATCH_BYTES)
        };
        let mut waiter = Worker::open(path, &short, Context::os(Arc::default())).expect("the file opens");
        let start = Instant::now();
        let busy = waiter.exec_sql("BEGIN IMMEDIATE").expect_err("the lock is held");
        let waited = start.elapsed();
        assert_eq!(busy.extended_code, ffi::SQLITE_BUSY);
        assert!(waited >= Duration::from_millis(100), "waited {waited:?}");
        assert!(waited < Duration::from_secs(3), "waited {waited:?}");
        // Closed before the directory is removed: Windows does not remove a file still open
        drop(waiter);

        let interrupt = Arc::new(Interrupt::default());
        let long = OpenOptions {
            busy_timeout: Duration::from_secs(60),
            ..options(BATCH_ROWS, BATCH_BYTES)
        };
        let mut waiter = Worker::open(path, &long, Context::os(Arc::clone(&interrupt))).expect("the file opens");
        let start = Instant::now();
        let busy = canceled_while_running(&interrupt, move || waiter.exec_sql("BEGIN IMMEDIATE"));
        let waited = start.elapsed();
        assert_eq!(busy.expect_err("the lock is held").extended_code, ffi::SQLITE_BUSY);
        assert!(waited < Duration::from_secs(10), "waited {waited:?}");
        holder.exec_sql("ROLLBACK").expect("the lock is given back");
        drop(holder);
        std::fs::remove_dir_all(&dir).expect("the temporary directory is removed");
    }

    // An operation canceled before it begins is not run, nor one before it; a later one runs.
    #[test]
    fn cancel_before_begin_skips_the_operation() {
        let interrupt = Interrupt::default();
        interrupt.cancel(3);
        assert!(!interrupt.begin(3), "the canceled operation does not run");
        assert!(!interrupt.is_interrupted(), "and nothing runs");
        assert!(!interrupt.begin(2), "nor one before it");
        assert!(interrupt.begin(4), "a later operation runs");
        assert!(!interrupt.is_interrupted());
        interrupt.end();
    }

    // A later operation given up while an earlier one given up still runs keeps the earlier one
    // stopped.
    #[test]
    fn later_cancel_keeps_the_running_one_stopped() {
        let interrupt = Interrupt::default();
        assert!(interrupt.begin(1));
        interrupt.cancel(1);
        interrupt.cancel(2);
        assert!(interrupt.is_interrupted());
        interrupt.cancel(1);
        assert!(interrupt.is_interrupted(), "an older cancel does not undo a newer one");
        interrupt.end();
    }

    // Rollback with no transaction open does nothing.
    #[test]
    fn rollback_without_a_transaction() {
        let mut worker = memory();
        assert_eq!(worker.rollback(), Ok(()));
    }
}
