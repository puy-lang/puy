//! The side of a shared library of the C ABI (`docs/spec/c-abi.md`): what makes the extensions
//! of a crate its registration table, calls their bodies, and gives them a [`CallCtx`] that goes
//! through the function table `core` in place of the VM. Used by [`export!`](crate::export) and
//! by the code the attributes generate; not an API of its own.
//!
//! The runtime is trusted to do as the ABI says: the pointers it gives are what they are said to
//! be, for as long as they are said to be, which is what the `unsafe` code here relies on.

use std::alloc::{GlobalAlloc, Layout, System};
use std::any::Any;
use std::borrow::Cow;
use std::cell::Cell;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

use puy_ext_abi::*;
pub use puy_ext_abi::{PuyExtension, PuyIsolate, PuyResult, PuyRuntime, PuyStatus, PuyValue};

use crate::{
    AbandonToken, AsyncFn, CallCtx, ErrorExtra, ExtFuture, Extension, HostError, HostFuture,
    LogFields, LogLevel, LogRecord, LogValue, ObjectArg, PasError, PasRef, PasStr, PasString,
    RefKind, ReleaseQueue, SyncFn, TaskCall, Value, Vm,
};

// ---- The function table and the memory ----

/// The function table `core`, once the entry point was called.
static CORE: AtomicPtr<PuyCore> = AtomicPtr::new(null_mut());

fn table() -> Option<&'static PuyCore> {
    // SAFETY: NULL, or the table of the runtime, which stays until the process ends
    unsafe { CORE.load(Ordering::Acquire).as_ref() }
}

fn core() -> &'static PuyCore {
    table().expect("the runtime calls the library only after it gave the table")
}

/// The allocator of the library: the runtime's, so that the memory counts as the program's
/// (`docs/spec/c-abi.md` 7), and [`early`] before the entry point was called.
pub struct Allocator;

// SAFETY: the runtime's functions keep the contract of `GlobalAlloc` (they never return NULL), and
// a block of `early` is told by its address
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        match table() {
            // SAFETY: a size and an alignment of a `Layout`
            Some(core) => unsafe {
                (core.mem_alloc)(layout.size() as u64, layout.align() as u64).cast()
            },
            None => early::alloc(layout),
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if early::holds(block) {
            return;
        }
        // SAFETY: a block of the runtime, with the size and alignment it was allocated with
        unsafe { (core().mem_free)(block.cast(), layout.size() as u64, layout.align() as u64) }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if !early::holds(block) {
            // SAFETY: as in `dealloc`
            return unsafe {
                (core().mem_realloc)(
                    block.cast(),
                    layout.size() as u64,
                    layout.align() as u64,
                    new_size as u64,
                )
                .cast()
            };
        }
        // SAFETY: the caller's promise for the new size, and both blocks hold the bytes copied
        unsafe {
            let new = self.alloc(Layout::from_size_align_unchecked(new_size, layout.align()));
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(block, new, layout.size().min(new_size));
            }
            new
        }
    }
}

/// The memory asked for before the entry point is called: the initializers of a dependency may
/// run when the library is opened, and the runtime's functions are not known yet. It comes from the
/// system in chunks, is told by its address, and is never freed.
mod early {
    use super::*;

    /// The least size of a chunk.
    const CHUNK: usize = 16 * 1024;

    /// The start of a chunk; the blocks follow it.
    struct Chunk {
        next: *mut Chunk,
        size: usize,
        used: AtomicUsize,
    }

    /// The chunks, the last one made first. NULL in a library that needs none.
    static CHUNKS: AtomicPtr<Chunk> = AtomicPtr::new(null_mut());

    /// A block of `chunk`, if it has the room.
    fn take(chunk: &Chunk, layout: Layout) -> Option<*mut u8> {
        let base = std::ptr::from_ref(chunk).cast::<u8>().cast_mut();
        let mut used = chunk.used.load(Ordering::Relaxed);
        loop {
            let start = (base as usize + used).checked_next_multiple_of(layout.align())?;
            let start = start - base as usize;
            let end = start.checked_add(layout.size())?;
            if end > chunk.size {
                return None;
            }
            match chunk
                .used
                .compare_exchange_weak(used, end, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return Some(base.wrapping_add(start)),
                Err(now) => used = now,
            }
        }
    }

    pub(super) fn alloc(layout: Layout) -> *mut u8 {
        let mut last = CHUNKS.load(Ordering::Acquire);
        loop {
            // SAFETY: NULL, or a chunk, which is never freed
            if let Some(block) = unsafe { last.as_ref() }.and_then(|c| take(c, layout)) {
                return block;
            }
            let size = size_of::<Chunk>()
                .saturating_add(layout.align())
                .saturating_add(layout.size())
                .max(CHUNK);
            let Ok(whole) = Layout::from_size_align(size, align_of::<Chunk>()) else {
                return null_mut();
            };
            // SAFETY: the size is not 0; the header is written before the chunk is shown
            let chunk = unsafe { System.alloc(whole) }.cast::<Chunk>();
            if chunk.is_null() {
                return null_mut();
            }
            // SAFETY: as above
            unsafe {
                chunk.write(Chunk {
                    next: last,
                    size,
                    used: AtomicUsize::new(size_of::<Chunk>()),
                });
            }
            match CHUNKS.compare_exchange(last, chunk, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => last = chunk,
                Err(now) => {
                    // Another thread made one meanwhile
                    // SAFETY: allocated above with this layout, and shown to nobody
                    unsafe { System.dealloc(chunk.cast(), whole) };
                    last = now;
                }
            }
        }
    }

    /// Whether `block` came from here.
    #[inline]
    pub(super) fn holds(block: *mut u8) -> bool {
        let mut chunk = CHUNKS.load(Ordering::Acquire);
        // SAFETY: NULL, or a chunk, which is never freed
        while let Some(c) = unsafe { chunk.as_ref() } {
            if (chunk as usize..chunk as usize + c.size).contains(&(block as usize)) {
                return true;
            }
            chunk = c.next;
        }
        false
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // The blocks before the entry point are aligned, do not overlap, are told by their
        // address, and never run out: a block larger than a chunk gets one of its own size.
        #[test]
        fn blocks_are_apart_and_found() {
            let mut blocks: Vec<(usize, usize)> = Vec::new();
            for (size, align) in [
                (1, 1),
                (24, 8),
                (3, 1),
                (100, 64),
                (40_000, 16),
                (16_000, 8),
            ] {
                let layout = Layout::from_size_align(size, align).unwrap();
                let p = alloc(layout);
                assert!(!p.is_null() && (p as usize).is_multiple_of(align), "{size}");
                assert!(holds(p) && holds(p.wrapping_add(size - 1)), "{size}");
                let new = (p as usize, p as usize + size);
                for old in &blocks {
                    assert!(new.1 <= old.0 || old.1 <= new.0, "{size}");
                }
                blocks.push(new);
            }
            let mut elsewhere = 0u8;
            assert!(!holds(&raw mut elsewhere));
        }
    }
}

// ---- The registration table ----

/// The extensions of the library, in the order of the units of its table.
static EXTENSIONS: OnceLock<Vec<&'static Extension>> = OnceLock::new();

/// The entry point (`docs/spec/c-abi.md` 3.1).
///
/// # Safety
///
/// Called by the runtime, once, with what the ABI says.
pub unsafe fn start(
    runtime: *const PuyRuntime,
    extensions: fn() -> Vec<&'static Extension>,
) -> *const PuyExtension {
    let name = str_of(PUY_CORE_NAME);
    // SAFETY: the function of the runtime; the table of this name and revision is a `PuyCore`
    let core = unsafe { ((*runtime).table)(runtime, &raw const name, PUY_CORE_REVISION) };
    CORE.store(core.cast_mut().cast(), Ordering::Release);
    if !core.is_null() {
        // The library has a `std` of its own, whose panics the runtime's hook does not see
        std::panic::set_hook(Box::new(|info| fatal(&crate::panic_message(info))));
    }
    // Without the table the runtime reads which one is asked for, and refuses the library
    let extensions = EXTENSIONS.get_or_init(extensions);
    let units: Vec<PuyUnit> = extensions.iter().map(|e| unit(e)).collect();
    let tables = vec![PuyTableUse {
        name: str_of(PUY_CORE_NAME),
        revision: PUY_CORE_REVISION,
        reserved: 0,
    }];
    Box::leak(Box::new(PuyExtension {
        size: size_of::<PuyExtension>() as u32,
        table_size: size_of::<PuyTableUse>() as u32,
        table_count: tables.len() as u32,
        tables: tables.leak().as_ptr(),
        unit_count: units.len() as u32,
        units: units.leak().as_ptr(),
        unit_size: size_of::<PuyUnit>() as u32,
        function_size: size_of::<PuyFunctionDef>() as u32,
        class_size: size_of::<PuyClassDef>() as u32,
        reserved: 0,
        isolate_start: Some(isolate_start),
        isolate_end: Some(isolate_end),
    }))
}

fn unit(e: &'static Extension) -> PuyUnit {
    let functions: Vec<PuyFunctionDef> = e
        .functions
        .iter()
        .map(|f| {
            let (call, calls_back) = f.shared.unwrap_or_else(|| {
                panic!(
                    "`{}.{}` was not registered by the attributes",
                    e.unit, f.name
                )
            });
            let suspends = matches!(f.body, crate::Body::Async(_));
            let flag = |on: bool, flag: u32| if on { flag } else { 0 };
            PuyFunctionDef {
                name: str_of(f.name),
                call: Some(call),
                flags: flag(calls_back, PUY_CALLS_BACK)
                    | flag(suspends, PUY_SUSPENDS)
                    | flag(!f.watch, PUY_UNWATCHED),
                cancel: match f.cancel {
                    crate::CancelMode::Drop => PUY_CANCEL_DROP,
                    crate::CancelMode::Detach => PUY_CANCEL_DETACH,
                    crate::CancelMode::Complete => PUY_CANCEL_COMPLETE,
                },
            }
        })
        .collect();
    // The `RefCell` of the value finds a call that re-enters it
    let classes: Vec<PuyClassDef> = e
        .classes
        .iter()
        .map(|c| PuyClassDef {
            name: str_of(c.name),
            release: Some(object_release),
            flags: 0,
            reserved: 0,
        })
        .collect();
    let capabilities: Vec<PuyStr> = e.capabilities.iter().map(|c| str_of(c)).collect();
    PuyUnit {
        name: str_of(e.unit),
        source: str_of(e.source),
        fingerprint: e.fingerprint,
        function_count: functions.len() as u32,
        class_count: classes.len() as u32,
        capability_count: capabilities.len() as u32,
        functions: functions.leak().as_ptr(),
        classes: classes.leak().as_ptr(),
        capabilities: capabilities.leak().as_ptr(),
        reserved: 0,
    }
}

/// The number of the class whose instances hold `value` (`PUY_CLASS`).
fn class_of(value: &dyn Any) -> Option<u64> {
    EXTENSIONS.get()?.iter().enumerate().find_map(|(u, e)| {
        let c = e.classes.iter().position(|c| c.takes(value))?;
        Some(puy_class(u as u32, c as u32))
    })
}

/// Reports `message` as F0001 and ends the process.
fn fatal(message: &str) -> ! {
    let message = str_of(message);
    // SAFETY: a text that is there during the call
    unsafe { (core().fatal)(&raw const message) }
}

// ---- Isolates and references ----

/// What a queue has in place of its lists: the isolate that the references are given back to.
#[derive(Default)]
pub(crate) struct Link {
    /// NULL once the isolate ended: a reference dropped later (by a `static` or a thread-local
    /// value) is not given back to it.
    isolate: Cell<*mut PuyIsolate>,
}

impl Link {
    /// Lets go of the reference `raw`. Always the way in a shared library: returns `true`.
    pub(crate) fn release(&self, raw: i64) -> bool {
        let isolate = self.isolate.get();
        if !isolate.is_null() {
            // SAFETY: a reference `retain` gave, released once by its `PasRef`, on the thread of
            // the isolate (a `PasRef` is not `Send`), which has not ended
            unsafe { (core().release)(isolate, raw as u64) };
        }
        true
    }
}

unsafe extern "C" fn isolate_start(isolate: *mut PuyIsolate) -> *mut c_void {
    let queue = Rc::new(ReleaseQueue::default());
    queue.link.isolate.set(isolate);
    Rc::into_raw(queue).cast_mut().cast()
}

unsafe extern "C" fn isolate_end(isolate: *mut PuyIsolate) {
    // SAFETY: what `isolate_start` returned, taken back once
    let queue = unsafe { Rc::from_raw((*isolate).data.cast::<ReleaseQueue>()) };
    queue.link.isolate.set(null_mut());
}

/// What an instance of a class of the library points at: the value, as the instance of a static
/// extension holds it.
type Object = Rc<dyn Any>;

unsafe extern "C" fn object_release(_: *mut PuyIsolate, object: *mut c_void) {
    // SAFETY: a pointer `Given::value` made, released once
    drop(unsafe { Box::from_raw(object.cast::<Object>()) });
}

// ---- Values ----

fn str_of(s: &str) -> PuyStr {
    PuyStr {
        data: s.as_ptr(),
        len: s.len() as u64,
    }
}

const fn empty(kind: u32) -> PuyValue {
    PuyValue {
        kind,
        flags: 0,
        u: PuyValueData { i: 0 },
        aux: 0,
    }
}

/// `len` elements at `data`, which the runtime gave: not read when there are none.
///
/// # Safety
///
/// Otherwise they are there, and stay unchanged for `'a`.
unsafe fn slice<'a, T>(data: *const T, len: u64) -> &'a [T] {
    if len == 0 {
        return &[];
    }
    // SAFETY: the caller's promise
    unsafe { std::slice::from_raw_parts(data, len as usize) }
}

/// The bytes of a `PUY_ASCII`, `PUY_UTF8` or `PUY_BYTES`.
///
/// # Safety
///
/// `v` is a value of the runtime of one of these kinds, valid for `'a`.
unsafe fn bytes<'a>(v: &PuyValue) -> &'a [u8] {
    // SAFETY: the caller's promise
    unsafe { slice(v.u.bytes, v.aux) }
}

/// The text of a `PUY_ASCII` or `PUY_UTF8`.
///
/// # Safety
///
/// As [`bytes`].
unsafe fn text<'a>(v: &PuyValue) -> &'a str {
    // SAFETY: the caller's promise; the runtime gives valid UTF-8 (4.1)
    unsafe { std::str::from_utf8_unchecked(bytes(v)) }
}

/// The values given to the runtime, and the memory they point at.
#[derive(Default)]
struct Given {
    /// Moving a `Vec` leaves its items where they are.
    items: Vec<Vec<PuyValue>>,
}

impl Given {
    /// The value `v`, pointing at the memory of `v` and of `self`. A new instance is allowed where
    /// `new` says; the pointer it gives belongs to the runtime once it is put in a result.
    fn value(&mut self, v: &Value, new: bool) -> Result<PuyValue, PasError> {
        let bytes = |kind, b: &[u8]| PuyValue {
            u: PuyValueData { bytes: b.as_ptr() },
            aux: b.len() as u64,
            ..empty(kind)
        };
        Ok(match v {
            Value::Nothing => empty(PUY_NOTHING),
            Value::Nil => empty(PUY_NIL),
            Value::Int(i) => PuyValue {
                u: PuyValueData { i: *i },
                ..empty(PUY_INT)
            },
            Value::Float(f) => PuyValue {
                u: PuyValueData { f: *f },
                ..empty(PUY_DOUBLE)
            },
            Value::Str(s) => bytes(PUY_UTF8, s.as_bytes()),
            Value::PasString(s) => match s.as_pas_str() {
                PasStr::Ascii(b) => bytes(PUY_ASCII, b),
                PasStr::Utf16(u) => PuyValue {
                    u: PuyValueData { units: u.as_ptr() },
                    aux: u.len() as u64,
                    ..empty(PUY_UTF16)
                },
            },
            Value::Bytes(b) => bytes(PUY_BYTES, b),
            Value::Record(v) => self.list(PUY_RECORD, v)?,
            Value::Array(v) => self.list(PUY_ARRAY, v)?,
            Value::Ref(r) => PuyValue {
                u: PuyValueData {
                    r#ref: r.raw().0 as u64,
                },
                ..empty(PUY_REF)
            },
            Value::Object(o) => {
                let class = class_of(&**o)
                    .filter(|_| new)
                    .ok_or_else(|| PasError::Fatal {
                        message: "the extension gave a new object where there can be none"
                            .to_string(),
                    })?;
                PuyValue {
                    u: PuyValueData {
                        object: Box::into_raw(Box::<Object>::new(Rc::clone(o))).cast(),
                    },
                    aux: class,
                    ..empty(PUY_NEW_OBJECT)
                }
            }
        })
    }

    fn list(&mut self, kind: u32, values: &[Value]) -> Result<PuyValue, PasError> {
        let items = values
            .iter()
            .map(|v| self.value(v, false))
            .collect::<Result<Vec<_>, _>>()?;
        let shown = PuyValue {
            u: PuyValueData {
                items: items.as_ptr(),
            },
            aux: items.len() as u64,
            ..empty(kind)
        };
        self.items.push(items);
        Ok(shown)
    }
}

/// Puts how a body ended in `result`, and returns the status that goes with it.
///
/// # Safety
///
/// `result` is the result the runtime gave for the body.
unsafe fn finish(result: *mut PuyResult, r: Result<Value, PasError>) -> PuyStatus {
    let mut given = Given::default();
    let r = match r {
        Ok(Value::Nothing) => return PUY_OK,
        Ok(v) => match given.value(&v, true) {
            Ok(shown) => {
                // SAFETY: the caller's promise; `v` and `given` are there during the call, which
                // copies what they show
                unsafe { (core().result_value)(result, &raw const shown) };
                return PUY_OK;
            }
            Err(e) => Err::<(), _>(e),
        },
        Err(e) => Err(e),
    };
    let Err(e) = r else {
        unreachable!("returned above")
    };
    let error = |class: &str, message: &str, extra: &ErrorExtra| {
        let (extra, value, code, io_kind) = match extra {
            ErrorExtra::None => (PUY_EXTRA_NONE, "", 0, 0),
            ErrorExtra::Int(code) => (PUY_EXTRA_CODE, "", *code, 0),
            ErrorExtra::Str(s) => (PUY_EXTRA_VALUE, s.as_str(), 0, 0),
            ErrorExtra::Host { code, kind } => (PUY_EXTRA_HOST, "", *code, *kind),
        };
        let e = PuyError {
            size: size_of::<PuyError>() as u32,
            extra,
            class_name: str_of(class),
            message: str_of(message),
            value: str_of(value),
            code,
            io_kind,
        };
        // SAFETY: as above
        unsafe { (core().result_error)(result, &raw const e) };
    };
    match e {
        PasError::Raise {
            class,
            message,
            extra,
        } => {
            error(&class, &message, &extra);
            PUY_RAISE
        }
        PasError::Fatal { message } => {
            error("", &message, &ErrorExtra::None);
            PUY_FATAL
        }
        PasError::Pascal(r) => {
            // Kept until the result counts a reference of its own
            let exception = Value::Ref(r);
            let shown = given
                .value(&exception, false)
                .expect("a reference can be given");
            // SAFETY: as above
            unsafe { (core().result_value)(result, &raw const shown) };
            PUY_RERAISE
        }
        PasError::Halt => PUY_HALT,
    }
}

// ---- Calls ----

/// What a body sees of the VM: the arguments of the call, and the functions of `core`.
struct Call<'a> {
    isolate: *mut PuyIsolate,
    queue: Rc<ReleaseQueue>,
    name: &'static str,
    args: &'a [PuyValue],
    abandon: Option<AbandonToken>,
}

/// A result of the library's own.
struct Scratch(*mut PuyResult);

impl Drop for Scratch {
    fn drop(&mut self) {
        // SAFETY: made by `result_new`, and freed once
        unsafe { (core().result_free)(self.0) }
    }
}

/// The failure of a function there is no way to do yet.
fn not_yet(what: &str) -> HostError {
    HostError::unsupported(format!(
        "{what} is not available to a prebuilt extension yet"
    ))
}

impl<'a> Call<'a> {
    /// # Safety
    ///
    /// The runtime made the call with these.
    unsafe fn new(
        name: &'static str,
        isolate: *mut PuyIsolate,
        args: *const PuyValue,
        count: u32,
    ) -> Call<'a> {
        // SAFETY: what `isolate_start` made, which stays until `isolate_end`; the arguments stay
        // until the function returns
        unsafe {
            let queue = ManuallyDrop::new(Rc::from_raw((*isolate).data.cast::<ReleaseQueue>()));
            Call {
                isolate,
                queue: Rc::clone(&queue),
                name,
                args: slice(args, count.into()),
                abandon: None,
            }
        }
    }

    fn scratch(&self) -> Scratch {
        // SAFETY: the isolate of the call
        Scratch(unsafe { (core().result_new)(self.isolate) })
    }

    /// A reference of the library's own to the value of `r`.
    fn retain(&self, r: u64) -> PasRef {
        // SAFETY: a reference the runtime gave, valid now
        let kept = unsafe { (core().retain)(self.isolate, r) };
        PasRef::from_raw(kept as i64, RefKind::Object, 0, Rc::clone(&self.queue))
    }

    /// Argument `i`, if it is of one of the kinds `kinds`.
    fn arg(&self, i: usize, kinds: &[u32], what: &str) -> Result<&'a PuyValue, PasError> {
        match self.args.get(i) {
            Some(v) if kinds.contains(&v.kind) => Ok(v),
            Some(_) => Err(PasError::new(
                "EInvalidCast",
                format!(
                    "argument {i} of `{}` is not {what} (the declaration and the extension disagree)",
                    self.name
                ),
            )),
            None => Err(PasError::new(
                "EInvalidCast",
                format!("`{}` has no argument {i}", self.name),
            )),
        }
    }

    /// A copy of the value `v` of the runtime.
    ///
    /// # Safety
    ///
    /// It is valid.
    unsafe fn copy(&self, v: &PuyValue) -> Value {
        // SAFETY: the kind says which field is set, and what it points at
        unsafe {
            match v.kind {
                PUY_NOTHING => Value::Nothing,
                PUY_INT => Value::Int(v.u.i),
                PUY_DOUBLE => Value::Float(v.u.f),
                PUY_ASCII => Value::PasString(PasStr::Ascii(bytes(v)).to_pas_string()),
                PUY_UTF16 => Value::PasString(PasString::from_utf16_slice(slice(v.u.units, v.aux))),
                PUY_UTF8 => Value::Str(text(v).to_string()),
                PUY_BYTES => Value::Bytes(bytes(v).to_vec()),
                PUY_RECORD => Value::Record(self.copy_items(v)),
                PUY_ARRAY => Value::Array(self.copy_items(v)),
                PUY_OBJECT => Value::Ref(self.retain(v.aux)),
                PUY_REF => Value::Ref(self.retain(v.u.r#ref)),
                // `PUY_NIL`; no other kind of this revision is given
                _ => Value::Nil,
            }
        }
    }

    /// # Safety
    ///
    /// As [`Call::copy`], of a `PUY_RECORD` or `PUY_ARRAY`.
    unsafe fn copy_items(&self, v: &PuyValue) -> Vec<Value> {
        // SAFETY: the caller's promise
        unsafe {
            slice(v.u.items, v.aux)
                .iter()
                .map(|v| self.copy(v))
                .collect()
        }
    }

    /// How a function of the runtime that returned `status` ended: its value, or its failure.
    fn outcome(&self, status: PuyStatus, result: &Scratch) -> Result<Value, PasError> {
        // SAFETY: a result of this library, not changed while it is read here
        unsafe {
            let outcome = &*(core().result_read)(result.0);
            let owned = |s: PuyStr| String::from_utf8_lossy(slice(s.data, s.len)).into_owned();
            match (status, outcome.error.as_ref()) {
                (PUY_OK, _) => Ok(self.copy(&outcome.value)),
                (PUY_RAISE, Some(e)) => Err(PasError::Raise {
                    class: owned(e.class_name).into(),
                    message: owned(e.message),
                    extra: match e.extra {
                        PUY_EXTRA_CODE => ErrorExtra::Int(e.code),
                        PUY_EXTRA_VALUE => ErrorExtra::Str(owned(e.value)),
                        PUY_EXTRA_HOST => ErrorExtra::Host {
                            code: e.code,
                            kind: e.io_kind,
                        },
                        _ => ErrorExtra::None,
                    },
                }),
                (PUY_RERAISE, _) => match self.copy(&outcome.value) {
                    Value::Ref(r) => Err(PasError::Pascal(r)),
                    _ => Err(PasError::Halt),
                },
                (PUY_FATAL, Some(e)) => Err(PasError::Fatal {
                    message: owned(e.message),
                }),
                (PUY_REFUSED, _) => Err(PasError::invalid_operation(
                    "the runtime does not allow this call here",
                )),
                // `PUY_HALT`: the runtime goes on with it, whatever the body returns
                _ => Err(PasError::Halt),
            }
        }
    }
}

impl Vm for Call<'_> {
    fn arg_count(&self) -> usize {
        self.args.len()
    }

    fn arg_int(&self, i: usize) -> Result<i64, PasError> {
        let v = self.arg(i, &[PUY_INT], "an ordinal")?;
        // SAFETY: the field of the kind
        Ok(unsafe { v.u.i })
    }

    fn arg_float(&self, i: usize) -> Result<f64, PasError> {
        let v = self.arg(i, &[PUY_DOUBLE], "a real")?;
        // SAFETY: the field of the kind
        Ok(unsafe { v.u.f })
    }

    fn arg_str(&self, i: usize) -> Result<PasStr<'_>, PasError> {
        let v = self.arg(i, &[PUY_ASCII, PUY_UTF16], "a string")?;
        // SAFETY: an argument, valid until the function returns, by its kind
        Ok(unsafe {
            if v.kind == PUY_ASCII {
                PasStr::Ascii(bytes(v))
            } else {
                PasStr::Utf16(slice(v.u.units, v.aux))
            }
        })
    }

    fn arg_utf8(&self, i: usize) -> Result<Cow<'_, str>, PasError> {
        let v = self.arg(i, &[PUY_ASCII, PUY_UTF16, PUY_UTF8], "a string")?;
        // SAFETY: as in `arg_str`
        Ok(unsafe {
            if v.kind == PUY_UTF16 {
                Cow::Owned(PasStr::Utf16(slice(v.u.units, v.aux)).to_string())
            } else {
                Cow::Borrowed(text(v))
            }
        })
    }

    fn arg_bytes(&self, i: usize) -> Result<Cow<'_, [u8]>, PasError> {
        let v = self.arg(i, &[PUY_BYTES], "a TBytes")?;
        // SAFETY: as in `arg_str`
        Ok(Cow::Borrowed(unsafe { bytes(v) }))
    }

    fn arg_value(&self, i: usize) -> Result<Value, PasError> {
        let v = self.arg(
            i,
            &[
                PUY_INT, PUY_DOUBLE, PUY_ASCII, PUY_UTF16, PUY_UTF8, PUY_BYTES, PUY_RECORD,
                PUY_ARRAY,
            ],
            "a value that is copied",
        )?;
        // SAFETY: an argument is valid
        Ok(unsafe { self.copy(v) })
    }

    fn arg_object(&mut self, i: usize) -> Result<Option<ObjectArg>, PasError> {
        let v = self.arg(i, &[PUY_OBJECT, PUY_REF, PUY_NIL], "an instance")?;
        match v.kind {
            PUY_NIL => Ok(None),
            PUY_OBJECT => {
                // SAFETY: a pointer `Given::value` made, which the runtime keeps while the
                // function runs
                let value = unsafe { Rc::clone(&*v.u.object.cast::<Object>()) };
                Ok(Some((value, self.retain(v.aux))))
            }
            _ => Err(PasError::new(
                "EInvalidCast",
                "the instance holds no value of the extension",
            )),
        }
    }

    fn arg_ref(&mut self, i: usize) -> Result<Option<PasRef>, PasError> {
        let v = self.arg(i, &[PUY_OBJECT, PUY_REF, PUY_NIL], "a managed value")?;
        // SAFETY: the field of the kind
        Ok(match v.kind {
            PUY_NIL => None,
            PUY_OBJECT => Some(self.retain(v.aux)),
            _ => Some(self.retain(unsafe { v.u.r#ref })),
        })
    }

    fn object_ref_count(&self, handle: i64) -> u32 {
        // SAFETY: a reference the library holds
        unsafe { (core().ref_count)(self.isolate, handle as u64) }
    }

    fn wall_clock(&mut self) -> Option<i64> {
        let mut nanos = 0;
        // SAFETY: the isolate of the call, and a place for the time
        let has = unsafe { (core().wall_clock)(self.isolate, &raw mut nanos) };
        (has != 0).then_some(nanos)
    }

    fn random_fill(&mut self, buf: &mut [u8]) -> Result<(), PasError> {
        let result = self.scratch();
        // SAFETY: the bytes to fill
        let status = unsafe {
            (core().random_fill)(
                self.isolate,
                buf.as_mut_ptr().cast(),
                buf.len() as u64,
                result.0,
            )
        };
        self.outcome(status, &result).map(|_| ())
    }

    fn env_var(&mut self, name: &str) -> Result<Option<String>, PasError> {
        let result = self.scratch();
        let name = str_of(name);
        // SAFETY: a text that is there during the call
        let status = unsafe { (core().env_get)(self.isolate, &raw const name, result.0) };
        Ok(self.outcome(status, &result)?.into_string())
    }

    fn set_env_var(&mut self, name: &str, value: Option<&str>) -> Result<(), PasError> {
        let result = self.scratch();
        let name = str_of(name);
        let value = value.map(str_of);
        let value = value.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        // SAFETY: as in `env_var`
        let status = unsafe { (core().env_set)(self.isolate, &raw const name, value, result.0) };
        self.outcome(status, &result).map(|_| ())
    }

    fn env_vars(&mut self) -> Result<Vec<(String, String)>, PasError> {
        let result = self.scratch();
        // SAFETY: the isolate of the call
        let status = unsafe { (core().env_list)(self.isolate, result.0) };
        let Value::Array(vars) = self.outcome(status, &result)? else {
            return Ok(Vec::new());
        };
        Ok(vars
            .into_iter()
            .filter_map(|v| {
                let Value::Record(v) = v else { return None };
                let mut v = v.into_iter().map(Value::into_string);
                Some((v.next()??, v.next()??))
            })
            .collect())
    }

    fn offload(&mut self, _: Box<dyn FnOnce() + Send>) -> HostFuture<()> {
        puy_host::ready(Err(not_yet("running work on another thread")))
    }

    fn lane(&mut self) -> Result<Box<dyn puy_host::Lane>, PasError> {
        Err(not_yet("a serial worker").into())
    }

    fn log_enabled(&mut self, level: LogLevel, logger: &str) -> bool {
        let logger = str_of(logger);
        // SAFETY: as in `env_var`
        unsafe { (core().log_enabled)(self.isolate, level_of(level), &raw const logger) != 0 }
    }

    fn log(&mut self, record: LogRecord) {
        let mut groups = Vec::new();
        let fields = log_fields(&record.fields, &mut groups);
        let shown = PuyLogRecord {
            size: size_of::<PuyLogRecord>() as u32,
            level: level_of(record.level),
            logger: str_of(&record.logger),
            message: str_of(&record.message),
            fields: fields.as_ptr(),
            field_count: fields.len() as u32,
            reserved: 0,
        };
        // SAFETY: a record that is there during the call, which copies it
        unsafe { (core().log)(self.isolate, &raw const shown) };
    }

    fn call(&mut self, f: &PasRef, args: Vec<Value>) -> Result<Value, PasError> {
        let mut given = Given::default();
        let shown = args
            .iter()
            .map(|v| given.value(v, false))
            .collect::<Result<Vec<_>, _>>()?;
        let result = self.scratch();
        // SAFETY: a reference the library holds, and values that are there during the call, which
        // copies them
        let status = unsafe {
            (core().call)(
                self.isolate,
                f.raw().0 as u64,
                shown.as_ptr(),
                shown.len() as u32,
                result.0,
            )
        };
        self.outcome(status, &result)
    }

    fn spawn_call(&mut self, _: &PasRef, _: Vec<Value>, _: bool) -> TaskCall {
        TaskCall::failed(not_yet("starting a task").into())
    }

    fn abandon_token(&mut self) -> AbandonToken {
        self.abandon.get_or_insert_with(AbandonToken::new).clone()
    }

    // The function table `task` will take it (`docs/spec/c-abi.md` 10)
    fn set_wait_target(&mut self, _: String) {}
}

fn level_of(level: LogLevel) -> u32 {
    match level {
        LogLevel::Trace => PUY_LOG_TRACE,
        LogLevel::Debug => PUY_LOG_DEBUG,
        LogLevel::Info => PUY_LOG_INFO,
        LogLevel::Warn => PUY_LOG_WARN,
        LogLevel::Error => PUY_LOG_ERROR,
    }
}

/// The fields as the ABI has them; those of groups are kept in `groups`.
fn log_fields(fields: &LogFields, groups: &mut Vec<Vec<PuyLogField>>) -> Vec<PuyLogField> {
    fields
        .0
        .iter()
        .map(|f| {
            let (kind, u, len) = match &f.value {
                LogValue::Null => (PUY_FIELD_NULL, PuyLogFieldData { i: 0 }, 0),
                LogValue::Bool(b) => (PUY_FIELD_BOOL, PuyLogFieldData { i: i64::from(*b) }, 0),
                LogValue::Int(i) => (PUY_FIELD_INT, PuyLogFieldData { i: *i }, 0),
                LogValue::UInt(n) => (PUY_FIELD_UINT, PuyLogFieldData { n: *n }, 0),
                LogValue::Float(f) => (PUY_FIELD_DOUBLE, PuyLogFieldData { f: *f }, 0),
                LogValue::Str(s) => (
                    PUY_FIELD_TEXT,
                    PuyLogFieldData { text: s.as_ptr() },
                    s.len() as u64,
                ),
                LogValue::Group(g) => {
                    let inner = log_fields(g, groups);
                    let shown = PuyLogFieldData {
                        fields: inner.as_ptr(),
                    };
                    let len = inner.len() as u64;
                    groups.push(inner);
                    (PUY_FIELD_GROUP, shown, len)
                }
            };
            PuyLogField {
                key: str_of(&f.key),
                kind,
                reserved: 0,
                u,
                len,
            }
        })
        .collect()
}

/// Calls the body of a synchronous function.
///
/// # Safety
///
/// Called by the runtime as a [`PuyFunction`].
pub unsafe fn sync(
    name: &'static str,
    body: SyncFn,
    isolate: *mut PuyIsolate,
    args: *const PuyValue,
    count: u32,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: the caller's promise
    unsafe {
        let mut call = Call::new(name, isolate, args, count);
        finish(result, body(&mut CallCtx::new(&mut call)))
    }
}

/// The work a suspendable function gave back.
struct Work {
    future: ExtFuture,
    abandon: Option<AbandonToken>,
}

/// Calls the body of a suspendable function: its future is the state of a wait.
///
/// # Safety
///
/// As [`sync`].
pub unsafe fn suspendable(
    name: &'static str,
    body: AsyncFn,
    isolate: *mut PuyIsolate,
    args: *const PuyValue,
    count: u32,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: the caller's promise
    unsafe {
        let mut call = Call::new(name, isolate, args, count);
        let future = match body(&mut CallCtx::new(&mut call)) {
            Ok(future) => future,
            Err(e) => return finish(result, Err(e)),
        };
        let work = Box::new(Work {
            future,
            abandon: call.abandon.take(),
        });
        let wait = PuyWait {
            size: size_of::<PuyWait>() as u32,
            reserved: 0,
            state: Box::into_raw(work).cast(),
            poll: Some(work_poll),
            drop: Some(work_drop),
            abandoned: Some(work_abandoned),
        };
        (core().result_wait)(result, &raw const wait);
        PUY_PENDING
    }
}

unsafe extern "C" fn work_poll(
    _: *mut PuyIsolate,
    state: *mut c_void,
    waker: *const PuyWaker,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: the state `suspendable` made, which only the runtime uses, one call at a time; the
    // waker stays until this returns, and so does the one made of it, which owns nothing
    unsafe {
        let work = &mut *state.cast::<Work>();
        let waker = ManuallyDrop::new(Waker::from_raw(RawWaker::new(waker.cast(), &LENT_WAKER)));
        match work.future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(r) => finish(result, r),
            Poll::Pending => PUY_PENDING,
        }
    }
}

unsafe extern "C" fn work_drop(_: *mut PuyIsolate, state: *mut c_void) {
    // SAFETY: the state `suspendable` made, dropped once
    drop(unsafe { Box::from_raw(state.cast::<Work>()) });
}

unsafe extern "C" fn work_abandoned(_: *mut PuyIsolate, state: *mut c_void) {
    // SAFETY: as in `work_poll`
    if let Some(token) = unsafe { &(*state.cast::<Work>()).abandon } {
        token.abandon();
    }
}

// ---- Wakers ----

/// A waker of the runtime lent to a `poll`: the data is the [`PuyWaker`] itself.
static LENT_WAKER: RawWakerVTable =
    RawWakerVTable::new(waker_clone, waker_wake_by_ref, waker_wake_by_ref, |_| {});
/// A copy, in a box of its own.
static WAKER: RawWakerVTable = RawWakerVTable::new(
    waker_clone,
    |data| {
        // SAFETY: the functions below, in the place of the one that takes the waker
        unsafe {
            waker_wake_by_ref(data);
            waker_drop(data);
        }
    },
    waker_wake_by_ref,
    waker_drop,
);

/// The waker behind the data of one of the two.
///
/// # Safety
///
/// It is that.
unsafe fn waker_of<'a>(data: *const ()) -> (&'a PuyWaker, &'a PuyWakerFunctions) {
    // SAFETY: the caller's promise; the functions stay until the process ends
    unsafe {
        let waker = &*data.cast::<PuyWaker>();
        (waker, &*waker.functions)
    }
}

const NO_NULL: &str = "the functions of a waker are never NULL";

unsafe fn waker_clone(data: *const ()) -> RawWaker {
    // SAFETY: called by a `Waker` made here, from any thread, as the ABI allows
    unsafe {
        let (waker, functions) = waker_of(data);
        let copy = Box::new(PuyWaker {
            data: functions.clone.expect(NO_NULL)(waker.data),
            functions: waker.functions,
        });
        RawWaker::new(Box::into_raw(copy).cast_const().cast(), &WAKER)
    }
}

unsafe fn waker_wake_by_ref(data: *const ()) {
    // SAFETY: as in `waker_clone`
    unsafe {
        let (waker, functions) = waker_of(data);
        functions.wake.expect(NO_NULL)(waker.data);
    }
}

unsafe fn waker_drop(data: *const ()) {
    // SAFETY: a copy `waker_clone` made, dropped once
    unsafe {
        let copy = Box::from_raw(data.cast_mut().cast::<PuyWaker>());
        waker_of(data).1.drop.expect(NO_NULL)(copy.data);
    }
}
