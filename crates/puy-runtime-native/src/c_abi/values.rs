//! The values of the C ABI (`docs/spec/c-abi.md` chapter 4): those of the VM shown to an
//! extension in place, and those of an extension copied.

use std::any::Any;

use puy_core::bytecode::MAX_EXT_SHAPE_DEPTH;
use puy_core::ext::{ArgView, ErrorExtra, PasStr, PasString, Value};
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
    /// Values copied from the VM, whose texts and bytes are pointed at.
    copies: Vec<Value>,
}

impl Shown {
    /// The argument `a`, not a reference. It points at the memory of `a` or of `self`, and is valid
    /// while both are.
    pub(super) fn argument(&mut self, a: ArgView<'_>) -> PuyValue {
        match a {
            ArgView::Int(i) => int(i),
            ArgView::Float(f) => double(f),
            ArgView::Str(s) => string(s),
            ArgView::Utf8(s) => bytes(PUY_UTF8, s.as_bytes()),
            ArgView::Bytes(b) => bytes(PUY_BYTES, b),
            ArgView::Copied(v) => {
                let shown = self.value(&v);
                self.copies.push(v);
                shown
            }
            ArgView::Nil | ArgView::Reference => empty(PUY_NIL),
        }
    }

    /// [`Shown::argument`] pointing at the memory of `self` alone.
    pub(super) fn copied(&mut self, a: ArgView<'_>) -> PuyValue {
        let copy = match a {
            ArgView::Str(s) => Value::PasString(s.to_pas_string()),
            ArgView::Utf8(s) => Value::Str(s.to_string()),
            ArgView::Bytes(b) => Value::Bytes(b.to_vec()),
            a => return self.argument(a),
        };
        self.argument(ArgView::Copied(copy))
    }

    /// The value `v` shown in place: valid while `v` and `self` are, also when `v` moves.
    pub(super) fn value(&mut self, v: &Value) -> PuyValue {
        match v {
            Value::Nothing => empty(PUY_NOTHING),
            Value::Nil => empty(PUY_NIL),
            Value::Int(i) => int(*i),
            Value::Float(f) => double(*f),
            Value::Str(s) => bytes(PUY_UTF8, s.as_bytes()),
            Value::PasString(s) => string(s.as_pas_str()),
            Value::Bytes(b) => bytes(PUY_BYTES, b),
            Value::Record(v) => self.list(PUY_RECORD, v),
            Value::Array(v) => self.list(PUY_ARRAY, v),
            // Not at the top of a result, where `ResultSlot` shows them, and there are none in a
            // record or an array (`docs/spec/extensions.md` 8)
            Value::Object(_) | Value::Ref(_) => empty(PUY_NIL),
        }
    }

    fn list(&mut self, kind: u32, values: &[Value]) -> PuyValue {
        let items: Vec<PuyValue> = values.iter().map(|v| self.value(v)).collect();
        let shown = PuyValue {
            kind,
            flags: 0,
            u: PuyValueData {
                items: items.as_ptr(),
            },
            aux: items.len() as u64,
        };
        self.items.push(items);
        shown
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
    let pointer = || "a value with a pointer or a length that is not valid".to_string();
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
            PUY_OBJECT => refs.value(v.aux)?,
            PUY_REF => refs.value(v.u.r#ref)?,
            PUY_NEW_OBJECT => {
                return Err("a new object where there can be none".to_string());
            }
            kind => return Err(format!("a value of the unknown kind {kind}")),
        })
    }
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
