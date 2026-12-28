//! The function table `core` (`docs/spec/c-abi.md` chapters 4, 5, 7 and 8).

use std::alloc::{Layout, alloc, dealloc, handle_alloc_error, realloc};
use std::ffi::c_void;
use std::rc::Rc;

use puy_core::ext::{
    CallCtx, LogField, LogFields, LogLevel, LogRecord, LogValue, PasError, PasRef, Value,
};
use puy_ext_abi::*;

use super::call::{Held, ResultSlot, Running, State};
use super::file_table::FILES;
use super::refs::Refs;
use super::task_table::TASK;
use super::values::{self, Failure};

/// What the entry point is given.
pub(super) static RUNTIME: PuyRuntime = PuyRuntime {
    size: size_of::<PuyRuntime>() as u32,
    reserved: 0,
    table,
};

static CORE: PuyCore = PuyCore {
    size: size_of::<PuyCore>() as u32,
    revision: PUY_CORE_REVISION,
    mem_alloc,
    mem_realloc,
    mem_free,
    mem_try_alloc,
    mem_try_realloc,
    retain,
    release,
    ref_count,
    call,
    result_new,
    result_free,
    result_read,
    result_value,
    result_error,
    result_wait,
    result_buffer,
    utf16_to_utf8,
    wall_clock,
    random_fill,
    env_get,
    env_set,
    env_list,
    log_enabled,
    log,
    fatal,
};

/// The revision of the function table `name` the runtime has.
pub(super) fn revision_of(name: &str) -> Option<u32> {
    find(name).map(|(revision, _)| revision)
}

/// The function table `name`, and its revision.
fn find(name: &str) -> Option<(u32, *const c_void)> {
    match name {
        PUY_CORE_NAME => Some((PUY_CORE_REVISION, (&raw const CORE).cast())),
        PUY_TASK_NAME => Some((PUY_TASK_REVISION, (&raw const TASK).cast())),
        PUY_FILE_NAME => Some((PUY_FILE_REVISION, (&raw const FILES).cast())),
        _ => None,
    }
}

unsafe extern "C" fn table(
    _: *const PuyRuntime,
    name: *const PuyStr,
    revision: u32,
) -> *const c_void {
    // SAFETY: a name of the extension, by the ABI
    let name = unsafe { values::text(*name) };
    match name.ok().and_then(find) {
        // Before 1.0 only the same revision is served (chapter 1)
        Some((ours, table)) if ours == revision => table,
        _ => std::ptr::null(),
    }
}

/// Ends the process with F0001 and `message` (8.4).
pub(super) fn die(message: &str) -> ! {
    crate::fatal_runtime_error(message)
}

unsafe extern "C" fn fatal(message: *const PuyStr) -> ! {
    // SAFETY: a text of the extension, by the ABI
    die(&unsafe { message.as_ref().map(|s| lossy(*s)) }.unwrap_or_default())
}

// ---- Memory (chapter 7) ----

fn layout(size: u64, align: u64) -> Layout {
    usize::try_from(size)
        .ok()
        .zip(usize::try_from(align).ok())
        .and_then(|(size, align)| Layout::from_size_align(size, align).ok())
        .unwrap_or_else(|| {
            die(&format!(
                "an extension asked for a block of {size} bytes aligned to {align}"
            ))
        })
}

/// The pointer of a block of size 0: aligned, and not NULL.
fn no_block(layout: Layout) -> *mut c_void {
    layout.dangling_ptr().as_ptr().cast()
}

/// A new block, or NULL when the system has no memory for it (the allocator of the runtime returns
/// that only under the mark of `puy_host::alloc::fallible`).
fn new_block(layout: Layout) -> *mut c_void {
    if layout.size() == 0 {
        return no_block(layout);
    }
    // SAFETY: the size is not 0
    unsafe { alloc(layout) }.cast()
}

/// The block `block` made as large as `new`, or NULL as [`new_block`], which leaves it as it was.
///
/// # Safety
///
/// `block` is NULL or a block of this module with the size `old_size` and the alignment of `new`.
unsafe fn resized_block(block: *mut c_void, old_size: u64, new: Layout) -> *mut c_void {
    if block.is_null() || old_size == 0 {
        return new_block(new);
    }
    let align = new.align() as u64;
    // SAFETY: the caller's promise; the block and the new size are not empty where it is resized
    unsafe {
        if new.size() == 0 {
            mem_free(block, old_size, align);
            return no_block(new);
        }
        realloc(block.cast(), layout(old_size, align), new.size()).cast()
    }
}

unsafe extern "C" fn mem_alloc(size: u64, align: u64) -> *mut c_void {
    let layout = layout(size, align);
    let p = new_block(layout);
    if p.is_null() {
        handle_alloc_error(layout);
    }
    p
}

unsafe extern "C" fn mem_realloc(
    block: *mut c_void,
    old_size: u64,
    align: u64,
    new_size: u64,
) -> *mut c_void {
    let new = layout(new_size, align);
    // SAFETY: the caller's promise of the ABI
    let p = unsafe { resized_block(block, old_size, new) };
    if p.is_null() {
        handle_alloc_error(new);
    }
    p
}

unsafe extern "C" fn mem_free(block: *mut c_void, size: u64, align: u64) {
    if !block.is_null() && size != 0 {
        // SAFETY: a block of `mem_alloc` or `mem_realloc` with this size and alignment, by the ABI
        unsafe { dealloc(block.cast(), layout(size, align)) };
    }
}

/// [`layout`], or `None` for a size that no memory holds: refused as one there is no room for.
fn layout_if_fits(size: u64, align: u64) -> Option<Layout> {
    let align = layout(0, align).align();
    Layout::from_size_align(usize::try_from(size).ok()?, align).ok()
}

unsafe extern "C" fn mem_try_alloc(size: u64, align: u64) -> *mut c_void {
    let Some(layout) = layout_if_fits(size, align) else {
        return std::ptr::null_mut();
    };
    puy_host::alloc::fallible(|| new_block(layout))
}

unsafe extern "C" fn mem_try_realloc(
    block: *mut c_void,
    old_size: u64,
    align: u64,
    new_size: u64,
) -> *mut c_void {
    let Some(new) = layout_if_fits(new_size, align) else {
        return std::ptr::null_mut();
    };
    // SAFETY: the caller's promise of the ABI
    puy_host::alloc::fallible(|| unsafe { resized_block(block, old_size, new) })
}

// ---- References (chapter 5) ----

/// Runs `f` with the references of the isolate and the context of the function running. Everything
/// a library does it does in a function the runtime called, so there is one.
///
/// # Safety
///
/// `isolate` is the pointer the extension was given.
unsafe fn with_refs<R>(
    isolate: *mut PuyIsolate,
    function: &str,
    f: impl FnOnce(&Refs<'_>, &mut CallCtx<'_>) -> Option<R>,
) -> R {
    // SAFETY: the caller's promise
    let state = unsafe { State::from_ptr(isolate) };
    state
        .with_ctx(|ctx| f(&Refs::new(state), ctx))
        .flatten()
        .unwrap_or_else(|| {
            die(&format!(
                "an extension called `{function}` with a reference it does not have"
            ))
        })
}

unsafe extern "C" fn retain(isolate: *mut PuyIsolate, r: u64) -> u64 {
    // SAFETY: the isolate the extension was given, by the ABI
    unsafe { with_refs(isolate, "retain", |refs, ctx| refs.retain(ctx, r)) }
}

unsafe extern "C" fn release(isolate: *mut PuyIsolate, r: u64) {
    // SAFETY: as in `retain`
    unsafe { with_refs(isolate, "release", |refs, _| refs.release(r)) }
}

unsafe extern "C" fn ref_count(isolate: *mut PuyIsolate, r: u64) -> u32 {
    // SAFETY: as in `retain`
    unsafe { with_refs(isolate, "ref_count", |refs, ctx| refs.count(ctx, r)) }
}

/// Copies of the arguments an extension gives a callable value. When one is wrong, the isolate ends
/// with the fatal error, whatever the extension returns.
///
/// # Safety
///
/// There are `count` values at `args`, as the ABI says.
pub(super) unsafe fn arguments(
    state: &State,
    args: *const PuyValue,
    count: u32,
) -> Result<Vec<Value>, PasError> {
    let refs = Refs::new(state);
    // SAFETY: the caller's promise
    let copied = match unsafe { values::slice(args, count.into()) } {
        None => Err("a value with a pointer or a length that is not valid".to_string()),
        // SAFETY: as above
        Some(args) => args
            .iter()
            .map(|v| unsafe { values::value_of(v, &refs) })
            .collect(),
    };
    copied.map_err(|what| {
        let e = PasError::Fatal {
            message: format!("the extension gave {what}"),
        };
        state.end_with(&e);
        e
    })
}

/// The value behind the reference `r` an extension gives `function`.
pub(super) fn reference_of(state: &State, r: u64, function: &str) -> Rc<PasRef> {
    Refs::new(state).get(r).unwrap_or_else(|| {
        die(&format!(
            "an extension called `{function}` with a reference it does not have"
        ))
    })
}

unsafe extern "C" fn call(
    isolate: *mut PuyIsolate,
    callable: u64,
    args: *const PuyValue,
    count: u32,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: as in `retain`
    let state = unsafe { State::from_ptr(isolate) };
    if state.running() != (Running::Function { calls_back: true }) {
        return PUY_REFUSED;
    }
    // The arguments may be a part of what the result holds: copied before that is replaced
    // SAFETY: values of the extension, by the ABI
    let copied = unsafe { arguments(state, args, count) };
    let f = reference_of(state, callable, "call");
    // SAFETY: as in `result_read`
    let slot = unsafe { slot(result) };
    let args = match copied {
        Ok(args) => args,
        Err(e) => return slot.put_failure(e),
    };
    let ended = state.with_ctx(|ctx| {
        let r = ctx.call_reference(&f, args);
        let fatal = matches!(r, Err(PasError::Halt))
            .then(|| ctx.foreign().fatal_of_call())
            .flatten();
        fatal.map_or(r, |message| Err(PasError::Fatal { message }))
    });
    match ended.expect("a function that may call runs") {
        Ok(v) => {
            slot.put(Held::of(v));
            PUY_OK
        }
        Err(e) => slot.put_failure(e),
    }
}

// ---- Results (4.3) ----

/// The result behind the pointer the extension was given.
///
/// # Safety
///
/// It is one, and is not used otherwise for `'a`.
pub(super) unsafe fn slot<'a>(result: *mut PuyResult) -> &'a mut ResultSlot {
    // SAFETY: the caller's promise
    unsafe { &mut *result.cast::<ResultSlot>() }
}

unsafe extern "C" fn result_new(isolate: *mut PuyIsolate) -> *mut PuyResult {
    // SAFETY: the isolate the extension was given, by the ABI
    let state = unsafe { State::from_ptr(isolate) };
    Box::into_raw(Box::new(ResultSlot::new(state, true))).cast()
}

unsafe extern "C" fn result_free(result: *mut PuyResult) {
    if !result.is_null() {
        // SAFETY: made by `result_new`, and freed once, by the ABI
        drop(unsafe { Box::from_raw(result.cast::<ResultSlot>()) });
    }
}

unsafe extern "C" fn result_read(result: *const PuyResult) -> *const PuyOutcome {
    // SAFETY: a result of the runtime, on the thread of its isolate, by the ABI
    unsafe { slot(result.cast_mut()) }.read()
}

unsafe extern "C" fn result_value(result: *mut PuyResult, value: *const PuyValue) {
    // SAFETY: as in `result_read`
    let slot = unsafe { slot(result) };
    if value.is_null() {
        slot.put(Held::Bad("a value that is NULL".to_string()));
        return;
    }
    // SAFETY: a value of the extension, by the ABI
    let value = unsafe { &*value };
    match value.kind {
        // The most common value, without the general copy
        PUY_INT if value.flags == 0 => {
            // SAFETY: the field of the kind
            slot.put(Held::Value(Value::Int(unsafe { value.u.i })));
            return;
        }
        PUY_NEW_OBJECT => {
            slot.put_new_object(value);
            return;
        }
        _ => {}
    }
    // The value may be a part of what the result holds: copied before that is replaced
    // SAFETY: as above
    let copied = unsafe { values::value_of(value, &Refs::new(slot.state())) };
    slot.put(copied.map_or_else(Held::Bad, Held::of));
}

unsafe extern "C" fn result_error(result: *mut PuyResult, error: *const PuyError) {
    // SAFETY: an error of the extension, by the ABI, copied before the result changes
    let held = match unsafe { values::sized(error) } {
        // SAFETY: as above
        Some(e) => unsafe { Failure::of(&e) }.map_or_else(Held::Bad, Held::Error),
        None => Held::Bad("an error that is NULL".to_string()),
    };
    // SAFETY: as in `result_read`
    unsafe { slot(result) }.put(held);
}

unsafe extern "C" fn result_wait(result: *mut PuyResult, wait: *const PuyWait) {
    // SAFETY: as in `result_read`, and a wait of the extension, by the ABI
    let (slot, wait) = unsafe { (slot(result), values::sized(wait)) };
    match wait {
        Some(w) => slot.put_wait(w),
        None => {
            slot.put(Held::Bad("a wait that is NULL".to_string()));
        }
    }
}

/// The most elements a string or an array of Pascal has.
const MAX_LEN: u64 = i32::MAX as u64;

unsafe extern "C" fn result_buffer(result: *mut PuyResult, kind: u32, len: u64) -> *mut c_void {
    if len > MAX_LEN {
        return std::ptr::null_mut();
    }
    let len = len as usize;
    let held = match kind {
        PUY_ASCII | PUY_UTF8 | PUY_BYTES => Held::Bytes(kind, vec![0; len]),
        PUY_UTF16 => Held::Units(vec![0; len]),
        _ => return std::ptr::null_mut(),
    };
    // SAFETY: as in `result_read`
    match unsafe { slot(result) }.put(held) {
        Held::Bytes(_, b) => b.as_mut_ptr().cast(),
        Held::Units(u) => u.as_mut_ptr().cast(),
        _ => unreachable!("a buffer was put"),
    }
}

// ---- Text (8.1) ----

unsafe extern "C" fn utf16_to_utf8(
    units: *const u16,
    count: u64,
    out: *mut u8,
    capacity: u64,
) -> u64 {
    // SAFETY: the text of the extension, by the ABI
    let units = unsafe { values::slice(units, count) }.unwrap_or_default();
    let capacity = if out.is_null() { 0 } else { capacity };
    let mut len = 0;
    let mut fits = true;
    for c in char::decode_utf16(units.iter().copied()) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        let mut buf = [0; 4];
        let bytes = c.encode_utf8(&mut buf).as_bytes();
        fits = fits && len + bytes.len() as u64 <= capacity;
        if fits {
            // SAFETY: within the `capacity` bytes at `out`
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), out.add(len as usize), bytes.len());
            }
        }
        len += bytes.len() as u64;
    }
    len
}

// ---- The clock, random numbers and the environment (8.2) ----

unsafe extern "C" fn wall_clock(isolate: *mut PuyIsolate, nanos: *mut i64) -> u32 {
    // SAFETY: as in `result_new`
    let now = unsafe { State::from_ptr(isolate) }.with_ctx(|ctx| ctx.wall_clock());
    match now.flatten() {
        Some(now) => {
            // SAFETY: where the extension wants the time, by the ABI
            unsafe { nanos.write(now) };
            1
        }
        None => 0,
    }
}

/// Runs `f` with the context of the function running; its value, if any, and its failure go to
/// `result`.
///
/// # Safety
///
/// The pointers are those the extension was given.
unsafe fn with_result(
    isolate: *mut PuyIsolate,
    result: *mut PuyResult,
    f: impl FnOnce(&mut CallCtx<'_>) -> Result<Option<Value>, PasError>,
) -> PuyStatus {
    // SAFETY: the caller's promise
    let (state, slot) = unsafe { (State::from_ptr(isolate), slot(result)) };
    match state.with_ctx(f) {
        None => PUY_REFUSED,
        Some(Ok(v)) => {
            if let Some(v) = v {
                slot.put(Held::Value(v));
            }
            PUY_OK
        }
        Some(Err(e)) => slot.put_failure(e),
    }
}

unsafe extern "C" fn random_fill(
    isolate: *mut PuyIsolate,
    buffer: *mut c_void,
    len: u64,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: the pointers the extension was given, and `len` bytes to write, by the ABI: made
    // zeros first, as they may be uninitialized
    unsafe {
        with_result(isolate, result, |ctx| {
            if len != 0 {
                buffer.cast::<u8>().write_bytes(0, len as usize);
                let bytes = std::slice::from_raw_parts_mut(buffer.cast::<u8>(), len as usize);
                ctx.random_fill(bytes)?;
            }
            Ok(None)
        })
    }
}

/// The text of a variable's name or value.
///
/// # Safety
///
/// As [`values::text`].
unsafe fn env_text<'a>(s: *const PuyStr) -> Result<&'a str, PasError> {
    // SAFETY: the caller's promise
    let text = unsafe { s.as_ref().map(|s| values::text(*s)) };
    text.unwrap_or(Err("a text that is NULL"))
        .map_err(|what| PasError::argument(format!("an environment variable has {what}")))
}

unsafe extern "C" fn env_get(
    isolate: *mut PuyIsolate,
    name: *const PuyStr,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: as in `random_fill`
    unsafe {
        with_result(isolate, result, |ctx| {
            let v = ctx.env_var(env_text(name)?)?;
            Ok(Some(v.map_or(Value::Nil, Value::Str)))
        })
    }
}

unsafe extern "C" fn env_set(
    isolate: *mut PuyIsolate,
    name: *const PuyStr,
    value: *const PuyStr,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: as in `random_fill`
    unsafe {
        with_result(isolate, result, |ctx| {
            let value = (!value.is_null()).then(|| env_text(value)).transpose()?;
            ctx.set_env_var(env_text(name)?, value).map(|()| None)
        })
    }
}

unsafe extern "C" fn env_list(isolate: *mut PuyIsolate, result: *mut PuyResult) -> PuyStatus {
    // SAFETY: as in `random_fill`
    unsafe {
        with_result(isolate, result, |ctx| {
            let vars = ctx.env_vars()?.into_iter();
            Ok(Some(Value::Array(
                vars.map(|(n, v)| Value::Record(vec![Value::Str(n), Value::Str(v)]))
                    .collect(),
            )))
        })
    }
}

// ---- The log (8.3) ----

/// How deep the groups of a record are followed: one that holds itself ends there.
const MAX_GROUPS: usize = 16;

fn level_of(level: u32) -> LogLevel {
    match level {
        PUY_LOG_TRACE => LogLevel::Trace,
        PUY_LOG_DEBUG => LogLevel::Debug,
        PUY_LOG_INFO => LogLevel::Info,
        PUY_LOG_WARN => LogLevel::Warn,
        _ => LogLevel::Error,
    }
}

/// A text of a record: what is not UTF-8 in it becomes U+FFFD, since writing a record never ends
/// the program.
///
/// # Safety
///
/// As [`values::text`].
pub(super) unsafe fn lossy(s: PuyStr) -> String {
    // SAFETY: the caller's promise
    let bytes = unsafe { values::slice(s.data, s.len) }.unwrap_or_default();
    String::from_utf8_lossy(bytes).into_owned()
}

/// # Safety
///
/// The `count` fields at `fields` are as their kinds say.
unsafe fn log_fields(fields: *const PuyLogField, count: u64, depth: usize) -> LogFields {
    // SAFETY: the caller's promise
    let fields = unsafe { values::slice(fields, count) }.unwrap_or_default();
    let field = |f: &PuyLogField| {
        // SAFETY: the kind says which field of the union is set, and what it points at
        let value = unsafe {
            match f.kind {
                PUY_FIELD_BOOL => LogValue::Bool(f.u.i != 0),
                PUY_FIELD_INT => LogValue::Int(f.u.i),
                PUY_FIELD_UINT => LogValue::UInt(f.u.n),
                PUY_FIELD_DOUBLE => LogValue::Float(f.u.f),
                PUY_FIELD_TEXT => LogValue::Str(lossy(PuyStr {
                    data: f.u.text,
                    len: f.len,
                })),
                PUY_FIELD_GROUP if depth < MAX_GROUPS => {
                    LogValue::Group(log_fields(f.u.fields, f.len, depth + 1))
                }
                _ => LogValue::Null,
            }
        };
        LogField {
            // SAFETY: a text of the extension, by the ABI
            key: unsafe { lossy(f.key) },
            value,
        }
    };
    LogFields(fields.iter().map(field).collect())
}

unsafe extern "C" fn log_enabled(
    isolate: *mut PuyIsolate,
    level: u32,
    logger: *const PuyStr,
) -> u32 {
    // SAFETY: the pointers the extension was given, and a text of its own, by the ABI
    let enabled = unsafe {
        let logger = logger.as_ref().map(|s| lossy(*s)).unwrap_or_default();
        State::from_ptr(isolate).with_ctx(|ctx| ctx.log_enabled(level_of(level), &logger))
    };
    u32::from(enabled.unwrap_or(false))
}

unsafe extern "C" fn log(isolate: *mut PuyIsolate, record: *const PuyLogRecord) {
    // SAFETY: as in `log_enabled`; the record is copied
    unsafe {
        let Some(r) = values::sized(record) else {
            return;
        };
        State::from_ptr(isolate).with_ctx(|ctx| {
            let (level, logger) = (level_of(r.level), lossy(r.logger));
            if ctx.log_enabled(level, &logger) {
                ctx.log(LogRecord {
                    level,
                    logger,
                    message: lossy(r.message),
                    fields: log_fields(r.fields, r.field_count.into(), 0),
                });
            }
        });
    }
}
