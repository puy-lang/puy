//! Dynamic arrays of numbers passed as a whole (`docs/spec/extensions.md` 3): the `&[T]` and
//! `Vec<T>` of a function, without a [`Value`] for each element.

use crate::copy::{copied, copied_slice};
use crate::{PasError, Value};

/// The elements of a dynamic array argument, as the VM holds them ([`crate::Vm::arg_numbers`]).
#[derive(Debug, Clone, Copy)]
pub enum NumberSlice<'a> {
    /// Ordinals (`UInt64` by its bits) of the types held in 8 bytes each.
    Int(&'a [i64]),
    /// `Integer` and its subranges.
    Int32(&'a [i32]),
    /// `Cardinal` and its subranges.
    UInt32(&'a [u32]),
    /// `Single`: the bits of the `f32`.
    Single(&'a [u32]),
    /// `Double`: the bits of the `f64`.
    Double(&'a [i64]),
}

impl NumberSlice<'_> {
    /// The elements copied as a whole (`EOutOfMemory` when there is no memory for them).
    pub fn to_numbers(self) -> Result<Numbers, PasError> {
        Ok(match self {
            NumberSlice::Int(s) => Numbers::I64(copied_slice(s)?),
            NumberSlice::Int32(s) => Numbers::I32(copied_slice(s)?),
            NumberSlice::UInt32(s) => Numbers::U32(copied_slice(s)?),
            NumberSlice::Single(s) => Numbers::F32(copied_slice(view(s))?),
            NumberSlice::Double(s) => Numbers::F64(copied_slice(view(s))?),
        })
    }

    /// The elements one by one, as in a [`Value::Array`].
    #[cfg(feature = "shared")]
    pub(crate) fn to_values(self) -> Result<Vec<Value>, PasError> {
        match self {
            NumberSlice::Int(s) => copied(s.iter().map(|&i| Value::Int(i))),
            NumberSlice::Int32(s) => copied(s.iter().map(|&i| Value::Int(i.into()))),
            NumberSlice::UInt32(s) => copied(s.iter().map(|&i| Value::Int(i.into()))),
            NumberSlice::Single(s) => {
                copied(s.iter().map(|&b| Value::Float(f32::from_bits(b).into())))
            }
            NumberSlice::Double(s) => copied(
                s.iter()
                    .map(|&b| Value::Float(f64::from_bits(b.cast_unsigned()))),
            ),
        }
    }
}

/// The elements of a new dynamic array, in the `Vec` the function made: the VM turns it into the
/// block of the array at once. Also those of an argument copied for the C ABI
/// ([`NumberSlice::to_numbers`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Numbers {
    I8(Vec<i8>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    I64(Vec<i64>),
    U16(Vec<u16>),
    U32(Vec<u32>),
    U64(Vec<u64>),
    F32(Vec<f32>),
    F64(Vec<f64>),
}

impl Numbers {
    /// The elements one by one, as in a [`Value::Array`].
    pub fn to_values(&self) -> Vec<Value> {
        fn values<T: Copy + Into<Value>>(v: &[T]) -> Vec<Value> {
            v.iter().map(|&x| x.into()).collect()
        }
        match self {
            Numbers::I8(v) => values(v),
            Numbers::I16(v) => values(v),
            Numbers::I32(v) => values(v),
            Numbers::I64(v) => values(v),
            Numbers::U16(v) => values(v),
            Numbers::U32(v) => values(v),
            Numbers::U64(v) => values(v),
            Numbers::F32(v) => values(v),
            Numbers::F64(v) => values(v),
        }
    }
}

/// A number with a value for every pattern of its bits.
trait AnyBits: Copy {}
impl AnyBits for u32 {}
impl AnyBits for f32 {}
impl AnyBits for i64 {}
impl AnyBits for u64 {}
impl AnyBits for f64 {}

/// The numbers `s` seen in place as those of the same bits of another type of the same size.
fn view<S: AnyBits, T: AnyBits>(s: &[S]) -> &[T] {
    const { assert!(size_of::<S>() == size_of::<T>() && align_of::<S>() == align_of::<T>()) };
    // SAFETY: as many elements of the same size and alignment, borrowed for as long, and any bits
    // are a value of `T`
    unsafe { std::slice::from_raw_parts(s.as_ptr().cast(), s.len()) }
}

/// A type whose arrays are passed as a whole.
pub trait Number: Sized {
    /// The elements in place, or `None` when the VM holds them in another form than this type's:
    /// [`Number::from_slice`] then converts them.
    fn borrow(s: NumberSlice<'_>) -> Option<&[Self]>;
    /// The elements, or `None` when one is not a value of this type (the declaration and the
    /// extension disagree).
    fn from_slice(s: NumberSlice<'_>) -> Result<Option<Vec<Self>>, PasError>;
    fn into_numbers(v: Vec<Self>) -> Numbers;
}

/// The ordinals `s` as values of `T`, which `cut` takes from the low bits of one; `None` when one
/// is not a value of `T`.
fn ordinals<S: Copy + Into<i64>, T: Copy>(
    s: &[S],
    cut: impl Fn(i64) -> T,
    slot: impl Fn(T) -> i64,
) -> Result<Option<Vec<T>>, PasError> {
    // Checked after the loop: a way out of it would keep it from being vectorized
    let mut lost = 0;
    let v = copied(s.iter().map(|&i| {
        let i = i.into();
        let t = cut(i);
        lost |= i ^ slot(t);
        t
    }))?;
    Ok((lost == 0).then_some(v))
}

macro_rules! ordinal {
    ($($t:ident $variant:ident $(($held:ident $s:ident => $place:expr))?),*) => {$(
        impl Number for $t {
            fn borrow(s: NumberSlice<'_>) -> Option<&[$t]> {
                match s {
                    $(NumberSlice::$held($s) => Some($place),)?
                    _ => None,
                }
            }

            fn from_slice(s: NumberSlice<'_>) -> Result<Option<Vec<$t>>, PasError> {
                let (cut, slot) = (|i: i64| i as $t, |t: $t| t as i64);
                match s {
                    NumberSlice::Int(s) => ordinals(s, cut, slot),
                    NumberSlice::Int32(s) => ordinals(s, cut, slot),
                    NumberSlice::UInt32(s) => ordinals(s, cut, slot),
                    NumberSlice::Single(_) | NumberSlice::Double(_) => Ok(None),
                }
            }

            fn into_numbers(v: Vec<$t>) -> Numbers {
                Numbers::$variant(v)
            }
        }
    )*};
}
ordinal!(
    i8 I8, i16 I16, i32 I32 (Int32 s => s), i64 I64 (Int s => s),
    u16 U16, u32 U32 (UInt32 s => s), u64 U64 (Int s => view(s))
);

impl Number for f32 {
    fn borrow(s: NumberSlice<'_>) -> Option<&[f32]> {
        match s {
            NumberSlice::Single(s) => Some(view(s)),
            _ => None,
        }
    }

    fn from_slice(s: NumberSlice<'_>) -> Result<Option<Vec<f32>>, PasError> {
        let NumberSlice::Single(s) = s else {
            return Ok(None);
        };
        copied(s.iter().map(|&b| f32::from_bits(b))).map(Some)
    }

    fn into_numbers(v: Vec<f32>) -> Numbers {
        Numbers::F32(v)
    }
}

impl Number for f64 {
    fn borrow(s: NumberSlice<'_>) -> Option<&[f64]> {
        match s {
            NumberSlice::Double(s) => Some(view(s)),
            _ => None,
        }
    }

    fn from_slice(s: NumberSlice<'_>) -> Result<Option<Vec<f64>>, PasError> {
        let NumberSlice::Double(s) = s else {
            return Ok(None);
        };
        copied(s.iter().map(|&b| f64::from_bits(b as u64))).map(Some)
    }

    fn into_numbers(v: Vec<f64>) -> Numbers {
        Numbers::F64(v)
    }
}
