use super::huffman::fixed_code;
use super::{DISTANCE_BASES, DISTANCE_EXTRA, LENGTH_BASES, LENGTH_EXTRA, MAX_MATCH, MIN_MATCH};

const HASH_BUCKETS: usize = 8192;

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

    fn stored(&mut self, input: &[u8], last: bool) {
        debug_assert!(input.len() <= usize::from(u16::MAX));
        self.bits(u16::from(last), 1);
        self.bits(0, 2);
        self.align();
        let length = input.len() as u16;
        self.output.extend_from_slice(&length.to_le_bytes());
        self.output.extend_from_slice(&(!length).to_le_bytes());
        self.output.extend_from_slice(input);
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

/// The hash chains over the bytes the compressor holds (the window of history followed by the block
/// being encoded), kept from one block to the next.
///
/// `links` holds the head of each hash bucket, then one slot for each byte. A link names the slot
/// of a byte (`HASH_BUCKETS` + its index), so that the walk down a chain reads the next link at the
/// index it has just read, one load per candidate. A link below `HASH_BUCKETS` is none. Sliding the
/// window moves the slots and the links down with the bytes, and a link to a byte that left falls
/// below `HASH_BUCKETS` (saturating, so that it cannot wrap round however long the stream runs).
struct Matches {
    links: Vec<u32>,
    window: usize,
    candidates: usize,
}

impl Matches {
    fn new(window: usize, candidates: usize) -> Self {
        Self { links: vec![0; HASH_BUCKETS], window, candidates }
    }

    /// Makes room for the block at the end of `bytes`, which starts at `start`. Every position is
    /// inserted as the block reaches it, but the last two of a block wait for the bytes the next
    /// block brings: they are inserted here, before any position after them.
    fn admit(&mut self, bytes: &[u8], start: usize) {
        self.links.resize(HASH_BUCKETS + bytes.len(), 0);
        for index in start.saturating_sub(MIN_MATCH - 1)..start {
            self.insert(bytes, index);
        }
    }

    /// Adds `index` to its chain, unless its three bytes are not all in `bytes` yet.
    fn insert(&mut self, bytes: &[u8], index: usize) {
        if let Some(bucket) = hash(bytes, index) {
            let slot = HASH_BUCKETS + index;
            self.links[slot] = self.links[bucket];
            self.links[bucket] = slot as u32;
        }
    }

    /// The longest earlier match within the window, as (length, distance).
    fn longest(&self, bytes: &[u8], index: usize) -> (usize, usize) {
        let Some(bucket) = hash(bytes, index) else {
            return (0, 0);
        };
        let mut link = self.links[bucket];
        // The slot of the first byte within the window.
        let first = (HASH_BUCKETS + index.saturating_sub(self.window)) as u32;
        let limit = MAX_MATCH.min(bytes.len() - index);
        let mut longest = MIN_MATCH - 1;
        let mut distance = 0;
        for _ in 0..self.candidates {
            if link < first {
                break;
            }
            let candidate = link as usize - HASH_BUCKETS;
            // A candidate that disagrees at this byte cannot improve the best length.
            if bytes[candidate + longest] == bytes[index + longest] {
                let length = bytes[candidate..candidate + limit]
                    .iter()
                    .zip(&bytes[index..index + limit])
                    .take_while(|(left, right)| left == right)
                    .count();
                if length > longest {
                    longest = length;
                    distance = index - candidate;
                    if length == limit {
                        break;
                    }
                }
            }
            link = self.links[link as usize];
        }
        (longest, distance)
    }

    /// Follows the bytes when the first `dropped` of them leave.
    fn slide(&mut self, dropped: usize) {
        self.links.drain(HASH_BUCKETS..HASH_BUCKETS + dropped);
        let dropped = dropped as u32;
        for link in &mut self.links {
            *link = link.saturating_sub(dropped);
        }
    }
}

fn hash(bytes: &[u8], index: usize) -> Option<usize> {
    let triple = bytes.get(index..index + MIN_MATCH)?;
    let value =
        (usize::from(triple[0]) * 251 + usize::from(triple[1])) * 251 + usize::from(triple[2]);
    Some(value & (HASH_BUCKETS - 1))
}

pub(crate) struct Deflater {
    writer: BitWriter,
    /// The window of history followed by the block being encoded.
    bytes: Vec<u8>,
    /// Built by the first coded block (level zero needs no chains).
    matches: Option<Matches>,
    window: usize,
    candidates: usize,
    lazy: bool,
}

impl Deflater {
    pub(crate) fn new(window: usize, level: u8) -> Self {
        let candidates = [0, 4, 32, 128][usize::from(level)];
        Self {
            writer: BitWriter::default(),
            bytes: Vec::new(),
            matches: None,
            window,
            candidates,
            lazy: level >= 2,
        }
    }

    pub(crate) fn block(&mut self, input: &[u8], last: bool) -> Vec<u8> {
        if self.candidates == 0 {
            self.writer.stored(input, last);
        } else {
            let BitWriter {
                pending,
                count,
                ref output,
            } = self.writer;
            let start = output.len();
            self.writer.bits(u16::from(last), 1);
            self.writer.bits(1, 2);
            self.coded(input);
            self.writer.literal(256);
            if last {
                self.writer.align();
            }

            // Compare end positions from the byte containing the first header bit.
            // Stored blocks align after the three header bits, then write LEN and NLEN.
            let fixed_end = (self.writer.output.len() - start) * 8 + usize::from(self.writer.count);
            let stored_end = (usize::from(count) + 3).next_multiple_of(8) + 32 + input.len() * 8;
            if stored_end < fixed_end {
                // Keep the match chains and history for references from later blocks.
                self.writer.output.truncate(start);
                self.writer.pending = pending;
                self.writer.count = count;
                self.writer.stored(input, last);
            }
        }
        std::mem::take(&mut self.writer.output)
    }

    fn coded(&mut self, input: &[u8]) {
        let mut position = self.bytes.len();
        self.bytes.extend_from_slice(input);
        let bytes = &self.bytes;
        // A local while encoding, so that the writes to the chains need not reload its fields.
        let mut matches =
            self.matches.take().unwrap_or_else(|| Matches::new(self.window, self.candidates));
        matches.admit(bytes, position);
        while position < bytes.len() {
            let (length, distance) = matches.longest(bytes, position);
            matches.insert(bytes, position);
            if length >= MIN_MATCH
                && (!self.lazy || matches.longest(bytes, position + 1).0 <= length)
            {
                self.writer.length_distance(length, distance);
                for next in position + 1..position + length {
                    matches.insert(bytes, next);
                }
                position += length;
            } else {
                self.writer.literal(u16::from(bytes[position]));
                position += 1;
            }
        }
        if self.bytes.len() > self.window {
            let dropped = self.bytes.len() - self.window;
            self.bytes.drain(..dropped);
            matches.slide(dropped);
        }
        self.matches = Some(matches);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CHUNK, Inflater, crc32};
    use super::*;

    #[test]
    fn equal_sizes_prefer_fixed_codes() {
        // Thirty distinct nine-bit literals plus the header and end code take exactly 35 bytes.
        let input: Vec<u8> = (144..174).collect();
        let stream = Deflater::new(32768, 2).block(&input, true);
        assert_eq!(stream.len(), 35);
        assert_eq!(stream[0] & 7, 0b011);
    }

    #[test]
    fn repeated_bytes_keep_the_fixed_stream() {
        // Compressible input must retain its original fixed Huffman encoding.
        assert_eq!(
            Deflater::new(32768, 2).block(&[b'a'; 100], true),
            [75, 164, 3, 0, 0]
        );
    }

    fn random_bytes(size: usize) -> Vec<u8> {
        let mut seed = 42u32;
        (0..size)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn final_stored_header_follows_pending_bits() {
        // The fixed block ends with two zero bits. BFINAL must follow both of them.
        let mut deflater = Deflater::new(CHUNK, 2);
        let mut stream = deflater.block(&[b'a'; 100], false);
        assert_eq!(deflater.writer.count, 2);
        let data = random_bytes(4096);
        let last = deflater.block(&data, true);
        assert_eq!(last[0], 0b100);
        stream.extend(last);

        let expected = [&[b'a'; 100][..], &data].concat();
        let mut inflater = Inflater::new(CHUNK);
        let output = inflater.pull(&stream, expected.len() + 1).expect("the stream inflates");
        assert!(inflater.is_done());
        assert_eq!(output.bytes, expected);
    }

    #[test]
    fn stored_block_preserves_history() {
        // Switch to stored mid-byte, then match the stored prefix at maximum distance.
        let data = random_bytes(CHUNK);
        let prefix = &data[..1024];
        let mut deflater = Deflater::new(CHUNK, 2);
        let mut stream = deflater.block(&[b'a'; 100], false);
        assert_ne!(deflater.writer.count, 0);
        stream.extend(deflater.block(&data, false));
        assert_eq!(deflater.writer.count, 0);
        let last = deflater.block(prefix, true);
        assert!(last.len() < 64, "{}", last.len());
        stream.extend(last);

        let expected = [&[b'a'; 100][..], &data, prefix].concat();
        let mut inflater = Inflater::new(CHUNK);
        let output = inflater.pull(&stream, expected.len() + 1).expect("the stream inflates");
        assert!(inflater.is_done());
        assert_eq!(output.bytes, expected);
    }

    #[test]
    fn incompressible_blocks_bound_expansion() {
        // Check stored block overhead and decoding across full and partial chunks.
        let data = random_bytes(2 * CHUNK + 4096);
        for size in [4096, CHUNK, data.len()] {
            let mut deflater = Deflater::new(CHUNK, 2);
            let mut stream = Vec::new();
            let chunks = data[..size].chunks(CHUNK);
            let blocks = chunks.len();
            for (index, chunk) in chunks.enumerate() {
                stream.extend(deflater.block(chunk, index + 1 == blocks));
            }
            assert!(
                stream.len() <= size + blocks * 5 + 1,
                "{size}: {}",
                stream.len()
            );
            let mut inflater = Inflater::new(CHUNK);
            let output = inflater
                .pull(&stream, size + 1)
                .expect("the stream inflates");
            assert!(inflater.is_done(), "{size}");
            assert_eq!(output.bytes, data[..size], "{size}");
        }
    }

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
        let mut matches = Matches::new(32768, 128);
        matches.admit(&bytes, 0);
        matches.insert(&bytes, 0);
        assert_eq!(matches.longest(&bytes, 32768), (258, 32768));
    }

    #[test]
    fn chains_kept_across_blocks_give_the_same_stream() {
        // Blocks of 0 to 300 bytes with a window of 256 slide the chains, and blocks shorter than
        // three bytes leave positions waiting for later blocks. The expected streams are what the
        // compressor gave when it built the chains again for every block (M5-382), and they must
        // inflate back to the input.
        let sizes = [1, 2, 0, 5, 130, 300, 1, 200];
        let data: Vec<u8> = (0..sizes.iter().sum::<usize>())
            .map(|i| b"abcdefghij"[(i * i / 7 + i / 50) % 10])
            .collect();
        for (level, expected) in [(1, (253, 0x90b0_90a4)), (2, (252, 0x5ebc_56cd)), (3, (252, 0x5ebc_56cd))]
        {
            let mut deflater = Deflater::new(256, level);
            let mut stream = Vec::new();
            let mut at = 0;
            for (index, size) in sizes.iter().enumerate() {
                stream.extend(deflater.block(&data[at..at + size], index + 1 == sizes.len()));
                at += size;
            }
            assert_eq!((stream.len(), crc32(0, &stream)), expected, "{level}");
            let mut inflater = Inflater::new(256);
            let output = inflater.pull(&stream, data.len() + 1).expect("the stream inflates");
            assert!(inflater.is_done(), "{level}");
            assert_eq!(output.bytes, data, "{level}");
        }
    }
}
