//! The side of a shared library of the C ABI (`docs/spec/c-abi.md`): what makes the extensions
//! of a crate its registration table, calls their bodies, and gives them a [`CallCtx`] that goes
//! through the function tables in place of the VM. Used by [`export!`](crate::export) and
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
use std::pin::Pin;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::task::{Context, Poll};

use puy_ext_abi::*;
pub use puy_ext_abi::{PuyExtension, PuyIsolate, PuyResult, PuyRuntime, PuyStatus, PuyValue};

use crate::{
    AbandonToken, AsyncFn, CallCtx, ErrorExtra, ExtFuture, Extension, FileOp, FileRequest, Job,
    JobFuture, LaneOf, LogFields, LogLevel, LogRecord, LogValue, NumberSlice, Numbers, ObjectArg,
    PasError, PasRef, PasStr, PasString, RefKind, ReleaseQueue, SyncFn, TaskCall, Value, Vm, copy,
};

// ---- The function table and the memory ----

/// The function table `core`, once the entry point was called.
static CORE: AtomicPtr<PuyCore> = AtomicPtr::new(null_mut());
/// The function table `task`.
static TASK: AtomicPtr<PuyTask> = AtomicPtr::new(null_mut());
/// The function table `file`: NULL in a library whose units do not use files.
static FILES: AtomicPtr<PuyFiles> = AtomicPtr::new(null_mut());

fn table() -> Option<&'static PuyCore> {
    // SAFETY: NULL, or the table of the runtime, which stays until the process ends
    unsafe { CORE.load(Ordering::Acquire).as_ref() }
}

fn core() -> &'static PuyCore {
    table().expect("the runtime calls the library only after it gave the table")
}

fn task() -> &'static PuyTask {
    // SAFETY: as in `table`
    unsafe { TASK.load(Ordering::Acquire).as_ref() }
        .expect("the runtime calls the library only after it gave the tables")
}

/// The allocator of the library: the runtime's, so that the memory counts as the program's
/// (`docs/spec/c-abi.md` 7), and [`early`] before the entry point was called.
///
/// A refusal is returned under the mark of [`fallible`](crate::fallible), which is the library's
/// own (the runtime does not see it), and ends the process with F0003 elsewhere. The mark is read
/// only after a refusal: reading it takes a call in a library.
pub struct Allocator;

// SAFETY: the runtime's functions keep the contract of `GlobalAlloc`, and a block of `early` is
// told by its address
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some(core) = table() else {
            return early::alloc(layout);
        };
        let (size, align) = (layout.size() as u64, layout.align() as u64);
        // SAFETY: a size and an alignment of a `Layout`
        unsafe {
            let block = (core.mem_try_alloc)(size, align);
            if block.is_null() && !puy_host::alloc::in_fallible() {
                return (core.mem_alloc)(size, align).cast();
            }
            block.cast()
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
            let core = core();
            let (old, align) = (layout.size() as u64, layout.align() as u64);
            let new = new_size as u64;
            // SAFETY: as in `dealloc`; a refusal leaves the block as it was
            return unsafe {
                let grown = (core.mem_try_realloc)(block.cast(), old, align, new);
                if grown.is_null() && !puy_host::alloc::in_fallible() {
                    (core.mem_realloc)(block.cast(), old, align, new).cast()
                } else {
                    grown.cast()
                }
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
    let give = |name: &str, revision| {
        let name = str_of(name);
        // SAFETY: the function of the runtime
        unsafe { ((*runtime).table)(runtime, &raw const name, revision) }.cast_mut()
    };
    // The tables of these names and revisions are a `PuyCore`, a `PuyTask` and a `PuyFiles`
    TASK.store(
        give(PUY_TASK_NAME, PUY_TASK_REVISION).cast(),
        Ordering::Release,
    );
    let core = give(PUY_CORE_NAME, PUY_CORE_REVISION);
    CORE.store(core.cast(), Ordering::Release);
    if !core.is_null() {
        // The library has a `std` of its own, whose panics the runtime's hook does not see
        std::panic::set_hook(Box::new(|info| fatal(&crate::panic_message(info))));
    }
    // Without a table the runtime reads which ones are asked for, and refuses the library
    let extensions = EXTENSIONS.get_or_init(extensions);
    let units: Vec<PuyUnit> = extensions.iter().map(|e| unit(e)).collect();
    let mut tables = vec![
        (PUY_CORE_NAME, PUY_CORE_REVISION),
        (PUY_TASK_NAME, PUY_TASK_REVISION),
    ];
    if extensions
        .iter()
        .any(|e| crate::files::uses_files(e.source))
    {
        let files = give(PUY_FILE_NAME, PUY_FILE_REVISION);
        FILES.store(files.cast(), Ordering::Release);
        tables.push((PUY_FILE_NAME, PUY_FILE_REVISION));
    }
    let tables: Vec<PuyTableUse> = tables
        .into_iter()
        .map(|(name, revision)| PuyTableUse {
            name: str_of(name),
            revision,
            reserved: 0,
        })
        .collect();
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

/// The numbers of a `PUY_INT32S` to `PUY_DOUBLES`, or `None` for a value of another kind.
///
/// # Safety
///
/// As [`bytes`].
unsafe fn numbers<'a>(v: &PuyValue) -> Option<NumberSlice<'a>> {
    // SAFETY: the caller's promise; the reals are read by their bits, of the same size and
    // alignment
    unsafe {
        Some(match v.kind {
            PUY_INT32S => NumberSlice::Int32(slice(v.u.int32s, v.aux)),
            PUY_UINT32S => NumberSlice::UInt32(slice(v.u.uint32s, v.aux)),
            PUY_INT64S => NumberSlice::Int(slice(v.u.int64s, v.aux)),
            PUY_SINGLES => NumberSlice::Single(slice(v.u.singles.cast(), v.aux)),
            PUY_DOUBLES => NumberSlice::Double(slice(v.u.doubles.cast(), v.aux)),
            _ => return None,
        })
    }
}

/// The values given to the runtime, and the memory they point at.
#[derive(Default)]
struct Given {
    /// Moving a `Vec` leaves its items where they are.
    items: Vec<Vec<PuyValue>>,
    /// Numbers of the types without a kind of their own.
    widened: Vec<Vec<i64>>,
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
            Value::Numbers(n) => self.numbers(n),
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

    fn numbers(&mut self, n: &Numbers) -> PuyValue {
        // The pointers of the kinds are the same: to numbers of the type of the `Vec`, or of the
        // other type of the same bits (`UInt64`)
        fn shown<T>(kind: u32, n: &[T]) -> PuyValue {
            PuyValue {
                u: PuyValueData {
                    bytes: n.as_ptr().cast(),
                },
                aux: n.len() as u64,
                ..empty(kind)
            }
        }
        let wide: Vec<i64> = match n {
            Numbers::I32(v) => return shown(PUY_INT32S, v),
            Numbers::U32(v) => return shown(PUY_UINT32S, v),
            Numbers::I64(v) => return shown(PUY_INT64S, v),
            Numbers::U64(v) => return shown(PUY_INT64S, v),
            Numbers::F32(v) => return shown(PUY_SINGLES, v),
            Numbers::F64(v) => return shown(PUY_DOUBLES, v),
            Numbers::I8(v) => v.iter().map(|&x| x.into()).collect(),
            Numbers::I16(v) => v.iter().map(|&x| x.into()).collect(),
            Numbers::U16(v) => v.iter().map(|&x| x.into()).collect(),
        };
        let given = shown(PUY_INT64S, &wide);
        self.widened.push(wide);
        given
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

/// The isolate a call or a wait is in.
struct Isolate {
    raw: *mut PuyIsolate,
    queue: Rc<ReleaseQueue>,
}

/// A result of the library's own.
struct Scratch(*mut PuyResult);

impl Drop for Scratch {
    fn drop(&mut self) {
        // SAFETY: made by `result_new`, and freed once
        unsafe { (core().result_free)(self.0) }
    }
}

/// The failure of a function called where the runtime does not allow it.
fn refused() -> PasError {
    PasError::invalid_operation("the runtime does not allow this call here")
}

impl Isolate {
    /// The isolate of `queue`, unless it ended.
    fn of(queue: &Rc<ReleaseQueue>) -> Option<Isolate> {
        let raw = queue.link.isolate.get();
        (!raw.is_null()).then(|| Isolate {
            raw,
            queue: Rc::clone(queue),
        })
    }

    fn scratch(&self) -> Scratch {
        // SAFETY: the isolate has not ended
        Scratch(unsafe { (core().result_new)(self.raw) })
    }

    /// A reference of the library's own to the value of `r`.
    fn retain(&self, r: u64) -> PasRef {
        // SAFETY: a reference the runtime gave, valid now
        let kept = unsafe { (core().retain)(self.raw, r) };
        PasRef::from_raw(kept as i64, RefKind::Object, 0, Rc::clone(&self.queue))
    }

    /// A copy of the value `v` of the runtime (`EOutOfMemory` when there is no memory for it).
    ///
    /// # Safety
    ///
    /// It is valid.
    unsafe fn copy(&self, v: &PuyValue) -> Result<Value, PasError> {
        // SAFETY: the kind says which field is set, and what it points at
        unsafe {
            Ok(match v.kind {
                PUY_NOTHING => Value::Nothing,
                PUY_INT => Value::Int(v.u.i),
                PUY_DOUBLE => Value::Float(v.u.f),
                PUY_ASCII => Value::PasString(PasStr::Ascii(bytes(v)).try_to_pas_string()?),
                PUY_UTF16 => {
                    Value::PasString(PasString::try_from_utf16_slice(slice(v.u.units, v.aux))?)
                }
                PUY_UTF8 => Value::Str(copy::copied_str(text(v))?),
                PUY_BYTES => Value::Bytes(copy::copied_slice(bytes(v))?),
                PUY_RECORD => Value::Record(self.copy_items(v)?),
                PUY_ARRAY => Value::Array(self.copy_items(v)?),
                PUY_OBJECT => Value::Ref(self.retain(v.aux)),
                PUY_REF => Value::Ref(self.retain(v.u.r#ref)),
                // `PUY_NIL`; no other kind of this revision is given
                _ => match numbers(v) {
                    Some(n) => Value::Array(n.to_values()?),
                    None => Value::Nil,
                },
            })
        }
    }

    /// # Safety
    ///
    /// As [`Isolate::copy`], of a `PUY_RECORD` or `PUY_ARRAY`.
    unsafe fn copy_items(&self, v: &PuyValue) -> Result<Vec<Value>, PasError> {
        // SAFETY: the caller's promise
        unsafe { copy::converted(slice(v.u.items, v.aux).iter().map(|v| self.copy(v))) }
    }

    /// How a function of the runtime that returned `status` ended: its value, or its failure.
    fn outcome(&self, status: PuyStatus, result: &Scratch) -> Result<Value, PasError> {
        // SAFETY: a result of this library, not changed while it is read here
        unsafe {
            let outcome = &*(core().result_read)(result.0);
            let owned = |s: PuyStr| String::from_utf8_lossy(slice(s.data, s.len)).into_owned();
            match (status, outcome.error.as_ref()) {
                (PUY_OK, _) => self.copy(&outcome.value),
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
                (PUY_RERAISE, _) => match self.copy(&outcome.value)? {
                    Value::Ref(r) => Err(PasError::Pascal(r)),
                    _ => Err(PasError::Halt),
                },
                (PUY_FATAL, Some(e)) => Err(PasError::Fatal {
                    message: owned(e.message),
                }),
                (PUY_REFUSED, _) => Err(refused()),
                // `PUY_HALT`: the runtime goes on with it, whatever the body returns
                _ => Err(PasError::Halt),
            }
        }
    }
}

/// What a body sees of the VM: the arguments of the call, and the function tables.
struct Call<'a> {
    isolate: Isolate,
    name: &'static str,
    args: &'a [PuyValue],
    abandon: Option<AbandonToken>,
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
                isolate: Isolate {
                    raw: isolate,
                    queue: Rc::clone(&queue),
                },
                name,
                args: slice(args, count.into()),
                abandon: None,
            }
        }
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
                Cow::Owned(copy::utf8(PasStr::Utf16(slice(v.u.units, v.aux)))?)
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

    fn arg_numbers(&self, i: usize) -> Result<Option<NumberSlice<'_>>, PasError> {
        // SAFETY: an argument, valid until the function returns
        Ok(self.args.get(i).and_then(|v| unsafe { numbers(v) }))
    }

    fn arg_value(&self, i: usize) -> Result<Value, PasError> {
        let v = self.arg(
            i,
            &[
                PUY_INT,
                PUY_DOUBLE,
                PUY_ASCII,
                PUY_UTF16,
                PUY_UTF8,
                PUY_BYTES,
                PUY_RECORD,
                PUY_ARRAY,
                PUY_INT32S,
                PUY_UINT32S,
                PUY_INT64S,
                PUY_SINGLES,
                PUY_DOUBLES,
            ],
            "a value that is copied",
        )?;
        // SAFETY: an argument is valid
        unsafe { self.isolate.copy(v) }
    }

    fn arg_object(&mut self, i: usize) -> Result<Option<ObjectArg>, PasError> {
        let v = self.arg(i, &[PUY_OBJECT, PUY_REF, PUY_NIL], "an instance")?;
        match v.kind {
            PUY_NIL => Ok(None),
            PUY_OBJECT => {
                // SAFETY: a pointer `Given::value` made, which the runtime keeps while the
                // function runs
                let value = unsafe { Rc::clone(&*v.u.object.cast::<Object>()) };
                Ok(Some((value, self.isolate.retain(v.aux))))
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
            PUY_OBJECT => Some(self.isolate.retain(v.aux)),
            _ => Some(self.isolate.retain(unsafe { v.u.r#ref })),
        })
    }

    fn object_ref_count(&self, handle: i64) -> u32 {
        // SAFETY: a reference the library holds
        unsafe { (core().ref_count)(self.isolate.raw, handle as u64) }
    }

    fn wall_clock(&mut self) -> Option<i64> {
        let mut nanos = 0;
        // SAFETY: the isolate of the call, and a place for the time
        let has = unsafe { (core().wall_clock)(self.isolate.raw, &raw mut nanos) };
        (has != 0).then_some(nanos)
    }

    fn random_fill(&mut self, buf: &mut [u8]) -> Result<(), PasError> {
        let result = self.isolate.scratch();
        // SAFETY: the bytes to fill
        let status = unsafe {
            (core().random_fill)(
                self.isolate.raw,
                buf.as_mut_ptr().cast(),
                buf.len() as u64,
                result.0,
            )
        };
        self.isolate.outcome(status, &result).map(|_| ())
    }

    fn env_var(&mut self, name: &str) -> Result<Option<String>, PasError> {
        let result = self.isolate.scratch();
        let name = str_of(name);
        // SAFETY: a text that is there during the call
        let status = unsafe { (core().env_get)(self.isolate.raw, &raw const name, result.0) };
        Ok(self.isolate.outcome(status, &result)?.into_string())
    }

    fn set_env_var(&mut self, name: &str, value: Option<&str>) -> Result<(), PasError> {
        let result = self.isolate.scratch();
        let name = str_of(name);
        let value = value.map(str_of);
        let value = value.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        // SAFETY: as in `env_var`
        let status =
            unsafe { (core().env_set)(self.isolate.raw, &raw const name, value, result.0) };
        self.isolate.outcome(status, &result).map(|_| ())
    }

    fn env_vars(&mut self) -> Result<Vec<(String, String)>, PasError> {
        let result = self.isolate.scratch();
        // SAFETY: the isolate of the call
        let status = unsafe { (core().env_list)(self.isolate.raw, result.0) };
        let Value::Array(vars) = self.isolate.outcome(status, &result)? else {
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

    fn offload(&mut self, job: Job) -> JobFuture {
        // SAFETY: the isolate of the call, and a job that is there during it
        hand_over(job, &self.isolate.queue, |job| unsafe {
            (task().offload)(self.isolate.raw, job)
        })
    }

    fn lane(&mut self) -> Result<LaneOf, PasError> {
        let result = self.isolate.scratch();
        let mut lane = null_mut();
        // SAFETY: the isolate of the call, and a place for the lane
        let status = unsafe { (task().lane_new)(self.isolate.raw, &raw mut lane, result.0) };
        self.isolate.outcome(status, &result)?;
        Ok(RuntimeLane {
            lane,
            queue: Rc::clone(&self.isolate.queue),
        })
    }

    fn log_enabled(&mut self, level: LogLevel, logger: &str) -> bool {
        let logger = str_of(logger);
        // SAFETY: as in `env_var`
        unsafe { (core().log_enabled)(self.isolate.raw, level_of(level), &raw const logger) != 0 }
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
        unsafe { (core().log)(self.isolate.raw, &raw const shown) };
    }

    fn call(&mut self, f: &PasRef, args: Vec<Value>) -> Result<Value, PasError> {
        let mut given = Given::default();
        let shown = args
            .iter()
            .map(|v| given.value(v, false))
            .collect::<Result<Vec<_>, _>>()?;
        let result = self.isolate.scratch();
        // SAFETY: a reference the library holds, and values that are there during the call, which
        // copies them
        let status = unsafe {
            (core().call)(
                self.isolate.raw,
                f.raw().0 as u64,
                shown.as_ptr(),
                shown.len() as u32,
                result.0,
            )
        };
        self.isolate.outcome(status, &result)
    }

    fn spawn_call(&mut self, f: &PasRef, args: Vec<Value>, detached: bool) -> TaskCall {
        spawn(&self.isolate.queue, f, &args, detached)
    }

    fn queue(&self) -> Rc<ReleaseQueue> {
        Rc::clone(&self.isolate.queue)
    }

    fn abandon_token(&mut self) -> AbandonToken {
        self.abandon.get_or_insert_with(AbandonToken::new).clone()
    }

    fn set_wait_target(&mut self, target: String) {
        let target = str_of(&target);
        // SAFETY: as in `env_var`
        unsafe { (task().set_wait_target)(self.isolate.raw, &raw const target) };
    }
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
    // waker and the result stay until this returns
    unsafe {
        let work = &mut *state.cast::<Work>();
        let polled = wakers::with_lent(waker, |waker| {
            work.future.as_mut().poll(&mut Context::from_waker(waker))
        });
        match polled {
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

// ---- Tasks and work on other threads ----

/// Starts a task that calls `f` with `args`.
pub(crate) fn spawn(
    queue: &Rc<ReleaseQueue>,
    f: &PasRef,
    args: &[Value],
    detached: bool,
) -> TaskCall {
    let start = || {
        let isolate = Isolate::of(queue).ok_or_else(refused)?;
        let mut given = Given::default();
        let shown = args
            .iter()
            .map(|v| given.value(v, false))
            .collect::<Result<Vec<_>, _>>()?;
        let flags = if detached { PUY_SPAWN_DETACHED } else { 0 };
        // SAFETY: the isolate has not ended, a reference the library holds, and values that are
        // there during the call, which copies them
        let wait = unsafe {
            (task().spawn)(
                isolate.raw,
                f.raw().0 as u64,
                shown.as_ptr(),
                shown.len() as u32,
                flags,
            )
        };
        // SAFETY: the wait the runtime returned
        unsafe { RuntimeWait::new(wait, queue) }.ok_or_else(refused)
    };
    start().map_or_else(TaskCall::failed, TaskCall::runtime)
}

/// Starts an operation on files.
pub(crate) fn start_file(
    queue: &Rc<ReleaseQueue>,
    request: &FileRequest,
) -> Result<RuntimeWait, PasError> {
    let isolate = Isolate::of(queue).ok_or_else(refused)?;
    let i = isolate.raw;
    // SAFETY: as in `table`
    let files =
        unsafe { FILES.load(Ordering::Acquire).as_ref() }.ok_or_else(crate::files::not_served)?;
    let file = request.file.as_ref().map_or(0, |f| f.raw().0 as u64);
    let (path, dest) = (str_of(&request.path), str_of(&request.dest));
    let (path, dest) = (&raw const path, &raw const dest);
    let (bytes, len) = (
        request.bytes.as_ptr().cast::<c_void>(),
        request.bytes.len() as u64,
    );
    let (number, second) = (request.number, request.second);
    // SAFETY: the isolate has not ended, a reference the library holds, and texts and bytes that are
    // there during the call, which copies them
    let wait = unsafe {
        match request.op {
            FileOp::Open => (files.open)(i, path, number as u32),
            FileOp::Read => (files.read)(i, file, number as u64),
            FileOp::Write => (files.write)(i, file, bytes, len),
            FileOp::Seek => (files.seek)(i, file, number, second as u32),
            FileOp::Size => (files.file_size)(i, file),
            FileOp::SetSize => (files.set_size)(i, file, number as u64),
            FileOp::Flush => (files.flush)(i, file),
            FileOp::Close => (files.close)(i, file),
            FileOp::ReadAll => (files.read_all)(i, path),
            FileOp::WriteAll => (files.write_all)(i, path, bytes, len),
            FileOp::Info => (files.info)(i, path, number as u32),
            FileOp::List => (files.list)(i, path),
            FileOp::CreateDir => (files.create_dir)(i, path, number as u32),
            FileOp::RemoveDir => (files.remove_dir)(i, path),
            FileOp::RemoveFile => (files.remove_file)(i, path),
            FileOp::Rename => (files.rename)(i, path, dest),
            FileOp::Copy => (files.copy)(i, path, dest),
            FileOp::SetTime => (files.set_time)(i, path, number as u32, second),
            FileOp::SetReadOnly => (files.set_read_only)(i, path, number as u32),
            FileOp::Canonicalize => (files.canonicalize)(i, path),
        }
    };
    // SAFETY: the wait the runtime returned
    unsafe { RuntimeWait::new(wait, queue) }.ok_or_else(refused)
}

/// Work the runtime does: a wait it returned.
pub struct RuntimeWait {
    wait: *const PuyWait,
    queue: Rc<ReleaseQueue>,
}

impl RuntimeWait {
    /// `None` when the runtime did not take the work.
    ///
    /// # Safety
    ///
    /// The runtime returned `wait`: NULL, or a wait that is the library's now.
    unsafe fn new(wait: *const PuyWait, queue: &Rc<ReleaseQueue>) -> Option<RuntimeWait> {
        (!wait.is_null()).then(|| RuntimeWait {
            wait,
            queue: Rc::clone(queue),
        })
    }

    pub(crate) fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Result<Value, PasError>> {
        let Some(isolate) = Isolate::of(&self.queue) else {
            return Poll::Ready(Err(refused()));
        };
        let result = isolate.scratch();
        let waker = wakers::lend(cx.waker());
        // SAFETY: a wait of the runtime, there until it is dropped; the waker and the result are
        // there until this returns
        let status = unsafe {
            let poll = (*self.wait).poll.expect(NO_NULL);
            poll(isolate.raw, (*self.wait).state, &raw const waker, result.0)
        };
        if status == PUY_PENDING {
            return Poll::Pending;
        }
        Poll::Ready(isolate.outcome(status, &result))
    }
}

impl Drop for RuntimeWait {
    fn drop(&mut self) {
        // SAFETY: a wait of the runtime, dropped once: also after the isolate ended, which the
        // runtime does not read
        unsafe {
            let drop = (*self.wait).drop.expect(NO_NULL);
            drop(self.queue.link.isolate.get(), (*self.wait).state);
        }
    }
}

const NO_NULL: &str = "a wait of the runtime has its functions";

/// Gives `job` to the runtime through `give`, which returns the wait for it.
fn hand_over(
    job: Job,
    queue: &Rc<ReleaseQueue>,
    give: impl FnOnce(*const PuyJob) -> *const PuyWait,
) -> JobWait {
    let data = Box::into_raw(Box::new(Some(job))).cast();
    let job = PuyJob {
        size: size_of::<PuyJob>() as u32,
        reserved: 0,
        data,
        run: Some(job_run),
        drop: Some(job_drop),
    };
    let wait = give(&raw const job);
    // SAFETY: what the runtime returned
    let wait = unsafe { RuntimeWait::new(wait, queue) };
    JobWait(wait.ok_or_else(|| {
        // SAFETY: the job was not taken
        unsafe { job_drop(data) };
        Some(refused())
    }))
}

unsafe extern "C" fn job_run(data: *mut c_void) {
    // SAFETY: the data of `hand_over`, which one thread has at a time
    if let Some(job) = unsafe { (*data.cast::<Option<Job>>()).take() } {
        job();
    }
}

unsafe extern "C" fn job_drop(data: *mut c_void) {
    // SAFETY: as in `job_run`, and dropped once
    drop(unsafe { Box::from_raw(data.cast::<Option<Job>>()) });
}

/// Done once a job ran, or with why it could not.
pub struct JobWait(Result<RuntimeWait, Option<PasError>>);

impl Future for JobWait {
    type Output = Result<(), PasError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match &mut self.0 {
            Ok(wait) => wait.poll(cx).map(|r| r.map(|_| ())),
            Err(e) => Poll::Ready(Err(e.take().unwrap_or_else(refused))),
        }
    }
}

/// A serial worker of the runtime.
pub struct RuntimeLane {
    lane: *mut PuyLane,
    queue: Rc<ReleaseQueue>,
}

impl RuntimeLane {
    pub(crate) fn run(&self, job: Job) -> JobWait {
        hand_over(job, &self.queue, |job| {
            // SAFETY: the lane is there until this is dropped, and the job during the call
            unsafe { (task().lane_run)(self.lane, job) }
        })
    }
}

impl Drop for RuntimeLane {
    fn drop(&mut self) {
        // SAFETY: made by `lane_new`, and freed once
        unsafe { (task().lane_free)(self.lane) };
    }
}
