//! The elements of a dynamic array held at the size of their type (`docs/spec/types.md` 9,
//! `docs/spec/bytecode.md` 2.9): one vector per representation, so that a typed slice of the
//! elements can be borrowed without `unsafe` (`docs/design/packed-arrays.md` 3.2).

use std::cmp::Ordering;

use super::heap::{OutOfMemory, give_back, grow_within, try_reserve};
use super::sort;
use crate::bytecode::{DYN_BYTES, DYN_INT32, DYN_UINT32, SORT_INT, SORT_SINGLE, SORT_UINT};

/// An element as it is held: a slot's value cut to its low bits, and read back extended.
pub trait Elem: Copy + Default + Ord {
    fn cut(v: i64) -> Self;
    fn slot(self) -> i64;
}

macro_rules! elem {
    ($($t:ty),*) => {$(
        impl Elem for $t {
            #[inline(always)]
            fn cut(v: i64) -> Self {
                v as $t
            }
            #[inline(always)]
            fn slot(self) -> i64 {
                i64::from(self)
            }
        }
    )*};
}
elem!(u8, i32, u32, i64);

/// The elements of a packed dynamic array, by their representation (the number in the flags of
/// its type entry).
#[derive(Debug)]
pub enum Packed {
    /// `Byte` ([`DYN_BYTES`]).
    U8(Vec<u8>),
    /// `Integer` and its subranges ([`DYN_INT32`]).
    I32(Vec<i32>),
    /// `Cardinal` and its subranges, and the bits of a `Single` ([`DYN_UINT32`]).
    U32(Vec<u32>),
}

/// `$body` for the vector `$v` of the [`Packed`] `$p`, whichever it is.
macro_rules! each {
    ($p:expr, $v:ident => $body:expr) => {
        match $p {
            $crate::vm::packed::Packed::U8($v) => $body,
            $crate::vm::packed::Packed::I32($v) => $body,
            $crate::vm::packed::Packed::U32($v) => $body,
        }
    };
}
pub(super) use each;

/// The [`Packed`] of the representation of `$p` made of the vector `$body`.
macro_rules! map {
    ($p:expr, $v:ident => $body:expr) => {
        match $p {
            Packed::U8($v) => Packed::U8($body),
            Packed::I32($v) => Packed::I32($body),
            Packed::U32($v) => Packed::U32($body),
        }
    };
}

/// A new buffer of exactly `n` elements: a copy of `prefix` (at most `n` long) padded with 0
/// (reserved through [`try_reserve`]).
fn padded<T: Elem>(prefix: &[T], n: usize) -> Result<Vec<T>, OutOfMemory> {
    let mut v = Vec::new();
    try_reserve(&mut v, n)?;
    v.extend_from_slice(prefix);
    v.resize(n, T::default());
    Ok(v)
}

/// Appends the elements `from`, each converted through its slot.
fn extend<T: Elem, U: Elem>(v: &mut Vec<T>, from: &[U]) {
    v.extend(from.iter().map(|x| T::cut(x.slot())));
}

/// The elements when they are `Byte`s, else nothing (`Heap::share_bytes` gives only bytes).
impl AsRef<[u8]> for Packed {
    fn as_ref(&self) -> &[u8] {
        self.bytes().unwrap_or_default()
    }
}

/// Writes `from` over `to` (of the same length), each element converted through its slot.
fn convert<T: Elem, U: Elem>(to: &mut [T], from: &[U]) {
    for (a, b) in to.iter_mut().zip(from) {
        *a = T::cut(b.slot());
    }
}

impl Packed {
    /// No elements of the representation `flags` (of the type entry of a dynamic array) names;
    /// `None` when it names slots.
    pub fn new(flags: u32) -> Option<Packed> {
        Some(match flags {
            DYN_BYTES => Packed::U8(Vec::new()),
            DYN_INT32 => Packed::I32(Vec::new()),
            DYN_UINT32 => Packed::U32(Vec::new()),
            _ => return None,
        })
    }

    pub fn len(&self) -> usize {
        each!(self, v => v.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The size of an element in bytes.
    pub fn width(&self) -> usize {
        fn width<T>(_: &[T]) -> usize {
            std::mem::size_of::<T>()
        }
        each!(self, v => width(v))
    }

    /// The bytes of the buffer, the capacity to spare included.
    pub fn heap_size(&self) -> usize {
        each!(self, v => v.capacity()) * self.width()
    }

    /// Whether `other` has the same representation.
    pub fn alike(&self, other: &Packed) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// The value of element `i`, `None` outside the array.
    #[inline(always)]
    pub fn get(&self, i: usize) -> Option<i64> {
        each!(self, v => v.get(i).map(|x| x.slot()))
    }

    /// Element `i` := the low bits of `x` (the compiler wrote a value of the type of the
    /// elements); returns the old value, `None` with nothing written outside the array.
    #[inline(always)]
    pub fn put(&mut self, i: usize, x: i64) -> Option<i64> {
        each!(self, v => v.get_mut(i).map(|p| std::mem::replace(p, Elem::cut(x)).slot()))
    }

    /// The elements as bytes, when they are `Byte`s.
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Packed::U8(v) => Some(v),
            _ => None,
        }
    }

    /// [`Packed::bytes`] for writing.
    pub fn bytes_mut(&mut self) -> Option<&mut Vec<u8>> {
        match self {
            Packed::U8(v) => Some(v),
            _ => None,
        }
    }

    /// A copy of the first `keep` elements (in range), padded with 0 to `n`.
    pub fn padded(&self, keep: usize, n: usize) -> Result<Packed, OutOfMemory> {
        Ok(map!(self, v => padded(&v[..keep], n)?))
    }

    /// A copy of the elements `lo..hi` (in range).
    pub fn part(&self, lo: usize, hi: usize) -> Result<Packed, OutOfMemory> {
        Ok(map!(self, v => padded(&v[lo..hi], hi - lo)?))
    }

    /// The elements moved out, none left.
    pub fn take(&mut self) -> Packed {
        map!(self, v => std::mem::take(v))
    }

    /// Gives back the capacity to spare.
    pub fn shrink_to_fit(&mut self) {
        each!(self, v => v.shrink_to_fit());
    }

    /// Room for exactly `n` more elements.
    pub fn reserve(&mut self, n: usize) -> Result<(), OutOfMemory> {
        each!(self, v => try_reserve(v, n))
    }

    /// Room for `n` more elements with capacity to spare, within `room` bytes ([`grow_within`]).
    pub fn grow_within(&mut self, n: usize, room: usize) -> Result<(), OutOfMemory> {
        each!(self, v => grow_within(v, n, room))
    }

    /// `n` elements in place: grown with 0 and capacity to spare within `room` bytes, or cut,
    /// giving back a buffer mostly unused.
    pub fn resize(&mut self, n: usize, room: usize) -> Result<(), OutOfMemory> {
        fn resize<T: Elem>(v: &mut Vec<T>, n: usize, room: usize) -> Result<(), OutOfMemory> {
            if n > v.len() {
                grow_within(v, n - v.len(), room)?;
                v.resize(n, T::default());
            } else {
                v.truncate(n);
                give_back(v);
            }
            Ok(())
        }
        each!(self, v => resize(v, n, room))
    }

    /// Appends the low bits of `x`.
    pub fn push(&mut self, x: i64) {
        each!(self, v => v.push(Elem::cut(x)));
    }

    /// Appends the low bits of each of `values`.
    pub fn extend_values(&mut self, values: impl Iterator<Item = i64>) {
        fn extend<T: Elem>(v: &mut Vec<T>, values: impl Iterator<Item = i64>) {
            v.extend(values.map(T::cut));
        }
        each!(self, v => extend(v, values));
    }

    /// Appends the low bits of each of `slots`.
    pub fn extend_slots(&mut self, slots: &[i64]) {
        each!(self, v => extend(v, slots));
    }

    /// Appends the elements `lo..hi` (in range) of itself.
    pub fn extend_within(&mut self, lo: usize, hi: usize) {
        each!(self, v => v.extend_from_within(lo..hi));
    }

    /// Appends the elements `lo..hi` (in range) of `from`.
    pub fn extend_from(&mut self, from: &Packed, lo: usize, hi: usize) {
        match (self, from) {
            (Packed::U8(a), Packed::U8(b)) => a.extend_from_slice(&b[lo..hi]),
            (Packed::I32(a), Packed::I32(b)) => a.extend_from_slice(&b[lo..hi]),
            (Packed::U32(a), Packed::U32(b)) => a.extend_from_slice(&b[lo..hi]),
            (a, b) => each!(a, a => each!(b, b => extend(a, &b[lo..hi]))),
        }
    }

    /// Appends the values of the elements `lo..hi` (in range) to `slots`.
    pub fn append_to(&self, slots: &mut Vec<i64>, lo: usize, hi: usize) {
        each!(self, v => extend(slots, &v[lo..hi]));
    }

    /// Writes the elements `lo..lo + n` (in range) of `from` at `at` (in range).
    pub fn copy_from(&mut self, at: usize, from: &Packed, lo: usize, n: usize) {
        match (self, from) {
            (Packed::U8(a), Packed::U8(b)) => a[at..at + n].copy_from_slice(&b[lo..lo + n]),
            (Packed::I32(a), Packed::I32(b)) => a[at..at + n].copy_from_slice(&b[lo..lo + n]),
            (Packed::U32(a), Packed::U32(b)) => a[at..at + n].copy_from_slice(&b[lo..lo + n]),
            (a, b) => each!(a, a => each!(b, b => convert(&mut a[at..at + n], &b[lo..lo + n]))),
        }
    }

    /// Writes the low bits of each of `slots` from `at` on (in range).
    pub fn copy_slots(&mut self, at: usize, slots: &[i64]) {
        each!(self, v => convert(&mut v[at..at + slots.len()], slots));
    }

    /// Writes the values of the elements from `lo` on (in range) over all of `slots`.
    pub fn copy_to(&self, slots: &mut [i64], lo: usize) {
        let hi = lo + slots.len();
        each!(self, v => convert(slots, &v[lo..hi]));
    }

    /// Sets the elements `lo..hi` (in range) to the low bits of `x`.
    pub fn fill(&mut self, lo: usize, hi: usize, x: i64) {
        each!(self, v => v[lo..hi].fill(Elem::cut(x)));
    }

    /// The bytes of the room [`Packed::sort`] merges `n` elements into.
    pub fn sort_room(&self, n: usize) -> usize {
        match self {
            Packed::U8(_) => 0,
            p => n * p.width(),
        }
    }

    /// Sorts the elements `lo..hi` (in range) stably by `kind` (`bytecode::SORT_INT` ...).
    /// Returns the number of comparisons; `None` for a kind that does not compare such elements.
    pub fn sort(&mut self, lo: usize, hi: usize, kind: i64) -> Option<Result<u64, OutOfMemory>> {
        fn merge<T: Elem>(
            v: &mut [T],
            cmp: impl FnMut(T, T) -> Ordering,
        ) -> Result<u64, OutOfMemory> {
            let mut work = padded(&[], v.len())?;
            Ok(sort::merge_sort(v, &mut work, cmp))
        }
        match (self, kind) {
            // Bytes compare as integers whether signed or not
            (Packed::U8(v), SORT_INT | SORT_UINT) => Some(Ok(sort_bytes(&mut v[lo..hi]))),
            (Packed::I32(v), SORT_INT) => Some(merge(&mut v[lo..hi], |a, b| a.cmp(&b))),
            // By the slots, whose upper half is the sign
            (Packed::I32(v), SORT_UINT) => Some(merge(&mut v[lo..hi], |a, b| {
                a.cast_unsigned().cmp(&b.cast_unsigned())
            })),
            // A `Cardinal` is never negative in its slot
            (Packed::U32(v), SORT_INT | SORT_UINT) => Some(merge(&mut v[lo..hi], |a, b| a.cmp(&b))),
            (Packed::U32(v), SORT_SINGLE) => Some(merge(&mut v[lo..hi], |a, b| {
                sort::cmp_f32(f32::from_bits(a), f32::from_bits(b))
            })),
            _ => None,
        }
    }
}

/// Sorts bytes: equal ones cannot be told apart, so a counting sort is stable. Returns the number
/// of elements as the number of comparisons (the work is linear).
fn sort_bytes(v: &mut [u8]) -> u64 {
    let mut counts = [0usize; 256];
    for b in v.iter() {
        counts[usize::from(*b)] += 1;
    }
    let mut at = 0;
    for (b, c) in (0..=u8::MAX).zip(counts) {
        v[at..at + c].fill(b);
        at += c;
    }
    v.len() as u64
}
