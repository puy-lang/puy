//! The Huffman codes of DEFLATE: the canonical codes both directions share, the tables that
//! decode them, and the lengths the encoder chooses.

use super::inflate::{BitReader, InflateError};
use super::{DISTANCE_BASES, DISTANCE_EXTRA, LENGTH_BASES, LENGTH_EXTRA};

const MAX_BITS: usize = 15;
/// The sizes of the alphabets, with the two reserved symbols the fixed codes give lengths to.
pub(super) const LITERALS: usize = 288;
pub(super) const DISTANCES: usize = 32;

pub(super) const FIXED_LITERALS: [u8; LITERALS] = {
    let mut lengths = [8; LITERALS];
    let mut symbol = 144;
    while symbol < 280 {
        lengths[symbol] = if symbol < 256 { 9 } else { 7 };
        symbol += 1;
    }
    lengths
};
pub(super) const FIXED_DISTANCES: [u8; DISTANCES] = [5; DISTANCES];

/// Writes to `codes` the canonical codes (RFC 1951, 3.2.2) of `lengths`, which must not take more
/// than the code space. The bits are reversed: the stream stores a code from its highest bit, the
/// opposite of every other field.
const fn canonical_codes(lengths: &[u8], codes: &mut [u16]) {
    let mut counts = [0u16; MAX_BITS + 1];
    let mut symbol = 0;
    while symbol < lengths.len() {
        counts[lengths[symbol] as usize] += 1;
        symbol += 1;
    }
    counts[0] = 0;
    let mut next = [0u16; MAX_BITS + 1];
    let mut bits = 1;
    while bits <= MAX_BITS {
        next[bits] = (next[bits - 1] + counts[bits - 1]) << 1;
        bits += 1;
    }
    symbol = 0;
    while symbol < lengths.len() {
        let bits = lengths[symbol] as usize;
        if bits != 0 {
            codes[symbol] = next[bits].reverse_bits() >> (16 - bits);
            next[bits] += 1;
        }
        symbol += 1;
    }
}

/// The code of an alphabet of `N` symbols, for writing. A symbol without a code has length 0.
pub(super) struct Code<const N: usize> {
    pub(super) lengths: [u8; N],
    pub(super) codes: [u16; N],
}

impl<const N: usize> Code<N> {
    pub(super) const fn new(lengths: [u8; N]) -> Self {
        let mut codes = [0; N];
        canonical_codes(&lengths, &mut codes);
        Self { lengths, codes }
    }

    /// The shortest code for symbols that occur as often as `counts` says, of at most `limit` bits.
    pub(super) fn for_counts(counts: &[u32; N], limit: usize) -> Self {
        let mut lengths = [0; N];
        code_lengths(counts, limit, &mut lengths);
        Self::new(lengths)
    }
}

/// Writes to `lengths`, all zeros, the lengths of a Huffman code in which no code is longer than
/// `limit`.
pub(crate) fn code_lengths(counts: &[u32], limit: usize, lengths: &mut [u8]) {
    // The count above the symbol in one number: the sort of plain numbers is already in the
    // runtime, and one of pairs would add 6 KB to it.
    const SYMBOL_BITS: u32 = 16;
    let mut leaves: Vec<u64> = (0u64..)
        .zip(counts)
        .filter(|&(_, &count)| count != 0)
        .map(|(symbol, &count)| u64::from(count) << SYMBOL_BITS | symbol)
        .collect();
    leaves.sort_unstable();
    let symbol_of = |leaf: u64| (leaf & ((1 << SYMBOL_BITS) - 1)) as usize;
    let count = leaves.len();
    if count <= 1 {
        // The code of a single symbol still takes one bit.
        if let Some(&leaf) = leaves.first() {
            lengths[symbol_of(leaf)] = 1;
        }
        return;
    }

    // The leaves come first, then the inner nodes in the order they are made. Both parts have
    // rising weights, so the two lightest nodes without a parent are at the front of the parts.
    let nodes = 2 * count - 1;
    let mut weights: Vec<u64> = leaves.iter().map(|&leaf| leaf >> SYMBOL_BITS).collect();
    let mut parents = vec![0; nodes];
    let (mut leaf, mut inner) = (0, count);
    for node in count..nodes {
        let mut weight = 0;
        for _ in 0..2 {
            let take_leaf = leaf < count && (inner == node || weights[leaf] <= weights[inner]);
            let lightest = if take_leaf { &mut leaf } else { &mut inner };
            weight += weights[*lightest];
            parents[*lightest] = node;
            *lightest += 1;
        }
        weights.push(weight);
    }

    let mut depths = vec![0; nodes];
    let mut per_length = [0usize; MAX_BITS + 1];
    for node in (0..nodes - 1).rev() {
        depths[node] = depths[parents[node]] + 1;
        if node < count {
            per_length[depths[node].min(limit)] += 1;
        }
    }

    // Cutting codes to the limit overfills the code space. Moving one code of the limit next to
    // a shorter code, both one bit below where the shorter one was, frees one unit of it.
    let mut used: usize = (1..=limit).map(|bits| per_length[bits] << (limit - bits)).sum();
    while used > 1 << limit {
        let bits = (1..limit)
            .rev()
            .find(|&bits| per_length[bits] != 0)
            .expect("an overfull code space has a code below the limit");
        per_length[bits] -= 1;
        per_length[bits + 1] += 2;
        per_length[limit] -= 1;
        used -= 1;
    }

    // The rarest symbols take the longest codes.
    let mut symbols = leaves.iter();
    for bits in (1..=limit).rev() {
        for &leaf in symbols.by_ref().take(per_length[bits]) {
            lengths[symbol_of(leaf)] = bits as u8;
        }
    }
}

/// What the symbols of a code mean.
#[derive(Clone, Copy)]
pub(super) enum Alphabet {
    CodeLengths,
    Literals,
    Distances,
}

impl Alphabet {
    /// The index bits of the first table; a code whose longest code is shorter takes fewer.
    fn table_bits(self) -> u32 {
        match self {
            Self::CodeLengths => 7,
            Self::Literals => 11,
            Self::Distances => 9,
        }
    }

    /// The entry of `symbol`, without the length of its code.
    fn entry(self, symbol: usize) -> Entry {
        let base = |bases: &[u16], extra: &[u8], index: usize| match bases.get(index) {
            Some(&value) => Entry { value, kind: Kind::Base, bits: 0, extra: extra[index] },
            None => Entry::INVALID,
        };
        let value = symbol as u16;
        match self {
            Self::Literals if symbol == 256 => Entry { kind: Kind::End, ..Entry::INVALID },
            Self::Literals if symbol > 256 => base(&LENGTH_BASES, &LENGTH_EXTRA, symbol - 257),
            Self::Distances => base(&DISTANCE_BASES, &DISTANCE_EXTRA, symbol),
            _ => Entry { value, kind: Kind::Literal, bits: 0, extra: 0 },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// A literal byte, or a symbol of the code length alphabet.
    Literal,
    /// The base of a length or a distance, to which `extra` more bits are added.
    Base,
    End,
    /// The start of the second table of the longer codes, indexed by `extra` more bits.
    Second,
    /// A reserved symbol, or bits that are no code.
    Invalid,
}

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub(super) value: u16,
    pub(super) kind: Kind,
    /// The bits of the code (in a second table, those after the index of the first table).
    bits: u8,
    pub(super) extra: u8,
}

impl Entry {
    const INVALID: Self = Self { value: 0, kind: Kind::Invalid, bits: 0, extra: 0 };
}

/// Decodes a code by the bits that come next: a table indexed by the first bits, followed by the
/// second tables of the codes that are longer.
#[derive(Default)]
pub(super) struct Table {
    entries: Vec<Entry>,
    first_bits: u32,
}

impl Table {
    pub(super) fn new(lengths: &[u8], alphabet: Alphabet) -> Result<Self, InflateError> {
        let mut table = Self::default();
        table.build(lengths, alphabet)?;
        Ok(table)
    }

    /// Makes the table anew for the code of `lengths`, in the memory it has.
    pub(super) fn build(&mut self, lengths: &[u8], alphabet: Alphabet) -> Result<(), InflateError> {
        let used: u32 = lengths
            .iter()
            .filter(|&&bits| bits != 0)
            .map(|&bits| 1 << (MAX_BITS - usize::from(bits)))
            .sum();
        let longest = u32::from(lengths.iter().copied().max().unwrap_or(0));
        // The data alphabets can use a single one-bit code. An all-literal block can omit
        // distance codes entirely. The alphabet describing the lengths is complete.
        let valid = match used.cmp(&(1 << MAX_BITS)) {
            std::cmp::Ordering::Greater => false,
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Less => match alphabet {
                Alphabet::CodeLengths => false,
                Alphabet::Literals => longest == 1,
                Alphabet::Distances => longest <= 1,
            },
        };
        if !valid {
            return Err(InflateError::Huffman);
        }

        // A table no larger than the code needs keeps the time for a block without contents in
        // proportion to its few bytes.
        let first_bits = longest.min(alphabet.table_bits());
        let first_size = 1 << first_bits;
        self.first_bits = first_bits;
        self.entries.clear();
        // Bits that are no code are known to be so after the longest code.
        self.entries.resize(first_size, Entry { bits: longest as u8, ..Entry::INVALID });
        let mut codes = [0; LITERALS];
        canonical_codes(lengths, &mut codes);
        for (symbol, &length) in lengths.iter().enumerate() {
            let length = u32::from(length);
            if length == 0 {
                continue;
            }
            let code = usize::from(codes[symbol]);
            let entry = alphabet.entry(symbol);
            if length <= first_bits {
                let entry = Entry { bits: length as u8, ..entry };
                // Every index whose low bits are the code.
                for slot in self.entries[..first_size].iter_mut().skip(code).step_by(1 << length) {
                    *slot = entry;
                }
                continue;
            }
            let prefix = code & (first_size - 1);
            let second_bits = longest - first_bits;
            if self.entries[prefix].kind != Kind::Second {
                self.entries[prefix] = Entry {
                    value: self.entries.len() as u16,
                    kind: Kind::Second,
                    bits: first_bits as u8,
                    extra: second_bits as u8,
                };
                self.entries.resize(self.entries.len() + (1 << second_bits), Entry::INVALID);
            }
            let start = usize::from(self.entries[prefix].value);
            let rest = length - first_bits;
            let entry = Entry { bits: rest as u8, ..entry };
            let second = &mut self.entries[start..start + (1 << second_bits)];
            for slot in second.iter_mut().skip(code >> first_bits).step_by(1 << rest) {
                *slot = entry;
            }
        }
        Ok(())
    }

    /// Takes the next code from `reader`, which must hold 15 bits (supplied zeros included).
    #[inline(always)]
    pub(super) fn take(&self, reader: &mut BitReader<'_>) -> Entry {
        let mut entry = self.entries[reader.peek(self.first_bits)];
        if entry.kind == Kind::Second {
            reader.skip(u32::from(entry.bits));
            entry = self.entries[usize::from(entry.value) + reader.peek(u32::from(entry.extra))];
        }
        reader.skip(u32::from(entry.bits));
        entry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_lengths_stay_within_the_limit() {
        // Counts that grow like the Fibonacci numbers give the deepest tree there is. The cut
        // code must still fill the code space exactly.
        let mut counts = [0u32; 30];
        (counts[0], counts[1]) = (1, 1);
        for index in 2..counts.len() {
            counts[index] = counts[index - 1] + counts[index - 2];
        }
        for limit in [7, 15] {
            let mut lengths = [0; 30];
            code_lengths(&counts, limit, &mut lengths);
            let used: u32 = lengths.iter().map(|&bits| 1 << (limit - usize::from(bits))).sum();
            assert_eq!(usize::from(lengths[0]), limit);
            assert_eq!(used, 1 << limit, "{limit}");
        }
    }

    #[test]
    fn code_lengths_follow_the_counts() {
        // A small tree worked out by hand, and the one-bit code of a lone symbol.
        for (counts, expected) in [
            ([5, 0, 1, 1, 2], [1, 0, 3, 3, 2]),
            ([0, 7, 0, 0, 0], [0, 1, 0, 0, 0]),
            ([0, 0, 0, 0, 0], [0, 0, 0, 0, 0]),
        ] {
            let mut lengths = [0; 5];
            code_lengths(&counts, 15, &mut lengths);
            assert_eq!(lengths, expected, "{counts:?}");
        }
    }

    #[test]
    fn tables_are_no_larger_than_their_codes() {
        // A small input can describe many codes, so that the table of a short one must be small.
        let mut lengths = [0; LITERALS];
        (lengths[0], lengths[256]) = (1, 1);
        let table = Table::new(&lengths, Alphabet::Literals).expect("a complete code");
        assert_eq!(table.entries.len(), 2);
    }
}
