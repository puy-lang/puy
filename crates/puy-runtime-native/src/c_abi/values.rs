//! The values of the C ABI (`docs/spec/c-abi.md` chapter 4): those of the VM shown to an
//! extension in place, and those of an extension copied.

use std::any::Any;

use puy_core::bytecode::MAX_EXT_SHAPE_DEPTH;
use puy_core::ext::{
    ArgView, ErrorExtra, NumberSlice, Numbers, PasError, PasStr, PasString, Value, copy as fallible,
};
use puy_ext_abi::*;

use super::refs::{Instance, Refs};

/// A value of the kind `kind` with nothing in it.
pub(super) const fn empty(kind: u32) -> PuyValue {
    PuyValue {
        kind,
        flags: 0,
        u: PuyValueData { i: 0 },
        aux: 0,
    }
}

/// The memory a [`PuyValue`] shown to an extension points at besides the VM's own.
#[derive(Default)]
pub(super) struct Shown {
    /// The items of records and arrays. Moving a `Vec` leaves its items where they are.
    items: Vec<Vec<PuyValue>>,
    /// Values copied from the VM, whose texts, bytes and numbers are pointed at.
    copies: Vec<Value>,
}

/// What it does when the system has no memory for a list of items.
#[derive(Clone, Copy)]
enum Refusal {
    /// `EOutOfMemory`.
    Raises,
    /// F0003.
    EndsProcess,
}

impl Refusal {
    /// An empty list with room for `count` items.
    fn reserved<T>(self, count: usize) -> Result<Vec<T>, PasError> {
        match self {
            Refusal::Raises => fallible::reserved(count),
            Refusal::EndsProcess => Ok(Vec::with_capacity(count)),
        }
    }

    /// Appends `item` to `v`.
    fn push<T>(self, v: &mut Vec<T>, item: T) -> Result<(), PasError> {
        if let Refusal::Raises = self {
            fallible::grow(v, 1)?;
        }
        v.push(item);
        Ok(())
    }
}

impl Shown {
    /// The argument `a`, not a reference. It points at the memory of `a` or of `self`, and is valid
    /// while both are. `EOutOfMemory` when there is no memory for the items of a record or an array.
    pub(super) fn argument(&mut self, a: ArgView<'_>) -> Result<PuyValue, PasError> {
        Ok(match a {
            ArgView::Int(i) => int(i),
            ArgView::Float(f) => double(f),
            ArgView::Str(s) => string(s),
            ArgView::Utf8(s) => bytes(PUY_UTF8, s.as_bytes()),
            ArgView::Bytes(b) => bytes(PUY_BYTES, b),
            ArgView::Numbers(n) => match n {
                NumberSlice::Int(s) => numbers(PUY_INT64S, s),
                NumberSlice::Int32(s) => numbers(PUY_INT32S, s),
                NumberSlice::UInt32(s) => numbers(PUY_UINT32S, s),
                NumberSlice::Single(s) => numbers(PUY_SINGLES, s),
                NumberSlice::Double(s) => numbers(PUY_DOUBLES, s),
            },
            ArgView::Copied(v) => {
                let shown = self.value_in(&v, Refusal::Raises)?;
                self.copies.push(v);
                shown
            }
            ArgView::Nil | ArgView::Reference => empty(PUY_NIL),
        })
    }

    /// [`Shown::argument`] pointing at the memory of `self` alone. `EOutOfMemory` when there is no
    /// memory for the copy.
    pub(super) fn copied(&mut self, a: ArgView<'_>) -> Result<PuyValue, PasError> {
        use fallible::{copied_slice, copied_str};
        let copy = match a {
            ArgView::Str(s) => Value::PasString(s.try_to_pas_string()?),
            ArgView::Utf8(s) => Value::Str(copied_str(s)?),
            ArgView::Bytes(b) => Value::Bytes(copied_slice(b)?),
            ArgView::Numbers(n) => Value::Numbers(Box::new(n.to_numbers()?)),
            a => return self.argument(a),
        };
        self.argument(ArgView::Copied(copy))
    }

    /// The value `v` shown in place: valid while `v` and `self` are, also when `v` moves. Running
    /// out of memory ends the process (F0003).
    pub(super) fn value(&mut self, v: &Value) -> PuyValue {
        self.value_in(v, Refusal::EndsProcess)
            .unwrap_or_else(|_| unreachable!("a refusal has ended the process"))
    }

    /// [`Shown::value`], with what a refusal of the memory for the items of a record or an array
    /// does.
    fn value_in(&mut self, v: &Value, refusal: Refusal) -> Result<PuyValue, PasError> {
        Ok(match v {
            Value::Nothing => empty(PUY_NOTHING),
            Value::Nil => empty(PUY_NIL),
            Value::Int(i) => int(*i),
            Value::Float(f) => double(*f),
            Value::Str(s) => bytes(PUY_UTF8, s.as_bytes()),
            Value::PasString(s) => string(s.as_pas_str()),
            Value::Bytes(b) => bytes(PUY_BYTES, b),
            Value::Record(v) => self.list(PUY_RECORD, v, refusal)?,
            Value::Array(v) => self.list(PUY_ARRAY, v, refusal)?,
            Value::Numbers(n) => match &**n {
                Numbers::I32(v) => numbers(PUY_INT32S, v),
                Numbers::U32(v) => numbers(PUY_UINT32S, v),
                Numbers::I64(v) => numbers(PUY_INT64S, v),
                Numbers::U64(v) => numbers(PUY_INT64S, v),
                Numbers::F32(v) => numbers(PUY_SINGLES, v),
                Numbers::F64(v) => numbers(PUY_DOUBLES, v),
                // No value of the VM or of an extension has these
                Numbers::I8(_) | Numbers::I16(_) | Numbers::U16(_) => {
                    self.list(PUY_ARRAY, &n.to_values(), refusal)?
                }
            },
            // Not at the top of a result, where `ResultSlot` shows them, and there are none in a
            // record or an array (`docs/spec/extensions.md` 8)
            Value::Object(_) | Value::Ref(_) => empty(PUY_NIL),
        })
    }

    fn list(
        &mut self,
        kind: u32,
        values: &[Value],
        refusal: Refusal,
    ) -> Result<PuyValue, PasError> {
        let mut items = refusal.reserved(values.len())?;
        for v in values {
            items.push(self.value_in(v, refusal)?);
        }
        let shown = PuyValue {
            kind,
            flags: 0,
            u: PuyValueData {
                items: items.as_ptr(),
            },
            aux: items.len() as u64,
        };
        refusal.push(&mut self.items, items)?;
        Ok(shown)
    }
}

fn int(i: i64) -> PuyValue {
    PuyValue {
        u: PuyValueData { i },
        ..empty(PUY_INT)
    }
}

fn double(f: f64) -> PuyValue {
    PuyValue {
        u: PuyValueData { f },
        ..empty(PUY_DOUBLE)
    }
}

/// `PUY_ASCII`, `PUY_UTF8` or `PUY_BYTES`, whose pointers are the same.
pub(super) fn bytes(kind: u32, b: &[u8]) -> PuyValue {
    PuyValue {
        kind,
        flags: 0,
        u: PuyValueData { bytes: b.as_ptr() },
        aux: b.len() as u64,
    }
}

/// `PUY_INT32S` to `PUY_DOUBLES`, whose pointers are the same: `T` is a number of the size and
/// alignment of the elements of `kind`, held by its bits.
fn numbers<T>(kind: u32, n: &[T]) -> PuyValue {
    PuyValue {
        kind,
        flags: 0,
        u: PuyValueData {
            bytes: n.as_ptr().cast(),
        },
        aux: n.len() as u64,
    }
}

pub(super) fn units(u: &[u16]) -> PuyValue {
    PuyValue {
        kind: PUY_UTF16,
        flags: 0,
        u: PuyValueData { units: u.as_ptr() },
        aux: u.len() as u64,
    }
}

/// The reference `number`: `PUY_OBJECT` when it is to an instance that holds `value`, a pointer of
/// the library `library`.
pub(super) fn reference(number: u64, value: Option<&dyn Any>, library: usize) -> PuyValue {
    match value.and_then(|v| Instance::of(v, library)) {
        Some(instance) => PuyValue {
            u: PuyValueData {
                object: instance.object,
            },
            aux: number,
            ..empty(PUY_OBJECT)
        },
        None => PuyValue {
            u: PuyValueData { r#ref: number },
            ..empty(PUY_REF)
        },
    }
}

fn string(s: PasStr<'_>) -> PuyValue {
    match s {
        PasStr::Ascii(b) => bytes(PUY_ASCII, b),
        PasStr::Utf16(u) => units(u),
    }
}

/// `len` elements at `data`, or `None` when that cannot be: a NULL or misaligned pointer, or
/// more than memory holds. An empty slice is not read, whatever its pointer.
///
/// # Safety
///
/// Otherwise the elements are there, and stay unchanged for `'a`.
pub(super) unsafe fn slice<'a, T>(data: *const T, len: u64) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let len = usize::try_from(len).ok()?;
    let size = len.checked_mul(size_of::<T>())?;
    if data.is_null() || !data.is_aligned() || isize::try_from(size).is_err() {
        return None;
    }
    // SAFETY: checked above, and the caller's promise
    Some(unsafe { std::slice::from_raw_parts(data, len) })
}

/// The text `s`, or what is wrong with it.
///
/// # Safety
///
/// As [`slice`].
pub(super) unsafe fn text<'a>(s: PuyStr) -> Result<&'a str, &'static str> {
    // SAFETY: the caller's promise
    let b = unsafe { slice(s.data, s.len) }.ok_or("a pointer that is not valid")?;
    std::str::from_utf8(b).map_err(|_| "text that is not valid UTF-8")
}

/// The structure at `p`, which starts with its size as its maker knows it: the fields beyond that
/// are zero, and those the runtime does not know are not read. `T` is one of the structures with
/// a `size`, for all of which zero is a valid value.
///
/// # Safety
///
/// `p` points at a structure of at least the size it starts with.
pub(super) unsafe fn sized<T: Copy>(p: *const T) -> Option<T> {
    if p.is_null() || !p.is_aligned() {
        return None;
    }
    let mut v = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: the structure starts with a `u32`, and has as many bytes as that says
    unsafe {
        let size = (p.cast::<u32>().read() as usize).min(size_of::<T>());
        std::ptr::copy_nonoverlapping(p.cast::<u8>(), v.as_mut_ptr().cast::<u8>(), size);
        Some(v.assume_init())
    }
}

/// A copy of the value an extension gives, or what is wrong with it. Whether it fits the
/// declaration is for the VM to check. A reference is looked up in `refs`, and counted for the
/// copy. Not a new instance, which `ResultSlot` takes.
///
/// # Safety
///
/// What `v` points at is as its kind says.
pub(super) unsafe fn value_of(v: &PuyValue, refs: &Refs<'_>) -> Result<Value, String> {
    // SAFETY: the caller's promise
    unsafe { copy(v, 0, refs) }
}

/// # Safety
///
/// As [`value_of`].
unsafe fn copy(v: &PuyValue, depth: usize, refs: &Refs<'_>) -> Result<Value, String> {
    if v.flags != 0 {
        return Err(format!("a value with the unknown flags {:#x}", v.flags));
    }
    // No declaration is deeper, and a value that holds itself ends here
    if depth > MAX_EXT_SHAPE_DEPTH {
        return Err("a value that nests too deep".to_string());
    }
    let pointer = || BAD_POINTER.to_string();
    // SAFETY: the kind says which field of the union is set, and what it points at
    unsafe {
        Ok(match v.kind {
            PUY_NOTHING => Value::Nothing,
            PUY_NIL => Value::Nil,
            PUY_INT => Value::Int(v.u.i),
            PUY_DOUBLE => Value::Float(v.u.f),
            PUY_ASCII | PUY_UTF8 | PUY_BYTES => {
                let b = slice(v.u.bytes, v.aux).ok_or_else(pointer)?;
                bytes_value(v.kind, b.to_vec())?
            }
            PUY_UTF16 => {
                let u = slice(v.u.units, v.aux).ok_or_else(pointer)?;
                Value::PasString(PasString::from_utf16_slice(u))
            }
            PUY_RECORD | PUY_ARRAY => {
                let items = slice(v.u.items, v.aux)
                    .ok_or_else(pointer)?
                    .iter()
                    .map(|v| copy(v, depth + 1, refs))
                    .collect::<Result<Vec<_>, _>>()?;
                if v.kind == PUY_RECORD {
                    Value::Record(items)
                } else {
                    Value::Array(items)
                }
            }
            PUY_INT32S => copy_numbers(v.u.int32s, v.aux, Numbers::I32)?,
            PUY_UINT32S => copy_numbers(v.u.uint32s, v.aux, Numbers::U32)?,
            PUY_INT64S => copy_numbers(v.u.int64s, v.aux, Numbers::I64)?,
            PUY_SINGLES => copy_numbers(v.u.singles, v.aux, Numbers::F32)?,
            PUY_DOUBLES => copy_numbers(v.u.doubles, v.aux, Numbers::F64)?,
            PUY_OBJECT => refs.value(v.aux)?,
            PUY_REF => refs.value(v.u.r#ref)?,
            PUY_NEW_OBJECT => {
                return Err("a new object where there can be none".to_string());
            }
            kind => return Err(format!("a value of the unknown kind {kind}")),
        })
    }
}

const BAD_POINTER: &str = "a value with a pointer or a length that is not valid";

/// The array of the `len` numbers at `data`, copied as a whole.
///
/// # Safety
///
/// As [`slice`].
unsafe fn copy_numbers<T: Copy>(
    data: *const T,
    len: u64,
    of: impl FnOnce(Vec<T>) -> Numbers,
) -> Result<Value, String> {
    // SAFETY: the caller's promise
    let n = unsafe { slice(data, len) }.ok_or(BAD_POINTER)?;
    Ok(Value::Numbers(Box::new(of(n.to_vec()))))
}

/// The value of the bytes of the kind `kind` (`PUY_ASCII`, `PUY_UTF8` or `PUY_BYTES`).
pub(super) fn bytes_value(kind: u32, b: Vec<u8>) -> Result<Value, String> {
    match kind {
        PUY_ASCII => PasString::from_ascii(b)
            .map(Value::PasString)
            .map_err(|_| "a `PUY_ASCII` value with a byte that is not ASCII".to_string()),
        PUY_UTF8 => String::from_utf8(b)
            .map(Value::Str)
            .map_err(|_| "a `PUY_UTF8` value that is not valid UTF-8".to_string()),
        _ => Ok(Value::Bytes(b)),
    }
}

/// A new exception, copied: that of `PUY_RAISE`, or of `PUY_FATAL` (without a class).
pub(super) struct Failure {
    pub(super) class: String,
    pub(super) message: String,
    pub(super) extra: ErrorExtra,
}

impl Failure {
    /// The exception an extension gives, or what is wrong with it.
    ///
    /// # Safety
    ///
    /// The texts of `e` are as [`slice`] asks.
    pub(super) unsafe fn of(e: &PuyError) -> Result<Failure, String> {
        let owned = |s: PuyStr| {
            // SAFETY: the caller's promise
            unsafe { text(s) }
                .map(str::to_string)
                .map_err(|what| format!("an error with {what}"))
        };
        Ok(Failure {
            class: owned(e.class_name)?,
            message: owned(e.message)?,
            extra: match e.extra {
                PUY_EXTRA_NONE => ErrorExtra::None,
                PUY_EXTRA_CODE => ErrorExtra::Int(e.code),
                PUY_EXTRA_VALUE => ErrorExtra::Str(owned(e.value)?),
                PUY_EXTRA_HOST => ErrorExtra::Host {
                    code: e.code,
                    kind: e.io_kind,
                },
                extra => return Err(format!("an error with the unknown extra {extra}")),
            },
        })
    }

    /// The error shown in place, valid while `self` is.
    pub(super) fn shown(&self) -> PuyError {
        let (extra, value, code, io_kind) = match &self.extra {
            ErrorExtra::None => (PUY_EXTRA_NONE, "", 0, 0),
            ErrorExtra::Int(code) => (PUY_EXTRA_CODE, "", *code, 0),
            ErrorExtra::Str(s) => (PUY_EXTRA_VALUE, s.as_str(), 0, 0),
            ErrorExtra::Host { code, kind } => (PUY_EXTRA_HOST, "", *code, *kind),
        };
        PuyError {
            size: size_of::<PuyError>() as u32,
            extra,
            class_name: str_of(&self.class),
            message: str_of(&self.message),
            value: str_of(value),
            code,
            io_kind,
        }
    }
}

pub(super) fn str_of(s: &str) -> PuyStr {
    PuyStr {
        data: s.as_ptr(),
        len: s.len() as u64,
    }
}
