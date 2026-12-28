//! The comparison and the search of bytes, and the conversion of numbers in bytes, for the Pascal
//! unit `Puy.Bytes` (`docs/spec/stdlib/Puy.Bytes/README.md`): the unit `Puy.Bytes.Native`.
//!
//! Every function borrows its bytes and works in place. The ranges are checked by the Pascal
//! side, which raises `ERangeError`; here they are always within the arrays.

#[puy_ext::pascal_module(unit = "Puy.Bytes.Native")]
pub mod native {
    use super::{numbers, search};
    use crate::memory;
    use puy_ext::prelude::*;
    use puy_ext::scan;
    use std::cmp::Ordering;

    /// The bytes `offset..offset + count` of `data`, a range the Pascal side has checked.
    fn range(data: &[u8], offset: i32, count: i32) -> &[u8] {
        let index = |n| usize::try_from(n).expect("the Pascal side checked the range");
        &data[index(offset)..][..index(count)]
    }

    /// The Pascal index of a match at `found` in a range from `offset`, or -1.
    fn index_of(found: Option<usize>, offset: i32) -> i32 {
        found.map_or(-1, |i| {
            offset + i32::try_from(i).expect("an index of a TBytes fits in Integer")
        })
    }

    /// Whether the `count` bytes of `a` from `a_offset` are those of `b` from `b_offset`.
    #[pascal_function]
    pub fn equal(a: &[u8], a_offset: i32, b: &[u8], b_offset: i32, count: i32) -> bool {
        // An empty slice never reaches `memcmp`: its address may not be readable, which is slow
        // on some processors (docs/notes/benchmark-m7c/M7-87.md)
        count == 0 || range(a, a_offset, count) == range(b, b_offset, count)
    }

    /// -1, 0 or 1: the order of two ranges by their first different byte, then by their lengths.
    #[pascal_function]
    pub fn compare(
        a: &[u8],
        a_offset: i32,
        a_count: i32,
        b: &[u8],
        b_offset: i32,
        b_count: i32,
    ) -> i32 {
        let order = if a_count == 0 || b_count == 0 {
            a_count.cmp(&b_count)
        } else {
            range(a, a_offset, a_count).cmp(range(b, b_offset, b_count))
        };
        match order {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        }
    }

    /// The index in `data` of the first `value` within the range, or -1.
    #[pascal_function]
    pub fn index_of_byte(data: &[u8], value: u8, offset: i32, count: i32) -> i32 {
        index_of(scan::first_index(range(data, offset, count), value), offset)
    }

    /// The index in `data` of the last `value` within the range, or -1.
    #[pascal_function]
    pub fn last_index_of_byte(data: &[u8], value: u8, offset: i32, count: i32) -> i32 {
        index_of(scan::last_index(range(data, offset, count), value), offset)
    }

    /// The index in `data` of the first `value` that lies within the range, or -1 (also for an
    /// empty `value`).
    #[pascal_function]
    pub fn index_of_bytes(data: &[u8], value: &[u8], offset: i32, count: i32) -> i32 {
        index_of(search::first(range(data, offset, count), value), offset)
    }

    /// The index in `data` of the last `value` that lies within the range, or -1 (also for an
    /// empty `value`).
    #[pascal_function]
    pub fn last_index_of_bytes(data: &[u8], value: &[u8], offset: i32, count: i32) -> i32 {
        index_of(search::last(range(data, offset, count), value), offset)
    }

    /// Raises `EOutOfMemory` unless `bytes` more fit in what is left to the process and to the
    /// isolate. Pascal calls it before a large conversion, with the most that will hold at one
    /// time: a function that took the context itself would be given a copy of its bytes.
    #[pascal_function]
    pub fn check_memory(ctx: &mut CallCtx<'_>, bytes: i64) -> Result<(), PasError> {
        memory::check(ctx, bytes)
    }

    // `decode_*`: the `count` numbers in `data` from `offset`, a range the Pascal side has checked
    // (so its size fits in `i32`). `encode_*`: the bytes of the numbers. `big`: the highest byte
    // first.

    #[pascal_function]
    pub fn decode_u16(data: &[u8], offset: i32, count: i32, big: bool) -> Result<Vec<u16>, PasError> {
        numbers::decode(range(data, offset, count * 2), big, u16::from_le_bytes, u16::from_be_bytes)
    }

    #[pascal_function]
    pub fn encode_u16(values: &[u16], big: bool) -> Result<Vec<u8>, PasError> {
        numbers::encode(values, big, u16::to_le_bytes, u16::to_be_bytes)
    }

    #[pascal_function]
    pub fn decode_i32(data: &[u8], offset: i32, count: i32, big: bool) -> Result<Vec<i32>, PasError> {
        numbers::decode(range(data, offset, count * 4), big, i32::from_le_bytes, i32::from_be_bytes)
    }

    #[pascal_function]
    pub fn encode_i32(values: &[i32], big: bool) -> Result<Vec<u8>, PasError> {
        numbers::encode(values, big, i32::to_le_bytes, i32::to_be_bytes)
    }

    #[pascal_function]
    pub fn decode_u32(data: &[u8], offset: i32, count: i32, big: bool) -> Result<Vec<u32>, PasError> {
        numbers::decode(range(data, offset, count * 4), big, u32::from_le_bytes, u32::from_be_bytes)
    }

    #[pascal_function]
    pub fn encode_u32(values: &[u32], big: bool) -> Result<Vec<u8>, PasError> {
        numbers::encode(values, big, u32::to_le_bytes, u32::to_be_bytes)
    }

    #[pascal_function]
    pub fn decode_i64(data: &[u8], offset: i32, count: i32, big: bool) -> Result<Vec<i64>, PasError> {
        numbers::decode(range(data, offset, count * 8), big, i64::from_le_bytes, i64::from_be_bytes)
    }

    #[pascal_function]
    pub fn encode_i64(values: &[i64], big: bool) -> Result<Vec<u8>, PasError> {
        numbers::encode(values, big, i64::to_le_bytes, i64::to_be_bytes)
    }

    #[pascal_function]
    pub fn decode_u64(data: &[u8], offset: i32, count: i32, big: bool) -> Result<Vec<u64>, PasError> {
        numbers::decode(range(data, offset, count * 8), big, u64::from_le_bytes, u64::from_be_bytes)
    }

    #[pascal_function]
    pub fn encode_u64(values: &[u64], big: bool) -> Result<Vec<u8>, PasError> {
        numbers::encode(values, big, u64::to_le_bytes, u64::to_be_bytes)
    }

    #[pascal_function]
    pub fn decode_f32(data: &[u8], offset: i32, count: i32, big: bool) -> Result<Vec<f32>, PasError> {
        numbers::decode(range(data, offset, count * 4), big, f32::from_le_bytes, f32::from_be_bytes)
    }

    #[pascal_function]
    pub fn encode_f32(values: &[f32], big: bool) -> Result<Vec<u8>, PasError> {
        numbers::encode(values, big, f32::to_le_bytes, f32::to_be_bytes)
    }

    #[pascal_function]
    pub fn decode_f64(data: &[u8], offset: i32, count: i32, big: bool) -> Result<Vec<f64>, PasError> {
        numbers::decode(range(data, offset, count * 8), big, f64::from_le_bytes, f64::from_be_bytes)
    }

    #[pascal_function]
    pub fn encode_f64(values: &[f64], big: bool) -> Result<Vec<u8>, PasError> {
        numbers::encode(values, big, f64::to_le_bytes, f64::to_be_bytes)
    }
}

mod numbers {
    use crate::memory;
    use puy_ext::PasError;

    pub fn decode<T, const N: usize>(
        data: &[u8],
        big: bool,
        from_le: impl Fn([u8; N]) -> T,
        from_be: impl Fn([u8; N]) -> T,
    ) -> Result<Vec<T>, PasError> {
        let (parts, _) = data.as_chunks::<N>();
        let mut out = memory::reserve(parts.len())?;
        if big {
            out.extend(parts.iter().map(|&b| from_be(b)));
        } else {
            out.extend(parts.iter().map(|&b| from_le(b)));
        }
        Ok(out)
    }

    pub fn encode<T: Copy, const N: usize>(
        values: &[T],
        big: bool,
        to_le: impl Fn(T) -> [u8; N],
        to_be: impl Fn(T) -> [u8; N],
    ) -> Result<Vec<u8>, PasError> {
        let size = values.len().saturating_mul(N);
        // Filled first: written by parts of a known size, the loop is vectorized
        let mut out = memory::filled(size, 0u8)?;
        let (parts, _) = out.as_chunks_mut::<N>();
        if big {
            for (part, &v) in parts.iter_mut().zip(values) {
                *part = to_be(v);
            }
        } else {
            for (part, &v) in parts.iter_mut().zip(values) {
                *part = to_le(v);
            }
        }
        Ok(out)
    }
}

/// The searches, in time linear in the bytes searched whatever they are.
mod search {
    use puy_ext::scan::{first_index, last_index};

    /// Bytes read in one direction, so that one search serves both.
    trait Side: Copy {
        fn len(self) -> usize;
        fn at(self, i: usize) -> u8;
        /// The first position in `from..to` that holds `value`.
        fn position(self, from: usize, to: usize, value: u8) -> Option<usize>;
    }

    #[derive(Clone, Copy)]
    struct Forward<'a>(&'a [u8]);

    impl Side for Forward<'_> {
        fn len(self) -> usize {
            self.0.len()
        }

        fn at(self, i: usize) -> u8 {
            self.0[i]
        }

        fn position(self, from: usize, to: usize, value: u8) -> Option<usize> {
            first_index(&self.0[from..to], value).map(|i| from + i)
        }
    }

    /// The bytes from the last to the first.
    #[derive(Clone, Copy)]
    struct Backward<'a>(&'a [u8]);

    impl Side for Backward<'_> {
        fn len(self) -> usize {
            self.0.len()
        }

        fn at(self, i: usize) -> u8 {
            self.0[self.0.len() - 1 - i]
        }

        fn position(self, from: usize, to: usize, value: u8) -> Option<usize> {
            let len = self.0.len();
            let start = len - to;
            last_index(&self.0[start..len - from], value).map(|i| len - 1 - (start + i))
        }
    }

    pub fn first(data: &[u8], value: &[u8]) -> Option<usize> {
        find(Forward(data), Forward(value))
    }

    pub fn last(data: &[u8], value: &[u8]) -> Option<usize> {
        find(Backward(data), Backward(value)).map(|i| data.len() - value.len() - i)
    }

    /// The position of the first `value` in `data`; `None` when `value` is empty.
    ///
    /// Looks for the first byte of `value` and compares the rest there, which is fast on most
    /// data. When those comparisons have cost more than the bytes passed, the rest is left to
    /// `two_way`, so that no data makes the search quadratic.
    fn find<S: Side>(data: S, value: S) -> Option<usize> {
        /// The bytes that may be compared in vain before their number is looked at
        const ALLOWANCE: usize = 1024;
        let m = value.len();
        if m == 0 || m > data.len() {
            return None;
        }
        // The end of the positions where `value` still fits
        let end = data.len() - m + 1;
        let (mut from, mut wasted) = (0, 0);
        loop {
            let at = data.position(from, end, value.at(0))?;
            let same = (1..m).take_while(|&i| data.at(at + i) == value.at(i)).count();
            if same == m - 1 {
                return Some(at);
            }
            from = at + 1;
            wasted += same;
            if wasted > ALLOWANCE + from {
                return two_way(data, value, from);
            }
        }
    }

    /// The first `value` (not empty) in `data` at or after `from`, by the two-way algorithm of
    /// Crochemore and Perrin: linear time, and no memory however long `value` is.
    fn two_way<S: Side>(data: S, value: S, from: usize) -> Option<usize> {
        let m = value.len();
        let (cut, period) = maximal_suffix(value, false).max(maximal_suffix(value, true));
        // Whether `period` is the period of the whole `value`; if it is not, any shift up to the
        // longer part of the cut is safe
        let periodic = (0..cut).all(|i| value.at(i) == value.at(period + i));
        let shift = if periodic { period } else { cut.max(m - cut) + 1 };
        let mut at = from;
        // The bytes at the start of `value` known to match at `at`
        let mut known = 0;
        while at + m <= data.len() {
            let right = (cut.max(known)..m).find(|&i| value.at(i) != data.at(at + i));
            if let Some(i) = right {
                at += i - cut + 1;
                known = 0;
                continue;
            }
            if (known..cut).rev().all(|i| value.at(i) == data.at(at + i)) {
                return Some(at);
            }
            at += shift;
            known = if periodic { m - period } else { 0 };
        }
        None
    }

    /// The start of the greatest suffix of `value` in the order of the bytes (in the opposite
    /// order if `opposite`), and the period of that suffix.
    fn maximal_suffix<S: Side>(value: S, opposite: bool) -> (usize, usize) {
        // The best suffix so far, the one compared with it, the bytes of both that are equal
        let (mut best, mut other, mut same) = (0, 1, 0);
        let mut period = 1;
        while other + same < value.len() {
            let (a, b) = (value.at(other + same), value.at(best + same));
            if a == b {
                if same + 1 == period {
                    other += period;
                    same = 0;
                } else {
                    same += 1;
                }
            } else if (a < b) != opposite {
                other += same + 1;
                same = 0;
                period = other - best;
            } else {
                best = other;
                other += 1;
                same = 0;
                period = 1;
            }
        }
        (best, period)
    }

    #[cfg(test)]
    mod tests {
        use super::{Backward, Forward, first, last, two_way};

        /// Every string of up to `max` bytes of the alphabet `a`, `b`.
        fn words(max: usize) -> Vec<Vec<u8>> {
            (0..=max)
                .flat_map(|len| {
                    (0..1u32 << len)
                        .map(move |bits| (0..len).map(|i| b'a' + (bits >> i & 1) as u8).collect())
                })
                .collect()
        }

        // Short strings of two letters have every kind of period and overlap: each search must
        // agree with trying all positions.
        #[test]
        fn searches_agree_with_every_position_tried() {
            let values = words(6);
            for data in words(10) {
                for value in values.iter().filter(|v| !v.is_empty()) {
                    let mut all = data.windows(value.len()).enumerate();
                    let found: Vec<usize> =
                        all.by_ref().filter(|(_, w)| w == value).map(|(i, _)| i).collect();
                    let (head, tail) = (found.first().copied(), found.last().copied());
                    assert_eq!(first(&data, value), head, "{data:?} {value:?}");
                    assert_eq!(last(&data, value), tail, "{data:?} {value:?}");
                    assert_eq!(two_way(Forward(&data), Forward(value), 0), head, "{data:?} {value:?}");
                    let back = two_way(Backward(&data), Backward(value), 0)
                        .map(|i| data.len() - value.len() - i);
                    assert_eq!(back, tail, "{data:?} {value:?}");
                }
            }
        }

        // Data made to compare almost all of the value at each position: more than 10^11 comparisons
        // if the search were quadratic, so this test would not end.
        #[test]
        fn repetitive_data_is_searched_in_linear_time() {
            let data = vec![b'a'; 2_000_000];
            let mut value = vec![b'a'; 400_000];
            value[399_999] = b'b';
            assert_eq!(first(&data, &value), None);
            assert_eq!(last(&data, &value), None);
            value.reverse();
            assert_eq!(first(&data, &value), None);
            assert_eq!(last(&data, &value), None);
            let mut data = data;
            data[1_000_000] = b'b';
            assert_eq!(first(&data, &value), Some(1_000_000));
            assert_eq!(last(&data, &value), Some(1_000_000));
        }
    }
}
