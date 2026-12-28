use std::sync::OnceLock;

use super::huffman::{
    Alphabet, DISTANCES, Entry, FIXED_DISTANCES, FIXED_LITERALS, Kind, LITERALS, Table,
};
use super::{CODE_LENGTH_ORDER, MAX_MATCH};

/// The room a call starts with for its output when the input is small.
const LEAST_OUTPUT: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InflateError {
    MoreInput,
    BlockType,
    StoredLength,
    Huffman,
    Distance,
}

/// The bits of a byte that is read in part, kept from one call to the next.
#[derive(Clone, Copy, Default)]
struct PartialByte {
    pending: u8,
    count: u32,
}

/// The unread bits, the next one lowest. Past the end of the input it supplies zeros and counts
/// them: whoever takes bits near the end calls `check` before trusting them.
#[derive(Clone, Copy)]
pub(super) struct BitReader<'a> {
    input: &'a [u8],
    offset: usize,
    /// Above `count` bits, this may already hold some of the bits at `offset`.
    buffer: u64,
    count: u32,
    missing: u32,
}

impl<'a> BitReader<'a> {
    fn new(input: &'a [u8], start: PartialByte) -> Self {
        Self { input, offset: 0, buffer: start.pending.into(), count: start.count, missing: 0 }
    }

    /// Makes at least 56 bits available.
    #[inline(always)]
    fn refill(&mut self) {
        if let Some(bytes) = self.input[self.offset..].first_chunk::<8>() {
            self.buffer |= u64::from_le_bytes(*bytes) << self.count;
            let taken = (63 - self.count) / 8;
            self.offset += taken as usize;
            self.count += taken * 8;
        } else {
            self.refill_at_end();
        }
    }

    #[inline(never)]
    fn refill_at_end(&mut self) {
        while self.count < 56 {
            match self.input.get(self.offset) {
                Some(&byte) => {
                    self.buffer |= u64::from(byte) << self.count;
                    self.offset += 1;
                }
                None => self.missing += 8,
            }
            self.count += 8;
        }
    }

    #[inline(always)]
    pub(super) fn peek(&self, count: u32) -> usize {
        (self.buffer & ((1 << count) - 1)) as usize
    }

    #[inline(always)]
    pub(super) fn skip(&mut self, count: u32) {
        self.buffer >>= count;
        self.count -= count;
    }

    #[inline(always)]
    fn take(&mut self, count: u32) -> usize {
        let value = self.peek(count);
        self.skip(count);
        value
    }

    /// Fails if any of the supplied zeros has been taken.
    fn check(&self) -> Result<(), InflateError> {
        if self.missing > self.count { Err(InflateError::MoreInput) } else { Ok(()) }
    }

    #[inline(never)]
    fn read(&mut self, count: u32) -> Result<usize, InflateError> {
        self.refill();
        let value = self.take(count);
        self.check()?;
        Ok(value)
    }

    fn read_code(&mut self, table: &Table) -> Result<Entry, InflateError> {
        self.refill();
        let entry = table.take(self);
        self.check()?;
        Ok(entry)
    }

    /// Hands the whole bytes that are buffered back to the input, and returns the rest.
    fn unread(&mut self) -> PartialByte {
        let count = self.count - self.missing;
        self.offset -= (count / 8) as usize;
        self.count = count % 8;
        self.missing = 0;
        self.buffer &= (1 << self.count) - 1;
        PartialByte { pending: self.buffer as u8, count: self.count }
    }

    /// Drops the bits up to the next byte boundary.
    fn align(&mut self) {
        self.unread();
        self.buffer = 0;
        self.count = 0;
    }

    /// The next `limit` bytes or what is left of them, at a byte boundary (after `align`).
    fn bytes(&mut self, limit: usize) -> &'a [u8] {
        self.unread();
        let rest = &self.input[self.offset..];
        let bytes = &rest[..rest.len().min(limit)];
        self.offset += bytes.len();
        bytes
    }
}

#[derive(Default)]
struct Codes {
    literals: Table,
    distances: Table,
}

impl Codes {
    /// The fixed codes, made once: a small input can hold millions of blocks without contents.
    fn fixed() -> &'static Self {
        static FIXED: OnceLock<Codes> = OnceLock::new();
        FIXED.get_or_init(|| Codes {
            literals: Table::new(&FIXED_LITERALS, Alphabet::Literals)
                .expect("RFC 1951 defines a complete fixed literal alphabet"),
            distances: Table::new(&FIXED_DISTANCES, Alphabet::Distances)
                .expect("RFC 1951 defines a complete fixed distance alphabet"),
        })
    }

    /// Reads the codes of a dynamic block, in the memory of the block before.
    fn read(&mut self, reader: &mut BitReader<'_>) -> Result<(), InflateError> {
        let literal_count = reader.read(5)? + 257;
        if literal_count > 286 {
            return Err(InflateError::Huffman);
        }
        let distance_count = reader.read(5)? + 1;
        let order_count = reader.read(4)? + 4;
        let mut code_lengths = [0; 19];
        for &symbol in &CODE_LENGTH_ORDER[..order_count] {
            code_lengths[symbol] = reader.read(3)? as u8;
        }
        let length_codes = Table::new(&code_lengths, Alphabet::CodeLengths)?;

        // A repeat may run from the literal lengths into the distance lengths.
        let mut lengths = [0; LITERALS + DISTANCES];
        let length_count = literal_count + distance_count;
        let mut index = 0;
        while index < length_count {
            let symbol = reader.read_code(&length_codes)?.value;
            let (length, count) = match symbol {
                0..=15 => (symbol as u8, 1),
                16 if index != 0 => (lengths[index - 1], reader.read(2)? + 3),
                17 => (0, reader.read(3)? + 3),
                18 => (0, reader.read(7)? + 11),
                _ => return Err(InflateError::Huffman),
            };
            if index + count > length_count {
                return Err(InflateError::Huffman);
            }
            lengths[index..index + count].fill(length);
            index += count;
        }
        if lengths[256] == 0 {
            return Err(InflateError::Huffman);
        }
        let (literals, distances) = lengths[..length_count].split_at(literal_count);
        self.literals.build(literals, Alphabet::Literals)?;
        self.distances.build(distances, Alphabet::Distances)
    }

    /// Takes the rest of a match, after the entry of its length. Together with the code of the
    /// length these are 48 bits at most.
    #[inline(always)]
    fn take_match(&self, length: Entry, reader: &mut BitReader<'_>) -> Match {
        let length = usize::from(length.value) + reader.take(u32::from(length.extra));
        let entry = self.distances.take(reader);
        let distance = usize::from(entry.value) + reader.take(u32::from(entry.extra));
        Match { distance, length, valid: entry.kind != Kind::Invalid }
    }
}

struct Match {
    distance: usize,
    length: usize,
    /// Whether the distance has a code.
    valid: bool,
}

/// The last bytes of the output of the earlier calls, as a ring of the size of the window.
struct History {
    window: usize,
    /// Empty until a call leaves output for a later one: a stream that ends in its first call, as
    /// most small ones do, never needs it.
    ring: Vec<u8>,
    next: usize,
    available: usize,
}

impl History {
    fn remember(&mut self, output: &[u8]) {
        if output.is_empty() {
            return;
        }
        let size = self.window;
        self.ring.resize(size, 0);
        self.available = (self.available + output.len()).min(size);
        let recent = &output[output.len().saturating_sub(size)..];
        let (before, after) = recent.split_at(recent.len().min(size - self.next));
        self.ring[self.next..self.next + before.len()].copy_from_slice(before);
        self.ring[..after.len()].copy_from_slice(after);
        self.next = (self.next + recent.len()) & (size - 1);
    }

    /// Whether a byte exists `distance` before the position `at` of the output, in the window.
    #[inline(always)]
    fn reaches(&self, at: usize, distance: usize) -> bool {
        distance <= self.window && distance <= self.available + at
    }

    /// Copies `length` bytes to `at` from `distance` before it, which `reaches` has allowed.
    #[inline(always)]
    fn copy(&self, output: &mut [u8], at: usize, distance: usize, length: usize) {
        if distance <= at {
            copy_within_output(output, at, distance, length);
        } else {
            self.copy_from_ring(output, at, distance, length);
        }
    }

    #[inline(never)]
    fn copy_from_ring(&self, output: &mut [u8], at: usize, distance: usize, length: usize) {
        let size = self.window;
        let before = distance - at;
        let mut source = (self.next + size - before) & (size - 1);
        let from_ring = before.min(length);
        let mut done = 0;
        while done < from_ring {
            let count = (from_ring - done).min(size - source);
            output[at + done..at + done + count]
                .copy_from_slice(&self.ring[source..source + count]);
            done += count;
            source = 0;
        }
        if done < length {
            copy_within_output(output, at + done, distance, length - done);
        }
    }
}

/// Copies `length` bytes to `at` from `distance` before it; the two ranges may overlap.
#[inline(always)]
fn copy_within_output(output: &mut [u8], at: usize, distance: usize, length: usize) {
    const BLOCK: usize = 16;
    let source = at - distance;
    if distance >= BLOCK && at + length + BLOCK <= output.len() {
        // Whole blocks are faster than the exact length. What lands past the end is not output
        // yet: it is written over, or cut off by the count that `pull` returns.
        let mut done = 0;
        while done < length {
            let from = source + done;
            output.copy_within(from..from + BLOCK, at + done);
            done += BLOCK;
        }
    } else {
        copy_overlapping(output, at, distance, length);
    }
}

#[inline(never)]
fn copy_overlapping(output: &mut [u8], at: usize, distance: usize, length: usize) {
    // Every pass doubles the part that can be copied without an overlap.
    let source = at - distance;
    let mut done = 0;
    while done < length {
        let count = (distance + done).min(length - done);
        output.copy_within(source..source + count, at + done);
        done += count;
    }
}

#[derive(Clone, Copy)]
enum Block {
    Header,
    Stored(usize),
    Fixed,
    Dynamic,
    Done,
}

pub(crate) struct Output {
    pub consumed: usize,
    pub bytes: Vec<u8>,
}

pub(crate) struct Inflater {
    bits: PartialByte,
    block: Block,
    last: bool,
    dynamic: Codes,
    /// The distance and what is left of a match that did not fit in the output.
    pending_match: Option<(usize, usize)>,
    history: History,
}

impl Inflater {
    /// `window` is a power of two.
    pub(crate) fn new(window: usize) -> Self {
        Self {
            bits: PartialByte::default(),
            block: Block::Header,
            last: false,
            dynamic: Codes::default(),
            pending_match: None,
            history: History { window, ring: Vec::new(), next: 0, available: 0 },
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        matches!(self.block, Block::Done)
    }

    // A short result means either the final block ended or more input is needed.
    pub(crate) fn pull(&mut self, input: &[u8], limit: usize) -> Result<Output, InflateError> {
        let mut reader = BitReader::new(input, self.bits);
        // Clearing all of a large limit would take longer than decoding a few bytes.
        let mut bytes = vec![0; limit.min(input.len().saturating_mul(4).max(LEAST_OUTPUT))];
        let mut filled = 0;
        while filled < limit && !self.is_done() {
            if filled == bytes.len() {
                bytes.resize(limit.min(2 * filled), 0);
            }
            // A header or token that the input ends in is left unread, so the caller can keep
            // the unread suffix and retry with more bytes.
            match self.step(&mut reader, &mut bytes, &mut filled) {
                Ok(()) => {}
                Err(InflateError::MoreInput) => break,
                Err(error) => return Err(error),
            }
        }
        self.bits = reader.unread();
        bytes.truncate(filled);
        if !self.is_done() {
            self.history.remember(&bytes);
        }
        Ok(Output { consumed: reader.offset, bytes })
    }

    /// Goes on to the end of the block, of the output or of the input. On `MoreInput`, `reader`
    /// is after the last complete header or token.
    fn step(
        &mut self,
        reader: &mut BitReader<'_>,
        output: &mut [u8],
        filled: &mut usize,
    ) -> Result<(), InflateError> {
        if let Some((distance, remaining)) = self.pending_match {
            let count = remaining.min(output.len() - *filled);
            self.history.copy(output, *filled, distance, count);
            *filled += count;
            self.pending_match = (remaining > count).then_some((distance, remaining - count));
            return Ok(());
        }

        match self.block {
            Block::Header => {
                let start = *reader;
                self.start_block(reader).inspect_err(|_| *reader = start)?;
            }
            Block::Stored(0) => self.end_block(reader),
            Block::Stored(remaining) => {
                let bytes = reader.bytes(remaining.min(output.len() - *filled));
                if bytes.is_empty() {
                    return Err(InflateError::MoreInput);
                }
                output[*filled..*filled + bytes.len()].copy_from_slice(bytes);
                *filled += bytes.len();
                self.block = Block::Stored(remaining - bytes.len());
            }
            Block::Fixed | Block::Dynamic => {
                if self.tokens(reader, output, filled)? {
                    self.end_block(reader);
                }
            }
            Block::Done => {}
        }
        Ok(())
    }

    fn start_block(&mut self, reader: &mut BitReader<'_>) -> Result<(), InflateError> {
        let last = reader.read(1)? != 0;
        self.block = match reader.read(2)? {
            0 => {
                reader.align();
                let length = reader.read(16)?;
                if reader.read(16)? != length ^ 0xffff {
                    return Err(InflateError::StoredLength);
                }
                Block::Stored(length)
            }
            1 => Block::Fixed,
            2 => {
                self.dynamic.read(reader)?;
                Block::Dynamic
            }
            _ => return Err(InflateError::BlockType),
        };
        self.last = last;
        Ok(())
    }

    fn end_block(&mut self, reader: &mut BitReader<'_>) {
        self.block = if self.last {
            reader.align();
            Block::Done
        } else {
            Block::Header
        };
    }

    /// Decodes the tokens of the current block. Returns whether the block ended.
    fn tokens(
        &mut self,
        reader: &mut BitReader<'_>,
        output: &mut [u8],
        filled: &mut usize,
    ) -> Result<bool, InflateError> {
        let codes = match self.block {
            Block::Dynamic => &self.dynamic,
            _ => Codes::fixed(),
        };
        let history = &self.history;
        let mut at = *filled;

        // Far from the ends of the input and the output, nothing has to be undone: two refills
        // take 14 bytes at most, and a round makes at most a literal and a match.
        while reader.input.len() - reader.offset >= 16 && output.len() - at > MAX_MATCH {
            reader.refill();
            let mut entry = codes.literals.take(reader);
            if entry.kind == Kind::Literal {
                output[at] = entry.value as u8;
                at += 1;
                entry = codes.literals.take(reader);
                if entry.kind == Kind::Literal {
                    output[at] = entry.value as u8;
                    at += 1;
                    continue;
                }
                reader.refill();
            }
            match entry.kind {
                Kind::Base => {}
                Kind::End => {
                    *filled = at;
                    return Ok(true);
                }
                _ => return Err(InflateError::Huffman),
            }
            let found = codes.take_match(entry, reader);
            if !found.valid {
                return Err(InflateError::Huffman);
            }
            if !history.reaches(at, found.distance) {
                return Err(InflateError::Distance);
            }
            history.copy(output, at, found.distance, found.length);
            at += found.length;
        }

        while at < output.len() {
            *filled = at;
            let start = *reader;
            let entry = reader.read_code(&codes.literals).inspect_err(|_| *reader = start)?;
            match entry.kind {
                Kind::Literal => {
                    output[at] = entry.value as u8;
                    at += 1;
                    continue;
                }
                Kind::Base => {}
                Kind::End => return Ok(true),
                _ => return Err(InflateError::Huffman),
            }
            let found = codes.take_match(entry, reader);
            reader.check().inspect_err(|_| *reader = start)?;
            if !found.valid {
                return Err(InflateError::Huffman);
            }
            if !history.reaches(at, found.distance) {
                return Err(InflateError::Distance);
            }
            let count = found.length.min(output.len() - at);
            history.copy(output, at, found.distance, count);
            at += count;
            if found.length > count {
                self.pending_match = Some((found.distance, found.length - count));
            }
        }
        *filled = at;
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Deflater;
    use super::*;

    fn deflate(data: &[u8], window: usize) -> Vec<u8> {
        let mut stream = Vec::new();
        Deflater::new(window, 2).write(data, true, &mut stream);
        stream
    }

    fn sample() -> Vec<u8> {
        // Literals of skewed counts, matches within and across the calls, and long runs.
        let mut data: Vec<u8> = (0..3000usize).map(|i| (i * i / 7 % 97 * (i % 3)) as u8).collect();
        data.extend_from_within(2800..);
        data.extend([5; 1000]);
        data.extend_from_within(3000..3100);
        data
    }

    #[test]
    fn sizes_of_the_calls_do_not_change_the_output() {
        // Tokens and matches are cut at every place, and matches reach into earlier output.
        let data = sample();
        for window in [256, 32768] {
            let stream = deflate(&data, window);
            for (step, limit) in [(1, 1), (1, 5000), (3, 7), (5000, 1), (5000, 300)] {
                let mut inflater = Inflater::new(window);
                let mut output = Vec::new();
                let (mut at, mut end) = (0, 0);
                while !inflater.is_done() {
                    let part = inflater.pull(&stream[at..end], limit).expect("the stream inflates");
                    at += part.consumed;
                    if part.bytes.len() < limit && !inflater.is_done() {
                        assert!(end < stream.len(), "{window} {step} {limit}");
                        end = stream.len().min(end + step);
                    }
                    output.extend(part.bytes);
                }
                assert_eq!(at, stream.len(), "{window} {step} {limit}");
                assert!(output == data, "{window} {step} {limit}");
            }
        }
    }

    #[test]
    fn a_cut_stream_is_short_and_not_an_error() {
        // The zeros supplied past the end must never pass for data.
        let data = sample();
        let stream = deflate(&data, 32768);
        for end in 0..stream.len() {
            let mut inflater = Inflater::new(32768);
            let output =
                inflater.pull(&stream[..end], data.len() + 1).expect("only more is needed");
            assert!(!inflater.is_done(), "{end}");
            assert!(data.starts_with(&output.bytes), "{end}");
        }
    }

    #[test]
    fn bytes_after_the_stream_stay_unread() {
        // The caller reads the checksum from there.
        let mut stream = deflate(b"some data", 32768);
        let size = stream.len();
        stream.extend([0xff; 20]);
        let mut inflater = Inflater::new(32768);
        let output = inflater.pull(&stream, 100).expect("the stream inflates");
        assert!(inflater.is_done());
        assert_eq!((output.consumed, &output.bytes[..]), (size, &b"some data"[..]));
    }

    #[test]
    fn blocks_without_contents_pass_quickly() {
        // Ten bits hold an empty block with the fixed codes. A table made for each of the four
        // million blocks would take minutes here.
        let block = 0b010u64;
        let four = block | block << 10 | block << 20 | block << 30;
        let mut stream = four.to_le_bytes()[..5].repeat(1_000_000);
        stream.extend([0b011, 0]);
        let mut inflater = Inflater::new(32768);
        let output = inflater.pull(&stream, 1).expect("the stream inflates");
        assert!(inflater.is_done());
        assert_eq!((output.consumed, output.bytes.len()), (stream.len(), 0));
    }
}
