//! The C ABI between the Puy runtime and a prebuilt extension, a shared library
//! (`docs/spec/c-abi.md`): the definitions of `include/puy_extension.h` as `repr(C)` types.
//!
//! The header is the source, and says what each declaration means; the names here are the same.
//! `tests/header.rs` checks that both have the same constants, sizes, offsets and types.
//!
//! This is trial version 0: the runtime loads an extension only when the revisions of the tables
//! are equal, and the ABI may change in any release before Puy 1.0.
//!
//! A pointer to a function that may come from an extension is an `Option`, since C code may leave it
//! NULL: the runtime checks it before use. Those the runtime gives are never NULL.

#![no_std]

pub mod wakers;

use core::ffi::c_void;
use core::marker::{PhantomData, PhantomPinned};

/// The name of the entry point a library exports ([`PuyEntry`]).
pub const PUY_ENTRY_NAME: &str = "puy_extension_v0";

// ---- Text and status ----

/// UTF-8 text.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyStr {
    pub data: *const u8,
    pub len: u64,
}

/// How a function ended: one of [`PUY_OK`] to [`PUY_REFUSED`].
pub type PuyStatus = i32;

pub const PUY_OK: PuyStatus = 0;
pub const PUY_PENDING: PuyStatus = 1;
pub const PUY_RAISE: PuyStatus = 2;
pub const PUY_RERAISE: PuyStatus = 3;
pub const PUY_HALT: PuyStatus = 4;
pub const PUY_FATAL: PuyStatus = 5;
pub const PUY_REFUSED: PuyStatus = 6;

// ---- Values ----

// The kinds of a `PuyValue`
pub const PUY_NOTHING: u32 = 0;
pub const PUY_NIL: u32 = 1;
pub const PUY_INT: u32 = 2;
pub const PUY_DOUBLE: u32 = 3;
pub const PUY_ASCII: u32 = 4;
pub const PUY_UTF16: u32 = 5;
pub const PUY_UTF8: u32 = 6;
pub const PUY_BYTES: u32 = 7;
pub const PUY_RECORD: u32 = 8;
pub const PUY_ARRAY: u32 = 9;
pub const PUY_OBJECT: u32 = 10;
pub const PUY_NEW_OBJECT: u32 = 11;
pub const PUY_REF: u32 = 12;
pub const PUY_INT32S: u32 = 13;
pub const PUY_UINT32S: u32 = 14;
pub const PUY_INT64S: u32 = 15;
pub const PUY_SINGLES: u32 = 16;
pub const PUY_DOUBLES: u32 = 17;

/// The number of a class in a [`PUY_NEW_OBJECT`] (`PUY_CLASS` in C): the class `class_index` of
/// the unit `unit_index` of the registration table.
pub const fn puy_class(unit_index: u32, class_index: u32) -> u64 {
    ((unit_index as u64) << 32) | class_index as u64
}

/// A value.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PuyValue {
    pub kind: u32,
    pub flags: u32,
    pub u: PuyValueData,
    pub aux: u64,
}

/// `PuyValue.u`: `kind` says which field is set.
#[repr(C)]
#[derive(Clone, Copy)]
pub union PuyValueData {
    pub i: i64,
    pub f: f64,
    pub text: *const u8,
    pub units: *const u16,
    pub bytes: *const u8,
    pub items: *const PuyValue,
    pub object: *mut c_void,
    pub r#ref: u64,
    pub int32s: *const i32,
    pub uint32s: *const u32,
    pub int64s: *const i64,
    pub singles: *const f32,
    pub doubles: *const f64,
}

// What a `PuyError` carries besides its class and message
pub const PUY_EXTRA_NONE: u32 = 0;
pub const PUY_EXTRA_CODE: u32 = 1;
pub const PUY_EXTRA_VALUE: u32 = 2;
pub const PUY_EXTRA_HOST: u32 = 3;

/// A new exception, by the name of its class.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyError {
    pub size: u32,
    pub extra: u32,
    pub class_name: PuyStr,
    pub message: PuyStr,
    pub value: PuyStr,
    pub code: i64,
    pub io_kind: i64,
}

/// What a result holds.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PuyOutcome {
    pub size: u32,
    pub reserved: u32,
    pub value: PuyValue,
    pub error: *const PuyError,
}

/// Where a function puts its outcome: the runtime's own type, only pointed at here.
#[repr(C)]
pub struct PuyResult {
    opaque: [u8; 0],
    // Not `Send`, `Sync` or `Unpin`: used behind a pointer, on the thread of its isolate
    marker: PhantomData<(*mut u8, PhantomPinned)>,
}

/// An isolate as one library sees it.
#[repr(C)]
#[derive(Debug)]
pub struct PuyIsolate {
    pub size: u32,
    pub reserved: u32,
    pub data: *mut c_void,
}

// ---- Waiting ----

/// The functions of a waker.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyWakerFunctions {
    pub size: u32,
    pub reserved: u32,
    pub clone: Option<unsafe extern "C" fn(data: *mut c_void) -> *mut c_void>,
    pub wake: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub drop: Option<unsafe extern "C" fn(data: *mut c_void)>,
}

/// Wakes the task that waits.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyWaker {
    pub data: *mut c_void,
    pub functions: *const PuyWakerFunctions,
}

/// The work a [`PUY_SUSPENDS`] function waits for.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyWait {
    pub size: u32,
    pub reserved: u32,
    pub state: *mut c_void,
    pub poll: Option<
        unsafe extern "C" fn(
            isolate: *mut PuyIsolate,
            state: *mut c_void,
            waker: *const PuyWaker,
            result: *mut PuyResult,
        ) -> PuyStatus,
    >,
    pub drop: Option<unsafe extern "C" fn(isolate: *mut PuyIsolate, state: *mut c_void)>,
    pub abandoned: Option<unsafe extern "C" fn(isolate: *mut PuyIsolate, state: *mut c_void)>,
}

// ---- The registration table ----

/// The body of a `native` routine.
pub type PuyFunction = unsafe extern "C" fn(
    isolate: *mut PuyIsolate,
    args: *const PuyValue,
    count: u32,
    result: *mut PuyResult,
) -> PuyStatus;

// `PuyFunctionDef.flags`
pub const PUY_CALLS_BACK: u32 = 1;
pub const PUY_SUSPENDS: u32 = 2;
pub const PUY_UNWATCHED: u32 = 4;

// `PuyFunctionDef.cancel`
pub const PUY_CANCEL_DROP: u32 = 0;
pub const PUY_CANCEL_DETACH: u32 = 1;
pub const PUY_CANCEL_COMPLETE: u32 = 2;

/// A `native` routine and its body.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyFunctionDef {
    pub name: PuyStr,
    pub call: Option<PuyFunction>,
    pub flags: u32,
    pub cancel: u32,
}

// `PuyClassDef.flags`
pub const PUY_NO_REENTRY: u32 = 1;

/// A class whose instances hold a pointer of the extension.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyClassDef {
    pub name: PuyStr,
    pub release: Option<unsafe extern "C" fn(isolate: *mut PuyIsolate, object: *mut c_void)>,
    pub flags: u32,
    pub reserved: u32,
}

/// A unit the library implements.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyUnit {
    pub name: PuyStr,
    pub source: PuyStr,
    pub fingerprint: u64,
    pub functions: *const PuyFunctionDef,
    pub classes: *const PuyClassDef,
    pub capabilities: *const PuyStr,
    pub function_count: u32,
    pub class_count: u32,
    pub capability_count: u32,
    pub reserved: u32,
}

/// A function table the library uses.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyTableUse {
    pub name: PuyStr,
    pub revision: u32,
    pub reserved: u32,
}

/// The registration table of a library.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyExtension {
    pub size: u32,
    pub table_size: u32,
    pub tables: *const PuyTableUse,
    pub table_count: u32,
    pub unit_count: u32,
    pub units: *const PuyUnit,
    pub unit_size: u32,
    pub function_size: u32,
    pub class_size: u32,
    pub reserved: u32,
    pub isolate_start: Option<unsafe extern "C" fn(isolate: *mut PuyIsolate) -> *mut c_void>,
    pub isolate_end: Option<unsafe extern "C" fn(isolate: *mut PuyIsolate)>,
}

// A registration table can be a `static`, as it is in C.
// SAFETY: these only hold pointers, which safe code cannot read through, and the table and what it
// points at do not change until the process ends (`docs/spec/c-abi.md` 3.1).
unsafe impl Sync for PuyStr {}
unsafe impl Sync for PuyFunctionDef {}
unsafe impl Sync for PuyClassDef {}
unsafe impl Sync for PuyUnit {}
unsafe impl Sync for PuyTableUse {}
unsafe impl Sync for PuyExtension {}

/// What the runtime gives the entry point.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyRuntime {
    pub size: u32,
    pub reserved: u32,
    pub table: unsafe extern "C" fn(
        runtime: *const PuyRuntime,
        name: *const PuyStr,
        revision: u32,
    ) -> *const c_void,
}

/// The type of the entry point ([`PUY_ENTRY_NAME`]).
pub type PuyEntry = unsafe extern "C" fn(runtime: *const PuyRuntime) -> *const PuyExtension;

// ---- The log ----

// The level of a record
pub const PUY_LOG_TRACE: u32 = 0;
pub const PUY_LOG_DEBUG: u32 = 1;
pub const PUY_LOG_INFO: u32 = 2;
pub const PUY_LOG_WARN: u32 = 3;
pub const PUY_LOG_ERROR: u32 = 4;

// `PuyLogField.kind`
pub const PUY_FIELD_NULL: u32 = 0;
pub const PUY_FIELD_BOOL: u32 = 1;
pub const PUY_FIELD_INT: u32 = 2;
pub const PUY_FIELD_UINT: u32 = 3;
pub const PUY_FIELD_DOUBLE: u32 = 4;
pub const PUY_FIELD_TEXT: u32 = 5;
pub const PUY_FIELD_GROUP: u32 = 6;

/// A typed value under a key.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PuyLogField {
    pub key: PuyStr,
    pub kind: u32,
    pub reserved: u32,
    pub u: PuyLogFieldData,
    pub len: u64,
}

/// `PuyLogField.u`: `kind` says which field is set.
#[repr(C)]
#[derive(Clone, Copy)]
pub union PuyLogFieldData {
    pub i: i64,
    pub n: u64,
    pub f: f64,
    pub text: *const u8,
    pub fields: *const PuyLogField,
}

/// A record of the log.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyLogRecord {
    pub size: u32,
    pub level: u32,
    pub logger: PuyStr,
    pub message: PuyStr,
    pub fields: *const PuyLogField,
    pub field_count: u32,
    pub reserved: u32,
}

// ---- The function table `core` ----

pub const PUY_CORE_NAME: &str = "core";
pub const PUY_CORE_REVISION: u32 = 3;

/// The function table [`PUY_CORE_NAME`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyCore {
    pub size: u32,
    pub revision: u32,
    pub mem_alloc: unsafe extern "C" fn(size: u64, align: u64) -> *mut c_void,
    pub mem_realloc: unsafe extern "C" fn(
        block: *mut c_void,
        old_size: u64,
        align: u64,
        new_size: u64,
    ) -> *mut c_void,
    pub mem_free: unsafe extern "C" fn(block: *mut c_void, size: u64, align: u64),
    pub mem_try_alloc: unsafe extern "C" fn(size: u64, align: u64) -> *mut c_void,
    pub mem_try_realloc: unsafe extern "C" fn(
        block: *mut c_void,
        old_size: u64,
        align: u64,
        new_size: u64,
    ) -> *mut c_void,
    pub retain: unsafe extern "C" fn(isolate: *mut PuyIsolate, r: u64) -> u64,
    pub release: unsafe extern "C" fn(isolate: *mut PuyIsolate, r: u64),
    pub ref_count: unsafe extern "C" fn(isolate: *mut PuyIsolate, r: u64) -> u32,
    pub call: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        callable: u64,
        args: *const PuyValue,
        count: u32,
        result: *mut PuyResult,
    ) -> PuyStatus,
    pub result_new: unsafe extern "C" fn(isolate: *mut PuyIsolate) -> *mut PuyResult,
    pub result_free: unsafe extern "C" fn(result: *mut PuyResult),
    pub result_read: unsafe extern "C" fn(result: *const PuyResult) -> *const PuyOutcome,
    pub result_value: unsafe extern "C" fn(result: *mut PuyResult, value: *const PuyValue),
    pub result_error: unsafe extern "C" fn(result: *mut PuyResult, error: *const PuyError),
    pub result_wait: unsafe extern "C" fn(result: *mut PuyResult, wait: *const PuyWait),
    pub result_buffer:
        unsafe extern "C" fn(result: *mut PuyResult, kind: u32, len: u64) -> *mut c_void,
    pub utf16_to_utf8:
        unsafe extern "C" fn(units: *const u16, count: u64, out: *mut u8, capacity: u64) -> u64,
    pub wall_clock: unsafe extern "C" fn(isolate: *mut PuyIsolate, nanos: *mut i64) -> u32,
    pub random_fill: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        buffer: *mut c_void,
        len: u64,
        result: *mut PuyResult,
    ) -> PuyStatus,
    pub env_get: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        name: *const PuyStr,
        result: *mut PuyResult,
    ) -> PuyStatus,
    pub env_set: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        name: *const PuyStr,
        value: *const PuyStr,
        result: *mut PuyResult,
    ) -> PuyStatus,
    pub env_list:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, result: *mut PuyResult) -> PuyStatus,
    pub log_enabled:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, level: u32, logger: *const PuyStr) -> u32,
    pub log: unsafe extern "C" fn(isolate: *mut PuyIsolate, record: *const PuyLogRecord),
    pub fatal: unsafe extern "C" fn(message: *const PuyStr) -> !,
}

// ---- The function table `task` ----

pub const PUY_TASK_NAME: &str = "task";
pub const PUY_TASK_REVISION: u32 = 1;

// The flags of `PuyTask.spawn`
pub const PUY_SPAWN_DETACHED: u32 = 1;

/// Work for another thread.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyJob {
    pub size: u32,
    pub reserved: u32,
    pub data: *mut c_void,
    pub run: Option<unsafe extern "C" fn(data: *mut c_void)>,
    pub drop: Option<unsafe extern "C" fn(data: *mut c_void)>,
}

/// A serial worker: the runtime's own type, only pointed at here.
#[repr(C)]
pub struct PuyLane {
    opaque: [u8; 0],
    // As that of `PuyResult`
    marker: PhantomData<(*mut u8, PhantomPinned)>,
}

/// The function table [`PUY_TASK_NAME`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyTask {
    pub size: u32,
    pub revision: u32,
    pub spawn: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        callable: u64,
        args: *const PuyValue,
        count: u32,
        flags: u32,
    ) -> *const PuyWait,
    pub set_wait_target: unsafe extern "C" fn(isolate: *mut PuyIsolate, target: *const PuyStr),
    pub offload:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, job: *const PuyJob) -> *const PuyWait,
    pub lane_new: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        lane: *mut *mut PuyLane,
        result: *mut PuyResult,
    ) -> PuyStatus,
    pub lane_run: unsafe extern "C" fn(lane: *mut PuyLane, job: *const PuyJob) -> *const PuyWait,
    pub lane_free: unsafe extern "C" fn(lane: *mut PuyLane),
}

// ---- The function table `file` ----

pub const PUY_FILE_NAME: &str = "file";
pub const PUY_FILE_REVISION: u32 = 1;

// The mode of `PuyFiles.open`
pub const PUY_FILE_READ: u32 = 0;
pub const PUY_FILE_WRITE: u32 = 1;
pub const PUY_FILE_READ_WRITE: u32 = 2;
pub const PUY_FILE_CREATE: u32 = 3;

// The origin of `PuyFiles.seek`
pub const PUY_SEEK_START: u32 = 0;
pub const PUY_SEEK_CURRENT: u32 = 1;
pub const PUY_SEEK_END: u32 = 2;

// What a path names
pub const PUY_KIND_FILE: u32 = 0;
pub const PUY_KIND_DIRECTORY: u32 = 1;
pub const PUY_KIND_SYMLINK: u32 = 2;
pub const PUY_KIND_OTHER: u32 = 3;

// The time of `PuyFiles.set_time`
pub const PUY_TIME_CREATED: u32 = 0;
pub const PUY_TIME_ACCESSED: u32 = 1;
pub const PUY_TIME_MODIFIED: u32 = 2;

/// The function table [`PUY_FILE_NAME`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PuyFiles {
    pub size: u32,
    pub revision: u32,
    pub open: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        mode: u32,
    ) -> *const PuyWait,
    pub read:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, file: u64, count: u64) -> *const PuyWait,
    pub write: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        file: u64,
        bytes: *const c_void,
        len: u64,
    ) -> *const PuyWait,
    pub seek: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        file: u64,
        offset: i64,
        origin: u32,
    ) -> *const PuyWait,
    pub file_size: unsafe extern "C" fn(isolate: *mut PuyIsolate, file: u64) -> *const PuyWait,
    pub set_size:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, file: u64, size: u64) -> *const PuyWait,
    pub flush: unsafe extern "C" fn(isolate: *mut PuyIsolate, file: u64) -> *const PuyWait,
    pub close: unsafe extern "C" fn(isolate: *mut PuyIsolate, file: u64) -> *const PuyWait,
    pub read_all:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait,
    pub write_all: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        bytes: *const c_void,
        len: u64,
    ) -> *const PuyWait,
    pub info: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        follow_link: u32,
    ) -> *const PuyWait,
    pub list: unsafe extern "C" fn(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait,
    pub create_dir: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        recursive: u32,
    ) -> *const PuyWait,
    pub remove_dir:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait,
    pub remove_file:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait,
    pub rename: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        new_path: *const PuyStr,
    ) -> *const PuyWait,
    pub copy: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        dest: *const PuyStr,
    ) -> *const PuyWait,
    pub set_time: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        time: u32,
        nanos: i64,
    ) -> *const PuyWait,
    pub set_read_only: unsafe extern "C" fn(
        isolate: *mut PuyIsolate,
        path: *const PuyStr,
        read_only: u32,
    ) -> *const PuyWait,
    pub canonicalize:
        unsafe extern "C" fn(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait,
}
