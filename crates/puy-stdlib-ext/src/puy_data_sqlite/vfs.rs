//! The VFSes of the connections (`docs/design/data.md` 7): each connection registers one of its
//! own, which SQLite reaches every file and the time through.
//!
//! - `puy-os` is the OS's VFS of SQLite with the time of the isolate's clock layer: the files
//!   are SQLite's own (locks, WAL, mmap).
//! - `puy-fs` sends each operation on a file to the isolate (the `IFileSystem` of the program,
//!   or the host's file system through `TFileSystem.Host`) and waits on the connection's lane
//!   for the answer (7.2): the lane posts a request on the [`Bridge`], the isolate's side, which
//!   waits for its operation on another lane of its own, takes the request, the Pascal side
//!   calls the `IFileSystem`, and the answer goes back on the bridge. Locks do nothing (one
//!   connection holds the database, `locking_mode = EXCLUSIVE`), and the files SQLite opens
//!   without a name (temporary ones) are kept in memory here.
//!
//! The time (`xCurrentTimeInt64`, SQLite's `'now'`) is the wall clock of the isolate's clock
//! layer (`docs/spec/stdlib/Puy.Testing/README.md` 6.1), which the isolate's side stores in the
//! [`Context`] at each operation; without a clock it is an error, and `datetime('now')` is
//! `NULL`. Randomness and sleeping are the OS's VFS's.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::ffi;

use super::enabled::{Failure, Interrupt};

/// The codes of an [`Answer`] (`docs/design/data.md` 7.2).
pub const ANSWER_OK: i32 = 0;
pub const ANSWER_FAILED: i32 = 1;
pub const ANSWER_NOT_FOUND: i32 = 2;

/// SQLite's result code of `answer`: `failed` for a failure, `not_found` for a missing file.
fn result_code(answer: Option<&Answer>, failed: c_int, not_found: c_int) -> c_int {
    match answer.map(|answer| answer.code) {
        Some(ANSWER_OK) => ffi::SQLITE_OK,
        Some(ANSWER_NOT_FOUND) => not_found,
        _ => failed,
    }
}

/// What [`Context::set_clock`] stores when the host has no clock.
const NO_CLOCK: i64 = i64::MIN;

/// The Julian day of the UNIX epoch in milliseconds (`xCurrentTimeInt64` counts from noon in
/// Greenwich on November 24, 4714 B.C.).
const UNIX_EPOCH_JULIAN_MS: i64 = 210_866_760_000_000;

/// How long the lane waits for an answer before it looks again whether its operation was given
/// up.
const ANSWER_SLICE: Duration = Duration::from_millis(10);

/// The longest path of `puy-fs`.
const MAX_PATH: c_int = 1024;

/// The sector size `puy-fs` gives SQLite.
const SECTOR_SIZE: c_int = 4096;

/// What the VFS of a connection reads: the time, the operation that runs (to give up a wait
/// for the isolate), and the bridge of `puy-fs`.
pub struct Context {
    clock: AtomicI64,
    interrupt: Arc<Interrupt>,
    bridge: Option<Arc<Bridge>>,
}

impl Context {
    /// The context of `puy-os` (the files of the OS).
    pub fn os(interrupt: Arc<Interrupt>) -> Arc<Context> {
        Arc::new(Context {
            clock: AtomicI64::new(NO_CLOCK),
            interrupt,
            bridge: None,
        })
    }

    /// The context of `puy-fs`, whose files go through `bridge`.
    pub fn fs(interrupt: Arc<Interrupt>, bridge: Arc<Bridge>) -> Arc<Context> {
        Arc::new(Context {
            clock: AtomicI64::new(NO_CLOCK),
            interrupt,
            bridge: Some(bridge),
        })
    }

    /// The interrupt of the connection's operations.
    pub fn interrupt(&self) -> Arc<Interrupt> {
        Arc::clone(&self.interrupt)
    }

    /// Whether the files go to the isolate (`puy-fs`).
    pub fn is_fs(&self) -> bool {
        self.bridge.is_some()
    }

    /// Stores the wall clock of the isolate in UNIX nanoseconds (`None`: the host has none).
    pub fn set_clock(&self, nanos: Option<i64>) {
        self.clock.store(nanos.unwrap_or(NO_CLOCK), Ordering::Relaxed);
    }

    /// The time in milliseconds of the Julian day count, as `xCurrentTimeInt64` gives it.
    fn julian_ms(&self) -> Option<i64> {
        let nanos = self.clock.load(Ordering::Relaxed);
        if nanos == NO_CLOCK {
            return None;
        }
        nanos.div_euclid(1_000_000).checked_add(UNIX_EPOCH_JULIAN_MS)
    }
}

/// A request of `puy-fs` to the isolate: an operation of `IFileSystem` / `IFileHandle`. The
/// numbers are the kinds the Pascal side reads (`TSqliteNativeResult.Request`).
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// `OpenFile`: the file is named `file` from then on. `flags` are SQLite's open flags.
    Open { file: i64, path: String, flags: i32 },
    Read { file: i64, offset: i64, count: i64 },
    Write { file: i64, offset: i64, data: Vec<u8> },
    Truncate { file: i64, size: i64 },
    Sync { file: i64 },
    Size { file: i64 },
    Close { file: i64 },
    Delete { path: String },
    /// Whether the file `path` exists.
    Access { path: String },
}

impl Request {
    /// The kind, as `TSqliteNativeResult.Request` numbers it (0 is no request).
    pub fn kind(&self) -> i32 {
        match self {
            Request::Open { .. } => 1,
            Request::Read { .. } => 2,
            Request::Write { .. } => 3,
            Request::Truncate { .. } => 4,
            Request::Sync { .. } => 5,
            Request::Size { .. } => 6,
            Request::Close { .. } => 7,
            Request::Delete { .. } => 8,
            Request::Access { .. } => 9,
        }
    }
}

/// The isolate's answer to a [`Request`]: `code` [`ANSWER_OK`], [`ANSWER_FAILED`] or
/// [`ANSWER_NOT_FOUND`] (an `EInOutError` with `ekNotFound`), a number (a size, whether a file
/// exists) and the bytes read. Each method of the VFS makes the code SQLite's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answer {
    pub code: i32,
    pub value: i64,
    pub data: Vec<u8>,
}

#[derive(Default)]
struct BridgeState {
    /// The number of the last request.
    last: u64,
    /// The request the lane waits on, until the isolate takes it.
    pending: Option<(u64, Request)>,
    /// The answer to the request the lane waits on.
    answer: Option<(u64, Answer)>,
    /// The last job the isolate waits for that has ended on the lane.
    finished: u64,
    /// The isolate's side is gone: nobody answers.
    closed: bool,
}

/// Where the lane of a `puy-fs` connection and the isolate meet: one request at a time (the
/// lane is one thread), and the end of each job the isolate waits for.
#[derive(Default)]
pub struct Bridge {
    state: Mutex<BridgeState>,
    cond: Condvar,
}

impl Bridge {
    fn lock(&self) -> MutexGuard<'_, BridgeState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// On the lane: posts `request` and waits for its answer. `None` when the isolate's side is
    /// gone or the running operation was given up (before or while it waits).
    fn ask(&self, request: Request, interrupt: &Interrupt) -> Option<Answer> {
        let mut state = self.lock();
        if state.closed || interrupt.is_interrupted() {
            return None;
        }
        state.last += 1;
        let id = state.last;
        state.pending = Some((id, request));
        state.answer = None;
        self.cond.notify_all();
        loop {
            if state.answer.as_ref().is_some_and(|(answered, _)| *answered == id) {
                return state.answer.take().map(|(_, answer)| answer);
            }
            if state.closed || interrupt.is_interrupted() {
                if state.pending.as_ref().is_some_and(|(posted, _)| *posted == id) {
                    state.pending = None;
                }
                return None;
            }
            state = self
                .cond
                .wait_timeout(state, ANSWER_SLICE)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// On the waiter's lane: waits until a request is posted or the job `seq` has ended.
    pub fn wait_event(&self, seq: u64) {
        let mut state = self.lock();
        while state.pending.is_none() && state.finished < seq && !state.closed {
            state = self.cond.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Whether the job `seq` has ended (or nobody is left to post a request).
    pub fn has_finished(&self, seq: u64) -> bool {
        let state = self.lock();
        state.finished >= seq || state.closed
    }

    /// Takes the request posted, if any.
    pub fn take_request(&self) -> Option<(u64, Request)> {
        self.lock().pending.take()
    }

    /// Answers the request `id`.
    pub fn answer(&self, id: u64, answer: Answer) {
        self.lock().answer = Some((id, answer));
        self.cond.notify_all();
    }

    /// On the lane: the job `seq` the isolate waits for has ended.
    pub fn finish(&self, seq: u64) {
        let mut state = self.lock();
        state.finished = state.finished.max(seq);
        self.cond.notify_all();
    }

    /// The isolate's side is gone: the requests waiting and the later ones fail.
    pub fn close(&self) {
        self.lock().closed = true;
        self.cond.notify_all();
    }
}

/// A VFS registered for one connection, unregistered when dropped (after the connection is
/// closed). SQLite gives the methods the address of `base`, the first field.
#[repr(C)]
struct PuyVfs {
    base: ffi::sqlite3_vfs,
    context: Arc<Context>,
    /// The OS's VFS, for randomness and sleeping (and every file of `puy-os`).
    os: *mut ffi::sqlite3_vfs,
    _name: CString,
    /// The number of the next file of `puy-fs`.
    next_file: AtomicU64,
}

/// The VFS a connection is opened with (`Worker` keeps it until after the connection closes).
pub struct Registered(Box<PuyVfs>);

// SAFETY: the VFS is registered and unregistered on the lane's thread, and SQLite calls it only
// from the connection's calls there; the raw pointers point to SQLite's static VFS and to the
// box itself.
unsafe impl Send for Registered {}

/// The number of the next VFS, for its name.
static NEXT_VFS: AtomicU64 = AtomicU64::new(1);

impl Registered {
    /// Registers the VFS of a connection: `puy-fs` when `context` has a bridge, else `puy-os`.
    pub fn new(context: Arc<Context>) -> Result<Registered, Failure> {
        // SAFETY: finds the default VFS (initializing SQLite); the VFS of the OS is static.
        let os = unsafe { ffi::sqlite3_vfs_find(ptr::null()) };
        if os.is_null() {
            return Err(Failure::new(ffi::SQLITE_ERROR, "SQLite has no VFS of the OS"));
        }
        let fs = context.bridge.is_some();
        let number = NEXT_VFS.fetch_add(1, Ordering::Relaxed);
        let name = CString::new(format!("{}-{number}", if fs { "puy-fs" } else { "puy-os" }))
            .expect("the name has no NUL");
        // SAFETY: `os` is a valid VFS; the copy keeps every field of it (its methods read
        // `pAppData` and the sizes) but the name, the link and the time.
        let mut base = unsafe { ptr::read(os) };
        base.pNext = ptr::null_mut();
        base.zName = name.as_ptr();
        base.xCurrentTime = Some(current_time);
        if base.iVersion < 2 {
            base.iVersion = 2;
        }
        base.xCurrentTimeInt64 = Some(current_time_int64);
        if fs {
            base.iVersion = 2;
            base.szOsFile = c_int::try_from(size_of::<FsFile>()).expect("a small struct");
            base.mxPathname = MAX_PATH;
            base.pAppData = ptr::null_mut();
            base.xOpen = Some(fs_open);
            base.xDelete = Some(fs_delete);
            base.xAccess = Some(fs_access);
            base.xFullPathname = Some(fs_full_pathname);
            base.xDlOpen = None;
            base.xDlError = None;
            base.xDlSym = None;
            base.xDlClose = None;
            base.xRandomness = Some(fs_randomness);
            base.xSleep = Some(fs_sleep);
            base.xGetLastError = Some(fs_get_last_error);
        }
        let mut vfs = Box::new(PuyVfs {
            base,
            context,
            os,
            _name: name,
            next_file: AtomicU64::new(1),
        });
        // SAFETY: the VFS lives in the box until it is unregistered in `drop`.
        let rc = unsafe { ffi::sqlite3_vfs_register(&raw mut vfs.base, 0) };
        if rc != ffi::SQLITE_OK {
            return Err(Failure::new(rc, "cannot register the VFS"));
        }
        Ok(Registered(vfs))
    }

    /// The name to open the connection with.
    pub fn name(&self) -> &str {
        self.0._name.to_str().expect("an ASCII name")
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        // SAFETY: registered in `new`; the connection that used it is closed.
        unsafe { ffi::sqlite3_vfs_unregister(&raw mut self.0.base) };
    }
}

/// The VFS of a method.
///
/// # Safety
/// `vfs` is the `base` of a [`PuyVfs`] that is registered.
unsafe fn puy<'a>(vfs: *mut ffi::sqlite3_vfs) -> &'a PuyVfs {
    // SAFETY: `base` is the first field of the `repr(C)` struct.
    unsafe { &*vfs.cast::<PuyVfs>() }
}

unsafe extern "C" fn current_time_int64(vfs: *mut ffi::sqlite3_vfs, out: *mut ffi::sqlite3_int64) -> c_int {
    // SAFETY: SQLite calls the method of a registered VFS with a valid out-pointer.
    let vfs = unsafe { puy(vfs) };
    match vfs.context.julian_ms() {
        Some(ms) => {
            // SAFETY: as above.
            unsafe { *out = ms };
            ffi::SQLITE_OK
        }
        None => ffi::SQLITE_ERROR,
    }
}

unsafe extern "C" fn current_time(vfs: *mut ffi::sqlite3_vfs, out: *mut f64) -> c_int {
    // SAFETY: as in `current_time_int64`.
    let vfs = unsafe { puy(vfs) };
    match vfs.context.julian_ms() {
        Some(ms) => {
            // SAFETY: as above.
            unsafe { *out = ms as f64 / 86_400_000.0 };
            ffi::SQLITE_OK
        }
        None => ffi::SQLITE_ERROR,
    }
}

/// A file of `puy-fs`: one the isolate opened (by its number), or one in memory.
#[repr(C)]
struct FsFile {
    base: ffi::sqlite3_file,
    vfs: *const PuyVfs,
    /// The number the isolate knows the file by; 0 for a file in memory.
    file: i64,
    memory: Vec<u8>,
}

static FS_METHODS: ffi::sqlite3_io_methods = ffi::sqlite3_io_methods {
    iVersion: 1,
    xClose: Some(fs_close),
    xRead: Some(fs_read),
    xWrite: Some(fs_write),
    xTruncate: Some(fs_truncate),
    xSync: Some(fs_sync),
    xFileSize: Some(fs_file_size),
    xLock: Some(fs_lock),
    xUnlock: Some(fs_lock),
    xCheckReservedLock: Some(fs_check_reserved_lock),
    xFileControl: Some(fs_file_control),
    xSectorSize: Some(fs_sector_size),
    xDeviceCharacteristics: Some(fs_device_characteristics),
    xShmMap: None,
    xShmLock: None,
    xShmBarrier: None,
    xShmUnmap: None,
    xFetch: None,
    xUnfetch: None,
};

impl PuyVfs {
    /// Sends `request` to the isolate and waits for its answer (`None`: nobody answers).
    fn ask(&self, request: Request) -> Option<Answer> {
        let bridge = self.context.bridge.as_ref()?;
        bridge.ask(request, &self.context.interrupt)
    }
}

/// The text of a name SQLite gives, or `None` when it is not UTF-8.
///
/// # Safety
/// `name` is a NUL-terminated text.
unsafe fn text(name: *const c_char) -> Option<String> {
    // SAFETY: as the caller says.
    unsafe { CStr::from_ptr(name) }.to_str().ok().map(str::to_owned)
}

unsafe extern "C" fn fs_open(
    vfs: *mut ffi::sqlite3_vfs,
    name: ffi::sqlite3_filename,
    file: *mut ffi::sqlite3_file,
    flags: c_int,
    out_flags: *mut c_int,
) -> c_int {
    // SAFETY: SQLite calls a registered VFS with `szOsFile` bytes at `file`.
    let puy = unsafe { puy(vfs) };
    let file = file.cast::<FsFile>();
    // SAFETY: as above; `pMethods` stays NULL until the file is open, so that SQLite does not
    // close a file that failed to open.
    unsafe { (*file).base.pMethods = ptr::null() };
    let number = if name.is_null() {
        0
    } else {
        // SAFETY: a NUL-terminated name.
        let Some(path) = (unsafe { text(name) }) else {
            return ffi::SQLITE_CANTOPEN;
        };
        let number = puy.next_file.fetch_add(1, Ordering::Relaxed) as i64;
        let answer = puy.ask(Request::Open {
            file: number,
            path,
            flags,
        });
        let rc = result_code(answer.as_ref(), ffi::SQLITE_IOERR, ffi::SQLITE_CANTOPEN);
        if rc != ffi::SQLITE_OK {
            return rc;
        }
        number
    };
    // SAFETY: `file` has room for an `FsFile`; its Rust fields are written once here and
    // dropped in `fs_close`.
    unsafe {
        ptr::write(
            file,
            FsFile {
                base: ffi::sqlite3_file {
                    pMethods: &raw const FS_METHODS,
                },
                vfs: ptr::from_ref(puy),
                file: number,
                memory: Vec::new(),
            },
        );
        if !out_flags.is_null() {
            *out_flags = flags;
        }
    }
    ffi::SQLITE_OK
}

unsafe extern "C" fn fs_delete(vfs: *mut ffi::sqlite3_vfs, name: *const c_char, _sync_dir: c_int) -> c_int {
    // SAFETY: SQLite calls a registered VFS with a NUL-terminated name.
    let (puy, path) = unsafe { (puy(vfs), text(name)) };
    let Some(path) = path else {
        return ffi::SQLITE_IOERR_DELETE;
    };
    let answer = puy.ask(Request::Delete { path });
    result_code(answer.as_ref(), ffi::SQLITE_IOERR_DELETE, ffi::SQLITE_IOERR_DELETE_NOENT)
}

unsafe extern "C" fn fs_access(
    vfs: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    _flags: c_int,
    out: *mut c_int,
) -> c_int {
    // SAFETY: as in `fs_delete`; `out` is valid.
    let (puy, path) = unsafe { (puy(vfs), text(name)) };
    let Some(path) = path else {
        // SAFETY: as above.
        unsafe { *out = 0 };
        return ffi::SQLITE_OK;
    };
    match puy.ask(Request::Access { path }) {
        Some(answer) if answer.code == ANSWER_OK => {
            // SAFETY: as above.
            unsafe { *out = c_int::from(answer.value != 0) };
            ffi::SQLITE_OK
        }
        _ => ffi::SQLITE_IOERR_ACCESS,
    }
}

unsafe extern "C" fn fs_full_pathname(
    _vfs: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    size: c_int,
    out: *mut c_char,
) -> c_int {
    // The name as it is: the file system resolves relative names itself, and `Canonicalize`
    // fails for a file that does not exist yet
    // SAFETY: `name` is NUL-terminated and `out` holds `size` bytes.
    unsafe {
        let len = CStr::from_ptr(name).to_bytes().len();
        if len + 1 > usize::try_from(size).unwrap_or(0) {
            return ffi::SQLITE_CANTOPEN;
        }
        ptr::copy_nonoverlapping(name, out, len + 1);
    }
    ffi::SQLITE_OK
}

unsafe extern "C" fn fs_randomness(vfs: *mut ffi::sqlite3_vfs, size: c_int, out: *mut c_char) -> c_int {
    // SAFETY: the OS's VFS has the method.
    unsafe {
        let os = puy(vfs).os;
        match (*os).xRandomness {
            Some(f) => f(os, size, out),
            None => 0,
        }
    }
}

unsafe extern "C" fn fs_sleep(vfs: *mut ffi::sqlite3_vfs, micros: c_int) -> c_int {
    // SAFETY: as in `fs_randomness`.
    unsafe {
        let os = puy(vfs).os;
        match (*os).xSleep {
            Some(f) => f(os, micros),
            None => 0,
        }
    }
}

unsafe extern "C" fn fs_get_last_error(_vfs: *mut ffi::sqlite3_vfs, _size: c_int, _out: *mut c_char) -> c_int {
    0
}

/// The file of a method and its VFS.
///
/// # Safety
/// `file` was opened by `fs_open`.
unsafe fn fs_file<'a>(file: *mut ffi::sqlite3_file) -> (&'a mut FsFile, &'a PuyVfs) {
    // SAFETY: as the caller says; the VFS outlives its files.
    unsafe {
        let file = &mut *file.cast::<FsFile>();
        let vfs = &*file.vfs;
        (file, vfs)
    }
}

unsafe extern "C" fn fs_close(file: *mut ffi::sqlite3_file) -> c_int {
    // SAFETY: SQLite closes a file opened by `fs_open` once.
    let (handle, vfs) = unsafe { fs_file(file) };
    let number = handle.file;
    // SAFETY: as above; the Rust fields are dropped once, here.
    unsafe { ptr::drop_in_place(file.cast::<FsFile>()) };
    if number == 0 {
        return ffi::SQLITE_OK;
    }
    // A file whose isolate is gone is let go of with it
    match vfs.ask(Request::Close { file: number }) {
        Some(answer) => result_code(Some(&answer), ffi::SQLITE_IOERR_CLOSE, ffi::SQLITE_IOERR_CLOSE),
        None => ffi::SQLITE_OK,
    }
}

unsafe extern "C" fn fs_read(file: *mut ffi::sqlite3_file, buf: *mut c_void, amount: c_int, offset: ffi::sqlite3_int64) -> c_int {
    // SAFETY: SQLite calls the methods of an open file with `amount` bytes at `buf`.
    let (handle, vfs) = unsafe { fs_file(file) };
    let amount = usize::try_from(amount).unwrap_or(0);
    // SAFETY: as above.
    let out = unsafe { std::slice::from_raw_parts_mut(buf.cast::<u8>(), amount) };
    let read = if handle.file == 0 {
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(handle.memory.len());
        let end = start.saturating_add(amount).min(handle.memory.len());
        out[..end - start].copy_from_slice(&handle.memory[start..end]);
        end - start
    } else {
        let answer = vfs.ask(Request::Read {
            file: handle.file,
            offset,
            count: amount as i64,
        });
        let rc = result_code(answer.as_ref(), ffi::SQLITE_IOERR_READ, ffi::SQLITE_IOERR_READ);
        let Some(answer) = answer.filter(|_| rc == ffi::SQLITE_OK) else {
            return rc;
        };
        let read = answer.data.len().min(amount);
        out[..read].copy_from_slice(&answer.data[..read]);
        read
    };
    if read < amount {
        // SQLite asks a short read to fill the rest with zeros
        out[read..].fill(0);
        return ffi::SQLITE_IOERR_SHORT_READ;
    }
    ffi::SQLITE_OK
}

unsafe extern "C" fn fs_write(file: *mut ffi::sqlite3_file, buf: *const c_void, amount: c_int, offset: ffi::sqlite3_int64) -> c_int {
    // SAFETY: as in `fs_read`.
    let (handle, vfs) = unsafe { fs_file(file) };
    let amount = usize::try_from(amount).unwrap_or(0);
    // SAFETY: as above.
    let data = unsafe { std::slice::from_raw_parts(buf.cast::<u8>(), amount) };
    if handle.file == 0 {
        let Ok(start) = usize::try_from(offset) else {
            return ffi::SQLITE_IOERR_WRITE;
        };
        let Some(end) = start.checked_add(amount) else {
            return ffi::SQLITE_IOERR_WRITE;
        };
        if handle.memory.len() < end {
            handle.memory.resize(end, 0);
        }
        handle.memory[start..end].copy_from_slice(data);
        return ffi::SQLITE_OK;
    }
    let answer = vfs.ask(Request::Write {
        file: handle.file,
        offset,
        data: data.to_vec(),
    });
    result_code(answer.as_ref(), ffi::SQLITE_IOERR_WRITE, ffi::SQLITE_IOERR_WRITE)
}

unsafe extern "C" fn fs_truncate(file: *mut ffi::sqlite3_file, size: ffi::sqlite3_int64) -> c_int {
    // SAFETY: as in `fs_read`.
    let (handle, vfs) = unsafe { fs_file(file) };
    if handle.file == 0 {
        handle.memory.truncate(usize::try_from(size).unwrap_or(0));
        return ffi::SQLITE_OK;
    }
    let answer = vfs.ask(Request::Truncate {
        file: handle.file,
        size,
    });
    result_code(answer.as_ref(), ffi::SQLITE_IOERR_TRUNCATE, ffi::SQLITE_IOERR_TRUNCATE)
}

unsafe extern "C" fn fs_sync(file: *mut ffi::sqlite3_file, _flags: c_int) -> c_int {
    // SAFETY: as in `fs_read`.
    let (handle, vfs) = unsafe { fs_file(file) };
    if handle.file == 0 {
        return ffi::SQLITE_OK;
    }
    let answer = vfs.ask(Request::Sync { file: handle.file });
    result_code(answer.as_ref(), ffi::SQLITE_IOERR_FSYNC, ffi::SQLITE_IOERR_FSYNC)
}

unsafe extern "C" fn fs_file_size(file: *mut ffi::sqlite3_file, out: *mut ffi::sqlite3_int64) -> c_int {
    // SAFETY: as in `fs_read`; `out` is valid.
    let (handle, vfs) = unsafe { fs_file(file) };
    let size = if handle.file == 0 {
        handle.memory.len() as i64
    } else {
        match vfs.ask(Request::Size { file: handle.file }) {
            Some(answer) if answer.code == ANSWER_OK => answer.value,
            _ => return ffi::SQLITE_IOERR_FSTAT,
        }
    };
    // SAFETY: as above.
    unsafe { *out = size };
    ffi::SQLITE_OK
}

/// Locks do nothing: one connection holds the database (`locking_mode = EXCLUSIVE`).
unsafe extern "C" fn fs_lock(_file: *mut ffi::sqlite3_file, _level: c_int) -> c_int {
    ffi::SQLITE_OK
}

unsafe extern "C" fn fs_check_reserved_lock(_file: *mut ffi::sqlite3_file, out: *mut c_int) -> c_int {
    // SAFETY: `out` is valid.
    unsafe { *out = 0 };
    ffi::SQLITE_OK
}

unsafe extern "C" fn fs_file_control(_file: *mut ffi::sqlite3_file, _op: c_int, _arg: *mut c_void) -> c_int {
    ffi::SQLITE_NOTFOUND
}

unsafe extern "C" fn fs_sector_size(_file: *mut ffi::sqlite3_file) -> c_int {
    SECTOR_SIZE
}

unsafe extern "C" fn fs_device_characteristics(_file: *mut ffi::sqlite3_file) -> c_int {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    // The time of the context in SQLite's count: the UNIX epoch is the Julian day 2440587.5.
    #[test]
    fn julian_milliseconds_of_the_clock() {
        let context = Context::os(Arc::default());
        assert_eq!(context.julian_ms(), None, "no clock");
        for (idx, (nanos, ms)) in [
            (0, 210_866_760_000_000),
            (1_500_000, 210_866_760_000_001),
            (-1, 210_866_759_999_999),
            (1_764_633_600_000_000_000, 212_631_393_600_000),
        ]
        .into_iter()
        .enumerate()
        {
            context.set_clock(Some(nanos));
            assert_eq!(context.julian_ms(), Some(ms), "{idx}");
        }
        context.set_clock(None);
        assert_eq!(context.julian_ms(), None, "the clock gone");
    }

    // A request posted on the lane waits for its answer; a request whose operation was given
    // up, or whose isolate is gone, fails instead of waiting.
    #[test]
    fn bridge_answers_and_gives_up() {
        let bridge = Arc::new(Bridge::default());
        let interrupt = Arc::new(Interrupt::default());
        let lane = {
            let (bridge, interrupt) = (Arc::clone(&bridge), Arc::clone(&interrupt));
            std::thread::spawn(move || bridge.ask(Request::Size { file: 3 }, &interrupt))
        };
        bridge.wait_event(1);
        let (id, request) = bridge.take_request().expect("a request is posted");
        assert_eq!(request, Request::Size { file: 3 });
        bridge.answer(id, Answer {
            code: 0,
            value: 42,
            data: Vec::new(),
        });
        let answer = lane.join().expect("the lane ends");
        assert_eq!(answer.map(|a| a.value), Some(42));

        assert!(interrupt.begin(1));
        let lane = {
            let (bridge, interrupt) = (Arc::clone(&bridge), Arc::clone(&interrupt));
            std::thread::spawn(move || bridge.ask(Request::Sync { file: 3 }, &interrupt))
        };
        bridge.wait_event(1);
        interrupt.cancel(1);
        assert_eq!(lane.join().expect("the lane ends"), None, "given up");
        assert_eq!(bridge.take_request(), None, "the request is withdrawn");
        assert_eq!(bridge.ask(Request::Sync { file: 3 }, &interrupt), None, "not posted");
        interrupt.end();

        assert!(!bridge.has_finished(2));
        bridge.finish(2);
        bridge.wait_event(2);
        assert!(bridge.has_finished(2), "the job has ended");
        assert!(!bridge.has_finished(3), "a later job has not");

        bridge.close();
        assert!(bridge.has_finished(3), "nobody is left");
        assert_eq!(bridge.ask(Request::Sync { file: 3 }, &interrupt), None, "closed");
        bridge.wait_event(9);
    }
}
