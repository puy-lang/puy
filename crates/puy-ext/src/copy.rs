//! Copies of arguments that are `EOutOfMemory` when the system has no memory for them, instead of
//! ending the process (`docs/design/host-interface.md` 3.8). For this workspace: not an API.

use std::collections::TryReserveError;

use crate::{PasError, PasStr, Value};

/// Runs `reserve`, which reserves the memory of a copy, under the mark of a refusal that is an
/// exception.
fn reserve(reserve: impl FnOnce() -> Result<(), TryReserveError>) -> Result<(), PasError> {
    crate::fallible(reserve).map_err(|_| PasError::new("EOutOfMemory", "out of memory"))
}

/// An empty `Vec` with room for `count` values.
pub fn reserved<T>(count: usize) -> Result<Vec<T>, PasError> {
    let mut v = Vec::new();
    reserve(|| v.try_reserve_exact(count))?;
    Ok(v)
}

/// The values `items` in a new `Vec`.
pub(crate) fn copied<T>(items: impl ExactSizeIterator<Item = T>) -> Result<Vec<T>, PasError> {
    let mut v = reserved(items.len())?;
    v.extend(items);
    Ok(v)
}

/// The values `items` makes in a new `Vec`, or its first failure.
pub(crate) fn converted<T>(
    items: impl ExactSizeIterator<Item = Result<T, PasError>>,
) -> Result<Vec<T>, PasError> {
    let mut v = reserved(items.len())?;
    for item in items {
        v.push(item?);
    }
    Ok(v)
}

/// The values `items` as `of` converts them, or the first failure.
pub(crate) fn converted_values<T>(
    items: Vec<Value>,
    of: impl FnMut(Value) -> Result<T, PasError>,
) -> Result<Vec<T>, PasError> {
    let items = items.into_iter().map(of);
    if (1..=size_of::<Value>()).contains(&size_of::<T>()) && align_of::<T>() == align_of::<Value>()
    {
        // `collect` converts them in the block they are in (a test below sees to it). It may give
        // back the end of the block, which is outside the mark as any shrinking is
        // (`docs/design/host-interface.md` 3.8)
        return items.collect();
    }
    converted(items)
}

/// [`copied`] of a slice, as one block.
pub fn copied_slice<T: Copy>(s: &[T]) -> Result<Vec<T>, PasError> {
    let mut v = reserved(s.len())?;
    v.extend_from_slice(s);
    Ok(v)
}

/// Makes room for `count` more values in `v`, which grows as a `Vec` does.
pub fn grow<T>(v: &mut Vec<T>, count: usize) -> Result<(), PasError> {
    if count <= v.capacity() - v.len() {
        return Ok(());
    }
    reserve(|| v.try_reserve(count))
}

/// The text `s` in a new `String`.
pub fn copied_str(s: &str) -> Result<String, PasError> {
    let mut copy = String::new();
    reserve(|| copy.try_reserve_exact(s.len()))?;
    copy.push_str(s);
    Ok(copy)
}

/// The string `s` as UTF-8 (lone surrogates become U+FFFD), in a new `String` of its size.
pub fn utf8(s: PasStr<'_>) -> Result<String, PasError> {
    let units = match s {
        PasStr::Ascii(_) => return copied_str(s.as_ascii().expect("the one-byte form")),
        PasStr::Utf16(units) => units,
    };
    let mut copy = String::new();
    reserve(|| copy.try_reserve_exact(utf8_len(units)))?;
    let chars = char::decode_utf16(units.iter().copied());
    copy.extend(chars.map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
    Ok(copy)
}

/// The number of bytes of `units` as UTF-8: as if each were a character, less what a pair of
/// surrogates takes less than 3 bytes for each. Without a branch for each unit, and added up in 16
/// bits, in parts no sum of which can overflow, so that it is vectorized
/// (`docs/notes/benchmark-m7c/M7-217.md`).
fn utf8_len(units: &[u16]) -> usize {
    const PART: usize = 8192;
    let more = |&u: &u16| u16::from(u >= 0x80) + u16::from(u >= 0x800);
    let pair = |(&high, &low): (&u16, &u16)| {
        u16::from((high & 0xFC00 == 0xD800) & (low & 0xFC00 == 0xDC00))
    };
    let mores = units
        .chunks(PART)
        .map(|part| usize::from(part.iter().map(more).sum::<u16>()));
    let next = units.get(1..).unwrap_or_default();
    let pairs = units
        .chunks(PART)
        .zip(next.chunks(PART))
        .map(|(high, low)| usize::from(high.iter().zip(low).map(pair).sum::<u16>()));
    units.len() + mores.sum::<usize>() - 2 * pairs.sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Strings take the block of the values they are made of, so that converting an array of them
    // does not need room for both. (Three values take as many bytes as four strings: nothing is
    // given back, which might move the block.)
    #[test]
    fn strings_are_converted_in_place() {
        let values: Vec<Value> = (0..3).map(|i| Value::Str(i.to_string())).collect();
        let (block, size) = (
            values.as_ptr().addr(),
            size_of::<Value>() * values.capacity(),
        );
        let of = |v: Value| Ok(v.into_string().expect("a string"));
        let strings = converted_values(values, of).expect("room");
        assert_eq!(strings, ["0", "1", "2"]);
        assert_eq!(strings.as_ptr().addr(), block);
        assert_eq!(size_of::<String>() * strings.capacity(), size);
    }

    // The string is made as large as its text, whatever the characters take: no `String` grows out
    // of the mark, and none is larger than needed.
    #[test]
    fn utf8_has_the_size_of_the_text() {
        for (units, text) in [
            (&[][..], ""),
            (
                &[0x7F, 0x80, 0x7FF, 0x800, 0xFFFF],
                "\u{7F}\u{80}\u{7FF}\u{800}\u{FFFF}",
            ),
            (&[0xD83D, 0xDE00, 0x61], "\u{1F600}a"),
            (&[0xD800], "\u{FFFD}"),
            (&[0xDC00, 0xD800], "\u{FFFD}\u{FFFD}"),
            (
                &[0xD800, 0xD83D, 0xDE00, 0xDE00],
                "\u{FFFD}\u{1F600}\u{FFFD}",
            ),
        ] {
            let made = utf8(PasStr::Utf16(units)).expect("room");
            assert_eq!(made, text, "{units:X?}");
            assert_eq!(made.capacity(), text.len(), "{units:X?}");
        }
    }

    // The bytes are added up in parts: a pair of surrogates over the edge of two of them counts
    // as one, and a part of the longest characters does not overflow.
    #[test]
    fn utf8_of_a_long_text() {
        for before in [8190, 8191, 8192, 40_000] {
            let mut text = "\u{3042}".repeat(before);
            text.push_str("\u{1F600}a");
            let units: Vec<u16> = text.encode_utf16().collect();
            let made = utf8(PasStr::Utf16(&units)).expect("room");
            assert!(made == text, "{before}");
            assert_eq!(made.capacity(), text.len(), "{before}");
        }
    }
}
