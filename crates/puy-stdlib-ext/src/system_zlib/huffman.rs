use super::inflate::{BitReader, InflateError};

const MAX_BITS: usize = 15;

pub(super) const FIXED_LITERALS: [u8; 288] = {
    let mut lengths = [8; 288];
    let mut symbol = 144;
    while symbol < 288 {
        lengths[symbol] = match symbol {
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
        symbol += 1;
    }
    lengths
};
pub(super) const FIXED_DISTANCES: [u8; 32] = [5; 32];

const FIXED_CODES: [u16; 288] = {
    let mut counts = [0; MAX_BITS + 1];
    let mut symbol = 0;
    while symbol < FIXED_LITERALS.len() {
        counts[FIXED_LITERALS[symbol] as usize] += 1;
        symbol += 1;
    }
    let mut next = [0; MAX_BITS + 1];
    let mut bits = 1;
    while bits <= MAX_BITS {
        next[bits] = (next[bits - 1] + counts[bits - 1]) << 1;
        bits += 1;
    }
    let mut codes = [0; 288];
    symbol = 0;
    while symbol < FIXED_LITERALS.len() {
        let bits = FIXED_LITERALS[symbol] as usize;
        codes[symbol] = next[bits];
        next[bits] += 1;
        symbol += 1;
    }
    codes
};

pub(super) fn fixed_code(symbol: u16) -> (u16, u8) {
    let index = usize::from(symbol);
    (FIXED_CODES[index], FIXED_LITERALS[index])
}

pub(super) struct Huffman {
    counts: [u16; MAX_BITS + 1],
    symbols: [u16; 288],
    max_bits: usize,
}

#[derive(Clone, Copy)]
pub(super) enum Alphabet {
    CodeLengths,
    Literals,
    Distances,
}

impl Huffman {
    pub(super) fn build(lengths: &[u8], alphabet: Alphabet) -> Result<Self, InflateError> {
        let mut counts = [0; MAX_BITS + 1];
        for &length in lengths {
            if length != 0 {
                counts[usize::from(length)] += 1;
            }
        }

        let mut available = 1_i32;
        let mut offsets = [0; MAX_BITS + 1];
        let mut used = 0;
        let mut max_bits = 0;
        for bits in 1..=MAX_BITS {
            let count = counts[bits];
            available = available * 2 - i32::from(count);
            if available < 0 {
                return Err(InflateError::Huffman);
            }
            offsets[bits] = used;
            used += usize::from(count);
            if count != 0 {
                max_bits = bits;
            }
        }

        // The data alphabets can use a single one-bit code. An all-literal block can
        // omit distance codes entirely. The alphabet describing the lengths is complete.
        if available != 0 {
            let valid = match alphabet {
                Alphabet::CodeLengths => false,
                Alphabet::Literals => max_bits == 1,
                Alphabet::Distances => max_bits <= 1,
            };
            if !valid {
                return Err(InflateError::Huffman);
            }
        }

        let mut symbols = [0; 288];
        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 {
                let offset = &mut offsets[usize::from(length)];
                symbols[*offset] = symbol as u16;
                *offset += 1;
            }
        }
        Ok(Self { counts, symbols, max_bits })
    }

    pub(super) fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, InflateError> {
        let mut first = 0;
        let mut code = 0;
        let mut offset = 0;
        for bits in 1..=self.max_bits {
            code = (code << 1) | reader.read(1)?;
            let count = self.counts[bits];
            if code - first < count {
                return Ok(self.symbols[offset + usize::from(code - first)]);
            }
            offset += usize::from(count);
            first = (first + count) << 1;
        }
        Err(InflateError::Huffman)
    }
}
