use super::huffman::{Code, DISTANCES, FIXED_DISTANCES, FIXED_LITERALS, LITERALS};
use super::{
    CHUNK, CODE_LENGTH_ORDER, DISTANCE_BASES, DISTANCE_EXTRA, LENGTH_BASES, LENGTH_EXTRA, MAX_MATCH,
};

/// A block ends at the first token after either of these.
const BLOCK_TOKENS: usize = 32 * 1024;
const BLOCK_BYTES: usize = 128 * 1024;
/// The largest contents of a stored block.
const MAX_STORED: usize = u16::MAX as usize;
const END: usize = 256;
/// Encoding starts once this many bytes are there, or all of a smaller input.
const SMALL_INPUT: usize = 8 * 1024;

const FIXED_LITERAL_CODE: Code<LITERALS> = Code::new(FIXED_LITERALS);
const FIXED_DISTANCE_CODE: Code<DISTANCES> = Code::new(FIXED_DISTANCES);

#[derive(Default)]
struct BitWriter {
    pending: u64,
    count: u32,
    output: Vec<u8>,
}

impl BitWriter {
    /// Writes the low `count` bits (at most 32) of `value`, which has no others.
    #[inline(always)]
    fn bits(&mut self, value: u32, count: u32) {
        self.pending |= u64::from(value) << self.count;
        self.count += count;
        if self.count >= 32 {
            self.output.extend_from_slice(&(self.pending as u32).to_le_bytes());
            self.pending >>= 32;
            self.count -= 32;
        }
    }

    /// Writes the code of `symbol`, followed by `extra_bits` bits of `extra`.
    #[inline(always)]
    fn symbol<const N: usize>(
        &mut self,
        code: &Code<N>,
        symbol: usize,
        extra: u32,
        extra_bits: u8,
    ) {
        let bits = u32::from(code.lengths[symbol]);
        self.bits(u32::from(code.codes[symbol]) | extra << bits, bits + u32::from(extra_bits));
    }

    fn align(&mut self) {
        let bytes = self.count.div_ceil(8) as usize;
        self.output.extend_from_slice(&self.pending.to_le_bytes()[..bytes]);
        self.pending = 0;
        self.count = 0;
    }

    fn header(&mut self, last: bool, kind: u32) {
        self.bits(u32::from(last) | kind << 1, 3);
    }

    fn stored(&mut self, data: &[u8], last: bool) {
        // Contents without bytes still take a block.
        let (first, rest) = data.split_at(data.len().min(MAX_STORED));
        let mut parts = std::iter::once(first).chain(rest.chunks(MAX_STORED)).peekable();
        while let Some(part) = parts.next() {
            self.header(last && parts.peek().is_none(), 0);
            self.align();
            let length = part.len() as u16;
            self.output.extend_from_slice(&length.to_le_bytes());
            self.output.extend_from_slice(&(!length).to_le_bytes());
            self.output.extend_from_slice(part);
        }
    }

    /// The bits `stored` would write from here.
    fn stored_bits(&self, size: usize) -> usize {
        let blocks = size.div_ceil(MAX_STORED).max(1);
        // Only the first header starts away from a byte boundary; the others take a whole byte.
        let first = (self.count as usize + 3).next_multiple_of(8) - self.count as usize;
        first + (blocks - 1) * 8 + blocks * 32 + size * 8
    }

    fn tokens(&mut self, tokens: &[Token], literals: &Code<LITERALS>, distances: &Code<DISTANCES>) {
        for token in tokens {
            let value = usize::from(token.value);
            if token.distance == 0 {
                self.symbol(literals, value, 0, 0);
                continue;
            }
            let index = length_index(value);
            let extra = token.value - LENGTH_BASES[index];
            self.symbol(literals, END + 1 + index, extra.into(), LENGTH_EXTRA[index]);
            let index = distance_index(token.distance.into());
            let extra = token.distance - DISTANCE_BASES[index];
            self.symbol(distances, index, extra.into(), DISTANCE_EXTRA[index]);
        }
        self.symbol(literals, END, 0, 0);
    }
}

/// A literal byte (`distance` 0), or a match of `value` bytes.
#[derive(Clone, Copy)]
struct Token {
    value: u16,
    distance: u16,
}

const fn code_index(bases: &[u16], value: usize) -> u8 {
    let mut index = 0;
    while index + 1 < bases.len() && bases[index + 1] as usize <= value {
        index += 1;
    }
    index as u8
}

/// The index into `LENGTH_BASES` of the code of a match length.
#[inline(always)]
fn length_index(length: usize) -> usize {
    const INDEXES: [u8; MAX_MATCH + 1] = {
        let mut indexes = [0; MAX_MATCH + 1];
        let mut length = 0;
        while length <= MAX_MATCH {
            indexes[length] = code_index(&LENGTH_BASES, length);
            length += 1;
        }
        indexes
    };
    INDEXES[length].into()
}

/// The index into `DISTANCE_BASES` of the code of a distance.
#[inline(always)]
fn distance_index(distance: usize) -> usize {
    // The codes from distance 257 on cover whole multiples of 128.
    const NEAR: usize = 256;
    const STEP: usize = 128;
    const INDEXES: [u8; NEAR + CHUNK / STEP] = {
        let mut indexes = [0; NEAR + CHUNK / STEP];
        let mut index = 0;
        while index < indexes.len() {
            let distance = if index < NEAR { index + 1 } else { (index - NEAR) * STEP + 1 };
            indexes[index] = code_index(&DISTANCE_BASES, distance);
            index += 1;
        }
        indexes
    };
    let before = distance - 1;
    INDEXES[if before < NEAR { before } else { NEAR + before / STEP }].into()
}

/// The code lengths of a dynamic block as symbols of the code length alphabet, each with the
/// value and the number of its extra bits.
fn run_lengths(lengths: &[u8]) -> Vec<(u8, u8, u8)> {
    let mut runs = Vec::new();
    for run in lengths.chunk_by(|left, right| left == right) {
        let length = run[0];
        let mut count = run.len();
        if length != 0 {
            // Symbol 16 repeats the length before it.
            runs.push((length, 0, 0));
            count -= 1;
        }
        while count >= 3 {
            let (symbol, least, extra_bits) = match length {
                0 if count >= 11 => (18, 11, 7),
                0 => (17, 3, 3),
                _ => (16, 3, 2),
            };
            let part = count.min(least + (1 << extra_bits) - 1);
            runs.push((symbol, (part - least) as u8, extra_bits));
            count -= part;
        }
        runs.extend(std::iter::repeat_n((length, 0, 0), count));
    }
    runs
}

/// The codes of a dynamic block and the description of them that comes before its tokens.
struct Dynamic {
    literals: Code<LITERALS>,
    distances: Code<DISTANCES>,
    literal_count: usize,
    distance_count: usize,
    runs: Vec<(u8, u8, u8)>,
    run_code: Code<19>,
    order_count: usize,
}

impl Dynamic {
    fn new(literal_counts: &[u32; LITERALS], distance_counts: &[u32; DISTANCES]) -> Self {
        let used =
            |lengths: &[u8]| lengths.iter().rposition(|&bits| bits != 0).map_or(0, |i| i + 1);
        let literals = Code::for_counts(literal_counts, 15);
        let literal_count = used(&literals.lengths);
        // A block describes at least one distance code, even when no match uses it.
        let mut distance_counts = *distance_counts;
        if distance_counts.iter().all(|&count| count == 0) {
            distance_counts[0] = 1;
        }
        let distances = Code::for_counts(&distance_counts, 15);
        let distance_count = used(&distances.lengths);
        let runs = run_lengths(
            &[&literals.lengths[..literal_count], &distances.lengths[..distance_count]].concat(),
        );
        let mut run_counts = [0; 19];
        for &(symbol, ..) in &runs {
            run_counts[usize::from(symbol)] += 1;
        }
        let run_code = Code::for_counts(&run_counts, 7);
        let order_count = CODE_LENGTH_ORDER
            .iter()
            .rposition(|&symbol| run_code.lengths[symbol] != 0)
            .map_or(4, |last| (last + 1).max(4));
        Self { literals, distances, literal_count, distance_count, runs, run_code, order_count }
    }

    /// The bits `write` would write.
    fn description_bits(&self) -> usize {
        let runs = self.runs.iter().map(|&(symbol, _, extra_bits)| {
            usize::from(self.run_code.lengths[usize::from(symbol)] + extra_bits)
        });
        5 + 5 + 4 + 3 * self.order_count + runs.sum::<usize>()
    }

    fn write(&self, writer: &mut BitWriter) {
        writer.bits(self.literal_count as u32 - 257, 5);
        writer.bits(self.distance_count as u32 - 1, 5);
        writer.bits(self.order_count as u32 - 4, 4);
        for &symbol in &CODE_LENGTH_ORDER[..self.order_count] {
            writer.bits(self.run_code.lengths[symbol].into(), 3);
        }
        for &(symbol, extra, extra_bits) in &self.runs {
            writer.symbol(&self.run_code, symbol.into(), extra.into(), extra_bits);
        }
    }
}

/// The bits of the codes of symbols that occur as often as `counts` says.
fn code_bits<const N: usize>(counts: &[u32; N], code: &Code<N>) -> usize {
    counts.iter().zip(&code.lengths).map(|(&count, &bits)| count as usize * usize::from(bits)).sum()
}

/// How hard a level looks for matches.
#[derive(Clone, Copy)]
struct Effort {
    /// The earlier positions to compare.
    candidates: usize,
    /// A match of this length ends the search, and is taken without a look at the next position.
    enough: usize,
    /// Whether to look for a longer match at the next position.
    lazy: bool,
}

const EFFORTS: [Effort; 3] = [
    Effort { candidates: 4, enough: 32, lazy: false },
    Effort { candidates: 32, enough: 128, lazy: true },
    Effort { candidates: 128, enough: MAX_MATCH, lazy: true },
];

/// The hash chains over the bytes the encoder holds.
///
/// A slot is the index of a byte plus one, and 0 is none. `heads` has the newest slot of each
/// hash, and `links` the next older slot with the same hash, for each of the last `links.len()`
/// bytes (the window, or all of a small input), by the index of the byte modulo that length.
struct Matches {
    heads: Vec<u32>,
    links: Vec<u32>,
    hash_bits: u32,
    /// The bytes before this one are in the chains.
    inserted: usize,
    effort: Effort,
}

impl Matches {
    /// The bytes that are hashed, and with that the shortest match. DEFLATE has matches of three
    /// bytes too, but they are seldom shorter than their literals.
    const HASHED: usize = 4;

    /// `size` is the size of the input, or `CHUNK` when that is not known yet: for a few bytes,
    /// clearing the full tables would take longer than encoding.
    fn new(window: usize, effort: Effort, size: usize) -> Self {
        let slots = size.clamp(256, CHUNK).next_power_of_two();
        Self {
            heads: vec![0; slots],
            links: vec![0; slots.min(window)],
            hash_bits: slots.ilog2(),
            inserted: 0,
            effort,
        }
    }

    #[inline(always)]
    fn hash(&self, bytes: &[u8], index: usize) -> Option<usize> {
        let first = bytes.get(index..)?.first_chunk::<{ Self::HASHED }>()?;
        // An odd multiplier near 2^32 divided by the golden ratio spreads the bytes over the top
        // bits of the product.
        Some(
            (u32::from_le_bytes(*first).wrapping_mul(0x9e37_79b1) >> (32 - self.hash_bits))
                as usize,
        )
    }

    /// The longest earlier match within the window, as (length, distance).
    #[inline(always)]
    fn longest(&mut self, bytes: &[u8], index: usize) -> Option<(usize, usize)> {
        let mask = self.links.len() - 1;
        while self.inserted < index {
            if let Some(hash) = self.hash(bytes, self.inserted) {
                self.links[self.inserted & mask] = self.heads[hash];
                self.heads[hash] = self.inserted as u32 + 1;
            }
            self.inserted += 1;
        }
        let mut slot = self.heads[self.hash(bytes, index)?] as usize;
        // The slot of the first byte within the window.
        let first = index.saturating_sub(self.links.len()) + 1;
        let current = &bytes[index..bytes.len().min(index + MAX_MATCH)];
        let mut longest = Self::HASHED - 1;
        let mut distance = 0;
        for _ in 0..self.effort.candidates {
            if slot < first {
                break;
            }
            let candidate = slot - 1;
            let earlier = &bytes[candidate..candidate + current.len()];
            // A candidate that disagrees at this byte cannot improve the best length.
            if earlier[longest] == current[longest] {
                let length = common_length(earlier, current);
                if length > longest {
                    longest = length;
                    distance = index - candidate;
                    if length >= self.effort.enough || length == current.len() {
                        break;
                    }
                }
            }
            slot = self.links[candidate & mask] as usize;
        }
        (distance != 0).then_some((longest, distance))
    }

    /// Follows the bytes when the first `dropped` of them, a multiple of the window, leave.
    fn slide(&mut self, dropped: usize) {
        self.inserted -= dropped;
        let dropped = dropped as u32;
        for slot in self.heads.iter_mut().chain(&mut self.links) {
            *slot = slot.saturating_sub(dropped);
        }
    }
}

#[inline(always)]
fn common_length(left: &[u8], right: &[u8]) -> usize {
    let mut length = 0;
    for (a, b) in left.as_chunks::<8>().0.iter().zip(right.as_chunks::<8>().0) {
        let difference = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
        if difference != 0 {
            return length + (difference.trailing_zeros() / 8) as usize;
        }
        length += 8;
    }
    length + left[length..].iter().zip(&right[length..]).take_while(|(a, b)| a == b).count()
}

pub(crate) struct Deflater {
    writer: BitWriter,
    /// The history the next matches can reach, the block being made, and the bytes that are not
    /// encoded yet.
    bytes: Vec<u8>,
    /// Where the block starts in `bytes`.
    block: usize,
    /// The first byte that is in no token.
    position: usize,
    tokens: Vec<Token>,
    window: usize,
    /// `None` for level zero, which only stores.
    effort: Option<Effort>,
    /// Built with the first bytes to encode.
    matches: Option<Matches>,
    /// The match at `position`, when it was found while looking for a longer one.
    found: Option<(usize, usize)>,
}

impl Deflater {
    /// `window` is a power of two, at most 32 KiB. `level` is 0 to 3.
    pub(crate) fn new(window: usize, level: u8) -> Self {
        Self {
            writer: BitWriter::default(),
            bytes: Vec::new(),
            block: 0,
            position: 0,
            tokens: Vec::new(),
            window,
            effort: usize::from(level).checked_sub(1).map(|index| EFFORTS[index]),
            matches: None,
            found: None,
        }
    }

    /// Takes the next part of the data and appends what is ready of the stream to `output`. The
    /// stream is the same however the data is split. `last` ends it.
    pub(crate) fn write(&mut self, input: &[u8], last: bool, output: &mut Vec<u8>) {
        std::mem::swap(&mut self.writer.output, output);
        let (first, rest) = input.split_at(input.len().min(CHUNK));
        let mut parts = std::iter::once(first).chain(rest.chunks(CHUNK)).peekable();
        while let Some(part) = parts.next() {
            self.bytes.extend_from_slice(part);
            let last = last && parts.peek().is_none();
            match self.effort {
                None => self.store(last),
                Some(effort) => self.encode(effort, last),
            }
            self.forget();
        }
        std::mem::swap(&mut self.writer.output, output);
    }

    fn store(&mut self, last: bool) {
        while self.bytes.len() - self.position > CHUNK {
            self.writer.stored(&self.bytes[self.position..self.position + CHUNK], false);
            self.position += CHUNK;
        }
        if last {
            self.writer.stored(&self.bytes[self.position..], true);
            self.position = self.bytes.len();
        }
        self.block = self.position;
    }

    fn encode(&mut self, effort: Effort, last: bool) {
        if self.matches.is_none() && self.bytes.len() < SMALL_INPUT && !last {
            return;
        }
        // A local while encoding, so that the writes to the chains need not reload its fields.
        let mut matches = self.matches.take().unwrap_or_else(|| {
            let size = self.bytes.len();
            if size >= SMALL_INPUT {
                return Matches::new(self.window, effort, CHUNK);
            }
            // Growing these from nothing would take a good part of the time for a small input.
            self.tokens.reserve(size);
            self.writer.output.reserve(size / 2);
            Matches::new(self.window, effort, size)
        });
        // Until the end is known, a match at the next position must be able to be the longest.
        let end = if last { self.bytes.len() } else { self.bytes.len().saturating_sub(MAX_MATCH) };
        while self.position < end {
            if self.tokens.len() >= BLOCK_TOKENS || self.position - self.block >= BLOCK_BYTES {
                self.end_block(false);
            }
            let position = self.position;
            let found = self.found.take().or_else(|| matches.longest(&self.bytes, position));
            if let Some((length, distance)) = found {
                if effort.lazy && length < effort.enough {
                    let next = matches.longest(&self.bytes, position + 1);
                    self.found = next.filter(|next| next.0 > length);
                }
                if self.found.is_none() {
                    self.tokens.push(Token { value: length as u16, distance: distance as u16 });
                    self.position += length;
                    continue;
                }
            }
            self.tokens.push(Token { value: self.bytes[position].into(), distance: 0 });
            self.position += 1;
        }
        if last {
            self.end_block(true);
            self.writer.align();
        }
        self.matches = Some(matches);
    }

    /// Writes the tokens as a block, in the shortest of the three forms.
    fn end_block(&mut self, last: bool) {
        let mut literal_counts = [0; LITERALS];
        let mut distance_counts = [0; DISTANCES];
        let mut extra_bits = 0;
        for token in &self.tokens {
            let value = usize::from(token.value);
            if token.distance == 0 {
                literal_counts[value] += 1;
            } else {
                let length = length_index(value);
                let distance = distance_index(token.distance.into());
                literal_counts[END + 1 + length] += 1;
                distance_counts[distance] += 1;
                extra_bits += usize::from(LENGTH_EXTRA[length] + DISTANCE_EXTRA[distance]);
            }
        }
        literal_counts[END] = 1;

        let dynamic = Dynamic::new(&literal_counts, &distance_counts);
        let coded_bits = 3 + extra_bits;
        let dynamic_bits = coded_bits
            + dynamic.description_bits()
            + code_bits(&literal_counts, &dynamic.literals)
            + code_bits(&distance_counts, &dynamic.distances);
        let fixed_bits = coded_bits
            + code_bits(&literal_counts, &FIXED_LITERAL_CODE)
            + code_bits(&distance_counts, &FIXED_DISTANCE_CODE);
        let data = &self.bytes[self.block..self.position];
        if self.writer.stored_bits(data.len()) < fixed_bits.min(dynamic_bits) {
            self.writer.stored(data, last);
        } else if fixed_bits <= dynamic_bits {
            self.writer.header(last, 1);
            self.writer.tokens(&self.tokens, &FIXED_LITERAL_CODE, &FIXED_DISTANCE_CODE);
        } else {
            self.writer.header(last, 2);
            dynamic.write(&mut self.writer);
            self.writer.tokens(&self.tokens, &dynamic.literals, &dynamic.distances);
        }
        self.tokens.clear();
        self.block = self.position;
    }

    /// Drops the bytes that neither the block nor a match needs any more, once they are many.
    fn forget(&mut self) {
        let inserted = self.matches.as_ref().map_or(self.position, |matches| matches.inserted);
        let unused = self.block.min(self.position.saturating_sub(self.window)).min(inserted);
        // The links are found by the index modulo the window, which has to stay the same.
        let dropped = unused - unused % self.window;
        if dropped >= 2 * CHUNK {
            self.bytes.drain(..dropped);
            self.block -= dropped;
            self.position -= dropped;
            if let Some(matches) = &mut self.matches {
                matches.slide(dropped);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Inflater;
    use super::*;

    fn deflate(data: &[u8], window: usize, level: u8) -> Vec<u8> {
        let mut stream = Vec::new();
        Deflater::new(window, level).write(data, true, &mut stream);
        stream
    }

    fn assert_inflates(stream: &[u8], window: usize, expected: &[u8], case: &str) {
        let mut inflater = Inflater::new(window);
        let output = inflater.pull(stream, expected.len() + 1).expect("the stream inflates");
        assert!(inflater.is_done(), "{case}");
        assert_eq!(output.consumed, stream.len(), "{case}");
        assert!(output.bytes == expected, "{case}");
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
    fn equal_sizes_prefer_fixed_codes() {
        // Thirty nine-bit literals plus the header and end code take exactly 35 bytes, as a
        // stored block does. They lie apart, so that describing dynamic codes takes longer.
        let input: Vec<u8> = (0..30).map(|index| 144 + index * 3).collect();
        let stream = deflate(&input, 32768, 2);
        assert_eq!(stream.len(), 35);
        assert_eq!(stream[0] & 7, 0b011);
    }

    #[test]
    fn stored_block_follows_pending_bits() {
        // The block of tokens before the random bytes ends within a byte, and the header of the
        // stored block must come right after its last bit.
        let mut data = b"abcabcabd".repeat(BLOCK_BYTES / 9 + 1);
        data.truncate(BLOCK_BYTES);
        let mut deflater = Deflater::new(32768, 2);
        let mut stream = Vec::new();
        let random = random_bytes(4096);
        deflater.write(&data, false, &mut stream);
        deflater.write(&random[..MAX_MATCH + 1], false, &mut stream);
        assert!(!stream.is_empty(), "the first block is written");
        assert_ne!(deflater.writer.count % 8, 0);
        deflater.write(&random[MAX_MATCH + 1..], true, &mut stream);
        // Only a stored block holds the bytes as they are.
        assert!(stream.ends_with(&random));
        assert_inflates(&stream, 32768, &[data, random].concat(), "coded, then stored");
    }

    #[test]
    fn short_inputs_use_fixed_codes() {
        // The description of a dynamic block would be longer than these whole streams.
        assert_eq!(deflate(&[], 32768, 2), [3, 0]);
        assert_eq!(deflate(&[b'a'; 100], 32768, 2), [75, 164, 3, 0, 0]);
    }

    #[test]
    fn skewed_literals_use_dynamic_codes() {
        // Two symbols in no order take little more than a bit each, against eight in a fixed block.
        let data: Vec<u8> = random_bytes(4000).iter().map(|byte| b'a' + byte % 2).collect();
        let stream = deflate(&data, 32768, 2);
        assert_eq!(stream[0] & 7, 0b101);
        assert!(stream.len() < 800, "{}", stream.len());
        assert_inflates(&stream, 32768, &data, "two symbols");
    }

    #[test]
    fn stored_blocks_take_the_counted_bits() {
        // The choice between the forms of a block relies on the count, wherever the block starts.
        for pending in 0..8 {
            for size in [0, 5, 65535, 65536, 131071] {
                let mut writer = BitWriter::default();
                writer.bits(0, pending);
                let counted = writer.stored_bits(size);
                writer.stored(&vec![0; size], true);
                let written = writer.output.len() * 8 + writer.count as usize;
                assert_eq!(counted, written - pending as usize, "{pending} {size}");
            }
        }
    }

    #[test]
    fn stored_block_preserves_history() {
        // The first 32768 literals fill a block, which is stored. The end repeats bytes of it.
        let data = random_bytes(40000);
        let repeated = [&data[..], &data[20000..21000]].concat();
        let stream = deflate(&repeated, 32768, 2);
        let without = deflate(&data, 32768, 2);
        assert_eq!(without[0] & 7, 0);
        assert!(stream.len() < without.len() + 100, "{} {}", stream.len(), without.len());
        assert_inflates(&stream, 32768, &repeated, "repeated");
    }

    #[test]
    fn incompressible_blocks_bound_expansion() {
        // Check stored block overhead and decoding across full and partial blocks.
        let data = random_bytes(2 * CHUNK + 4096);
        for size in [4096, CHUNK, data.len()] {
            for level in 0..4 {
                let stream = deflate(&data[..size], 32768, level);
                let bound = size + size.div_ceil(CHUNK) * 5 + 1;
                assert!(stream.len() <= bound, "{size} {level}: {}", stream.len());
                assert_inflates(&stream, 32768, &data[..size], &format!("{size} {level}"));
            }
        }
    }

    #[test]
    fn length_codes_at_extra_bit_boundaries() {
        // The final length uses its own code even though code 284 starts at 227.
        for (length, index) in [(3, 0), (10, 7), (11, 8), (12, 8), (13, 9), (257, 27), (258, 28)] {
            assert_eq!(length_index(length), index, "{length}");
        }
    }

    #[test]
    fn distance_codes_at_the_step_of_the_table() {
        // Distances up to 256 have entries of their own, and those above share one per 128.
        for (distance, index) in [
            (1, 0),
            (4, 3),
            (5, 4),
            (256, 15),
            (257, 16),
            (384, 16),
            (385, 17),
            (24576, 28),
            (24577, 29),
            (32768, 29),
        ] {
            assert_eq!(distance_index(distance), index, "{distance}");
        }
    }

    #[test]
    fn finds_longest_match_at_maximum_distance() {
        // Fill the window so the second copy can only match at distance 32768, and not at all
        // from one byte further.
        for (gap, expected) in [(0, Some((258, 32768))), (1, None)] {
            let copied = random_bytes(258);
            let mut bytes = vec![0; 32768 + gap + 258];
            bytes[..258].copy_from_slice(&copied);
            bytes[32768 + gap..].copy_from_slice(&copied);
            let mut matches = Matches::new(32768, EFFORTS[2], CHUNK);
            assert_eq!(matches.longest(&bytes, 32768 + gap), expected, "{gap}");
        }
    }

    #[test]
    fn splits_of_the_input_give_the_same_stream() {
        // Enough data for several blocks of both limits (tokens and bytes) and for the bytes to
        // leave the encoder. The inflater with the same window rejects a distance beyond it.
        let mut data = random_bytes(40000);
        data.extend(std::iter::repeat_n(b"abcabcabd".as_slice(), 40000).flatten());
        data.extend((0..90000).map(|i| b"abcdefghij"[(i * i / 7 + i / 50) % 10]));
        for window in [256, 32768] {
            for level in 0..4 {
                let whole = deflate(&data, window, level);
                assert_inflates(&whole, window, &data, &format!("{window} {level}"));
                for size in [997, 70000] {
                    let mut deflater = Deflater::new(window, level);
                    let mut stream = Vec::new();
                    for part in data.chunks(size) {
                        deflater.write(part, false, &mut stream);
                    }
                    deflater.write(&[], true, &mut stream);
                    assert!(stream == whole, "{window} {level} {size}");
                }
            }
        }
    }

    #[test]
    fn held_bytes_are_bounded() {
        // A long stream keeps the window, a block and the part being added, not all of the data.
        let mut deflater = Deflater::new(32768, 1);
        let mut stream = Vec::new();
        for _ in 0..200 {
            deflater.write(&[7; CHUNK], false, &mut stream);
            assert!(deflater.bytes.len() <= 9 * CHUNK, "{}", deflater.bytes.len());
        }
    }
}
