use super::huffman::fixed_code;
use super::{DISTANCE_BASES, DISTANCE_EXTRA, LENGTH_BASES, LENGTH_EXTRA, MAX_MATCH, MIN_MATCH};

const HASH_BUCKETS: usize = 8192;
const NO_POSITION: usize = usize::MAX;

#[derive(Default)]
struct BitWriter {
    pending: u32,
    count: u8,
    output: Vec<u8>,
}

impl BitWriter {
    fn bits(&mut self, value: u16, count: u8) {
        self.pending |= u32::from(value) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.output.push(self.pending as u8);
            self.pending >>= 8;
            self.count -= 8;
        }
    }

    fn huffman(&mut self, code: u16, bits: u8) {
        self.bits(code.reverse_bits() >> (16 - bits), bits);
    }

    fn literal(&mut self, symbol: u16) {
        let (code, bits) = fixed_code(symbol);
        self.huffman(code, bits);
    }

    fn align(&mut self) {
        if self.count != 0 {
            self.output.push(self.pending as u8);
            self.count = 0;
            self.pending = 0;
        }
    }

    fn length_distance(&mut self, length: usize, distance: usize) {
        let length_index = code_index(&LENGTH_BASES, length);
        self.literal(257 + length_index as u16);
        self.bits(length as u16 - LENGTH_BASES[length_index], LENGTH_EXTRA[length_index]);

        let distance_index = code_index(&DISTANCE_BASES, distance);
        self.huffman(distance_index as u16, 5);
        self.bits(distance as u16 - DISTANCE_BASES[distance_index], DISTANCE_EXTRA[distance_index]);
    }
}

fn code_index(bases: &[u16], value: usize) -> usize {
    bases.partition_point(|&base| usize::from(base) <= value) - 1
}

struct Matches<'a> {
    bytes: &'a [u8],
    head: Vec<usize>,
    previous: Vec<usize>,
    window: usize,
    candidates: usize,
}

impl<'a> Matches<'a> {
    fn new(bytes: &'a [u8], window: usize, candidates: usize) -> Self {
        Self {
            bytes,
            head: vec![NO_POSITION; HASH_BUCKETS],
            previous: vec![NO_POSITION; bytes.len()],
            window,
            candidates,
        }
    }

    fn hash(&self, position: usize) -> Option<usize> {
        let triple = self.bytes.get(position..position + MIN_MATCH)?;
        let value = (usize::from(triple[0]) * 251 + usize::from(triple[1])) * 251
            + usize::from(triple[2]);
        Some(value & (HASH_BUCKETS - 1))
    }

    fn insert(&mut self, position: usize) {
        if let Some(bucket) = self.hash(position) {
            self.previous[position] = self.head[bucket];
            self.head[bucket] = position;
        }
    }

    fn longest(&self, position: usize) -> (usize, usize) {
        let Some(bucket) = self.hash(position) else {
            return (0, 0);
        };
        let mut candidate = self.head[bucket];
        let first = position.saturating_sub(self.window);
        let limit = MAX_MATCH.min(self.bytes.len() - position);
        let mut longest = MIN_MATCH - 1;
        let mut distance = 0;
        for _ in 0..self.candidates {
            if candidate == NO_POSITION || candidate < first {
                break;
            }
            // A candidate that disagrees at this byte cannot improve the best length.
            if self.bytes[candidate + longest] == self.bytes[position + longest] {
                let length = self.bytes[candidate..candidate + limit]
                    .iter()
                    .zip(&self.bytes[position..position + limit])
                    .take_while(|(left, right)| left == right)
                    .count();
                if length > longest {
                    longest = length;
                    distance = position - candidate;
                    if length == limit {
                        break;
                    }
                }
            }
            candidate = self.previous[candidate];
        }
        (longest, distance)
    }
}

pub(crate) struct Deflater {
    writer: BitWriter,
    previous: Vec<u8>,
    window: usize,
    candidates: usize,
    lazy: bool,
}

impl Deflater {
    pub(crate) fn new(window: usize, level: u8) -> Self {
        let candidates = [0, 4, 32, 128][usize::from(level)];
        Self {
            writer: BitWriter::default(),
            previous: Vec::new(),
            window,
            candidates,
            lazy: level >= 2,
        }
    }

    pub(crate) fn block(&mut self, input: &[u8], last: bool) -> Vec<u8> {
        self.writer.bits(u16::from(last), 1);
        if self.candidates == 0 {
            self.writer.bits(0, 2);
            self.writer.align();
            let length = input.len() as u16;
            self.writer.output.extend_from_slice(&length.to_le_bytes());
            self.writer.output.extend_from_slice(&(!length).to_le_bytes());
            self.writer.output.extend_from_slice(input);
        } else {
            self.writer.bits(1, 2);
            self.coded(input);
            self.writer.literal(256);
        }
        if last {
            self.writer.align();
        }
        std::mem::take(&mut self.writer.output)
    }

    fn coded(&mut self, input: &[u8]) {
        let mut position = self.previous.len();
        self.previous.extend_from_slice(input);
        let mut matches = Matches::new(&self.previous, self.window, self.candidates);
        for history in 0..position {
            matches.insert(history);
        }
        while position < self.previous.len() {
            let (length, distance) = matches.longest(position);
            matches.insert(position);
            if length >= MIN_MATCH
                && (!self.lazy || matches.longest(position + 1).0 <= length)
            {
                self.writer.length_distance(length, distance);
                for next in position + 1..position + length {
                    matches.insert(next);
                }
                position += length;
            } else {
                self.writer.literal(u16::from(self.previous[position]));
                position += 1;
            }
        }
        if self.previous.len() > self.window {
            self.previous.drain(..self.previous.len() - self.window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_codes_at_extra_bit_boundaries() {
        // The final length uses its own code even though code 284 starts at 227.
        for (length, index) in [(3, 0), (10, 7), (11, 8), (12, 8), (13, 9), (257, 27), (258, 28)] {
            assert_eq!(code_index(&LENGTH_BASES, length), index, "{length}");
        }
    }

    #[test]
    fn finds_longest_match_at_maximum_distance() {
        // Fill the window so the second copy can only match its first byte at distance 32768.
        let mut bytes = vec![0; 32768 + 258];
        bytes[..258].fill(65);
        bytes[32768..].fill(65);
        let mut matches = Matches::new(&bytes, 32768, 128);
        matches.insert(0);
        assert_eq!(matches.longest(32768), (258, 32768));
    }
}
