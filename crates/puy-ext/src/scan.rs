//! The scans of text and bytes shared by the VM and the standard library.
//!
//! A loop that may leave at any element is not made into vector instructions by the compiler.
//! These look at a block of a fixed size without leaving it, then decide; no `unsafe` and nothing
//! written for one CPU (the sizes were chosen by measuring: `docs/notes/benchmark-m7c/M7-210.md`).

/// The elements looked at together in a long input.
const BLOCK: usize = 64;

/// The elements looked at together in a block that holds what is searched for, and after the last
/// whole block: few enough that a short input gains too.
const PART: usize = 8;

/// Whether `block` holds `value`.
fn block_has<T: Copy + PartialEq>(block: &[T; BLOCK], value: T) -> bool {
    block
        .iter()
        .fold(0, |found, &x| found | u8::from(x == value))
        != 0
}

/// Which elements of `part` are `value`: bit `i` for element `i`.
fn matches<T: Copy + PartialEq>(part: &[T; PART], value: T) -> u8 {
    part.iter()
        .enumerate()
        .fold(0, |bits, (i, &x)| bits | u8::from(x == value) << i)
}

/// The first index in `data` of a `value` that `accept` takes.
// Inlined, with `first_accepted_in_part`, into each search: `accept` runs in the inner loop
#[inline(always)]
fn first_accepted<T: Copy + PartialEq>(
    data: &[T],
    value: T,
    accept: impl Fn(usize) -> bool,
) -> Option<usize> {
    let (blocks, rest) = data.as_chunks::<BLOCK>();
    let mut from = 0;
    for block in blocks {
        if block_has(block, value) {
            for (i, part) in block.as_chunks::<PART>().0.iter().enumerate() {
                let found = first_accepted_in_part(part, value, from + i * PART, &accept);
                if found.is_some() {
                    return found;
                }
            }
        }
        from += BLOCK;
    }
    let (parts, rest) = rest.as_chunks::<PART>();
    for part in parts {
        let found = first_accepted_in_part(part, value, from, &accept);
        if found.is_some() {
            return found;
        }
        from += PART;
    }
    (from..)
        .zip(rest)
        .find(|&(i, &x)| x == value && accept(i))
        .map(|(i, _)| i)
}

/// [`first_accepted`] in the `part` of the data from the index `from`.
#[inline(always)]
fn first_accepted_in_part<T: Copy + PartialEq>(
    part: &[T; PART],
    value: T,
    from: usize,
    accept: &impl Fn(usize) -> bool,
) -> Option<usize> {
    let mut bits = matches(part, value);
    while bits != 0 {
        let at = from + bits.trailing_zeros() as usize;
        if accept(at) {
            return Some(at);
        }
        // The lowest bit is done
        bits &= bits - 1;
    }
    None
}

/// The index of the first `value` in `data`.
pub fn first_index<T: Copy + PartialEq>(data: &[T], value: T) -> Option<usize> {
    first_accepted(data, value, |_| true)
}

/// The index of the last `value` in `data`.
pub fn last_index<T: Copy + PartialEq>(data: &[T], value: T) -> Option<usize> {
    let mut end = data.len();
    for block in data.as_rchunks::<BLOCK>().1.iter().rev() {
        if block_has(block, value) {
            break;
        }
        end -= BLOCK;
    }
    data[..end].iter().rposition(|&x| x == value)
}

/// Whether all of `units` are below U+0080.
#[inline]
pub fn is_ascii_units(units: &[u16]) -> bool {
    // A short text is looked at as it is: splitting it takes longer than looking at it
    if units.len() < PART {
        return units.iter().all(|&u| u < 0x80);
    }
    let (blocks, rest) = units.as_chunks::<BLOCK>();
    let (parts, rest) = rest.as_chunks::<PART>();
    blocks.iter().all(all_ascii) && parts.iter().all(all_ascii) && rest.iter().all(|&u| u < 0x80)
}

/// [`is_ascii_units`] of a fixed number of units, all of which are looked at.
fn all_ascii<const N: usize>(units: &[u16; N]) -> bool {
    units.iter().fold(0, |all, &u| all | u) < 0x80
}

/// The index of the first occurrence of `sub` in `s`, comparing UTF-16 code units (a one-byte
/// string's bytes are its code units); `None` when `sub` is empty or does not occur.
pub fn find_units<A, B>(s: &[A], sub: &[B]) -> Option<usize>
where
    A: Copy + PartialEq + Into<u16> + TryFrom<u16>,
    B: Copy + Into<u16>,
{
    let (&first, rest) = sub.split_first()?;
    // A unit the elements of `s` cannot hold is not in `s`
    let first = A::try_from(first.into()).ok()?;
    if rest.is_empty() {
        return first_index(s, first);
    }
    // The positions where `sub` still fits
    let starts = &s[..(s.len() + 1).checked_sub(sub.len())?];
    first_accepted(starts, first, |at| {
        s[at + 1..][..rest.len()]
            .iter()
            .zip(rest)
            .all(|(&x, &y)| x.into() == y.into())
    })
}

#[cfg(test)]
mod tests {
    use super::{BLOCK, find_units, first_index, is_ascii_units, last_index};

    /// Longer than two blocks, so that every length around a block is tried.
    const LONGEST: usize = 2 * BLOCK + 12;

    // The blocks and the rest after them: an element at each position is found from both ends.
    #[test]
    fn an_element_is_found_at_every_position() {
        for len in 0..LONGEST {
            let mut bytes = vec![0u8; len];
            let mut units = vec![0u16; len];
            assert_eq!(
                (first_index(&bytes, 1), last_index(&bytes, 1)),
                (None, None),
                "{len}"
            );
            assert_eq!(
                (first_index(&units, 1), last_index(&units, 1)),
                (None, None),
                "{len}"
            );
            for at in 0..len {
                (bytes[at], units[at]) = (1, 1);
                assert_eq!(first_index(&bytes, 1), Some(at), "{len} {at}");
                assert_eq!(last_index(&bytes, 1), Some(at), "{len} {at}");
                assert_eq!(first_index(&units, 1), Some(at), "{len} {at}");
                assert_eq!(last_index(&units, 1), Some(at), "{len} {at}");
                (bytes[at], units[at]) = (0, 0);
            }
        }
    }

    // Of several elements, `first_index` gives the first and `last_index` the last, in one block
    // and across.
    #[test]
    fn the_nearest_of_two_elements_is_found() {
        for (a, b) in [
            (0, 1),
            (3, 60),
            (BLOCK - 1, BLOCK),
            (5, 2 * BLOCK),
            (BLOCK, LONGEST - 1),
        ] {
            let mut data = [0u8; LONGEST];
            (data[a], data[b]) = (1, 1);
            assert_eq!(
                (first_index(&data, 1), last_index(&data, 1)),
                (Some(a), Some(b)),
                "{a} {b}"
            );
        }
    }

    // One unit that is not ASCII is seen at every position, also when only its high byte differs.
    #[test]
    fn a_unit_that_is_not_ascii_is_seen_at_every_position() {
        for len in 0..LONGEST {
            let mut units = vec![0x7F; len];
            assert!(is_ascii_units(&units), "{len}");
            for at in 0..len {
                for u in [0x80, 0x100, 0xFFFF] {
                    units[at] = u;
                    assert!(!is_ascii_units(&units), "{len} {at} {u}");
                }
                units[at] = 0x7F;
            }
        }
    }

    // `ab` at every position of strings of each length around a block, in all four pairs of
    // forms, among `a`s that start it in vain; and the first of several.
    #[test]
    fn a_string_is_found_at_every_position() {
        let (sub, sub_units) = (b"ab", [0x61u16, 0x62]);
        for len in 0..LONGEST {
            let mut bytes = vec![b'a'; len];
            let mut units = vec![0x61u16; len];
            assert_eq!(find_units(&bytes, sub), None, "{len}");
            assert_eq!(find_units(&units, sub), None, "{len}");
            for at in (0..len.saturating_sub(1)).rev() {
                (bytes[at + 1], units[at + 1]) = (b'b', 0x62);
                assert_eq!(find_units(&bytes, sub), Some(at), "{len} {at}");
                assert_eq!(find_units(&bytes, &sub_units), Some(at), "{len} {at}");
                assert_eq!(find_units(&units, sub), Some(at), "{len} {at}");
                assert_eq!(find_units(&units, &sub_units), Some(at), "{len} {at}");
            }
        }
    }

    // A string that crosses the end of a block, one as long as the text, one longer, an empty
    // one, and units a one-byte string cannot hold (whose low byte it does hold).
    #[test]
    fn the_ends_of_a_search() {
        let text: Vec<u8> = (0..100).collect();
        assert_eq!(find_units(&text, &text[BLOCK - 2..BLOCK + 9]), Some(62));
        assert_eq!(find_units(&text, &text), Some(0));
        assert_eq!(find_units(&text[1..], &text), None);
        assert_eq!(find_units(&text, &text[99..]), Some(99));
        assert_eq!(find_units(&text, &[0u8; 0]), None);
        assert_eq!(find_units(&text[..0], &[0u8; 0]), None);
        assert_eq!(find_units(&text, &[0x105u16]), None);
        assert_eq!(find_units(&text, &[5u16, 0x106]), None);
    }
}
