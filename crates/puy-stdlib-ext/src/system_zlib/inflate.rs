use super::huffman::{Alphabet, FIXED_DISTANCES, FIXED_LITERALS, Huffman};
use super::{DISTANCE_BASES, DISTANCE_EXTRA, LENGTH_BASES, LENGTH_EXTRA};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InflateError {
    MoreInput,
    BlockType,
    StoredLength,
    Huffman,
    Distance,
}

#[derive(Clone, Copy, Default)]
struct BitBuffer {
    pending: u32,
    count: u8,
}

#[derive(Clone, Copy)]
pub(super) struct BitReader<'a> {
    input: &'a [u8],
    offset: usize,
    bits: BitBuffer,
}

impl BitReader<'_> {
    pub(super) fn read(&mut self, count: u8) -> Result<u16, InflateError> {
        while self.bits.count < count {
            let &byte = self.input.get(self.offset).ok_or(InflateError::MoreInput)?;
            self.bits.pending |= u32::from(byte) << self.bits.count;
            self.bits.count += 8;
            self.offset += 1;
        }
        let result = self.bits.pending & ((1 << count) - 1);
        self.bits.pending >>= count;
        self.bits.count -= count;
        Ok(result as u16)
    }

    fn align(&mut self) {
        self.bits = BitBuffer::default();
    }

    fn stored_bytes(&mut self, limit: usize) -> &[u8] {
        let end = self.offset + (self.input.len() - self.offset).min(limit);
        let bytes = &self.input[self.offset..end];
        self.offset = end;
        bytes
    }
}

struct Codes {
    literals: Huffman,
    distances: Huffman,
}

impl Codes {
    fn fixed() -> Self {
        Self {
            literals: Huffman::build(&FIXED_LITERALS, Alphabet::Literals)
                .expect("RFC 1951 defines a complete fixed literal alphabet"),
            distances: Huffman::build(&FIXED_DISTANCES, Alphabet::Distances)
                .expect("RFC 1951 defines a complete fixed distance alphabet"),
        }
    }

    fn dynamic(reader: &mut BitReader<'_>) -> Result<Self, InflateError> {
        const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

        let literal_count = usize::from(reader.read(5)?) + 257;
        if literal_count > 286 {
            return Err(InflateError::Huffman);
        }
        let distance_count = usize::from(reader.read(5)?) + 1;
        let order_count = usize::from(reader.read(4)?) + 4;
        let mut code_lengths = [0; 19];
        for &symbol in &ORDER[..order_count] {
            code_lengths[symbol] = reader.read(3)? as u8;
        }
        let length_codes = Huffman::build(&code_lengths, Alphabet::CodeLengths)?;

        let mut lengths = [0; 286 + 32];
        let length_count = literal_count + distance_count;
        let mut index = 0;
        while index < length_count {
            let symbol = length_codes.decode(reader)?;
            let (length, count) = match symbol {
                0..=15 => (symbol as u8, 1),
                16 if index != 0 => (lengths[index - 1], usize::from(reader.read(2)?) + 3),
                17 => (0, usize::from(reader.read(3)?) + 3),
                18 => (0, usize::from(reader.read(7)?) + 11),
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
        Ok(Self {
            literals: Huffman::build(&lengths[..literal_count], Alphabet::Literals)?,
            distances: Huffman::build(&lengths[literal_count..length_count], Alphabet::Distances)?,
        })
    }

    fn token(&self, reader: &mut BitReader<'_>) -> Result<Token, InflateError> {
        let symbol = self.literals.decode(reader)?;
        match symbol {
            0..=255 => Ok(Token::Literal(symbol as u8)),
            256 => Ok(Token::End),
            257..=285 => {
                let length_index = usize::from(symbol - 257);
                let length = usize::from(LENGTH_BASES[length_index])
                    + usize::from(reader.read(LENGTH_EXTRA[length_index])?);
                let distance_index = usize::from(self.distances.decode(reader)?);
                let base = *DISTANCE_BASES.get(distance_index).ok_or(InflateError::Huffman)?;
                let distance = usize::from(base)
                    + usize::from(reader.read(DISTANCE_EXTRA[distance_index])?);
                Ok(Token::Match { distance, length })
            }
            _ => Err(InflateError::Huffman),
        }
    }
}

enum Token {
    Literal(u8),
    Match { distance: usize, length: usize },
    End,
}

#[derive(Clone, Copy)]
enum Block {
    Header,
    Stored(usize),
    Coded,
    Done,
}

pub(crate) struct Output {
    pub consumed: usize,
    pub bytes: Vec<u8>,
}

pub(crate) struct Inflater {
    bits: BitBuffer,
    block: Block,
    last: bool,
    fixed: Codes,
    dynamic: Option<Box<Codes>>,
    pending_match: Option<(usize, usize)>,
    window: Vec<u8>,
    next: usize,
    available: usize,
}

impl Inflater {
    pub(crate) fn new(window: usize) -> Self {
        Self {
            bits: BitBuffer::default(),
            block: Block::Header,
            last: false,
            fixed: Codes::fixed(),
            dynamic: None,
            pending_match: None,
            window: vec![0; window],
            next: 0,
            available: 0,
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        matches!(self.block, Block::Done)
    }

    // A short result means either the final block ended or more input is needed.
    pub(crate) fn pull(&mut self, input: &[u8], limit: usize) -> Result<Output, InflateError> {
        let mut reader = BitReader { input, offset: 0, bits: self.bits };
        let mut bytes = Vec::with_capacity(limit);
        while bytes.len() < limit && !self.is_done() {
            // Commit bits only after a complete header or token, so the caller can keep
            // the unread suffix and retry a split header/token with more bytes.
            let mut trial = reader;
            match self.step(&mut trial, &mut bytes, limit) {
                Ok(()) => reader = trial,
                Err(InflateError::MoreInput) => break,
                Err(error) => return Err(error),
            }
        }
        self.bits = reader.bits;
        Ok(Output { consumed: reader.offset, bytes })
    }

    fn step(
        &mut self,
        reader: &mut BitReader<'_>,
        output: &mut Vec<u8>,
        limit: usize,
    ) -> Result<(), InflateError> {
        if let Some((distance, remaining)) = self.pending_match {
            let count = remaining.min(limit - output.len());
            let mask = self.window.len() - 1;
            for _ in 0..count {
                let byte = self.window[(self.next.wrapping_sub(distance)) & mask];
                self.remember(byte);
                output.push(byte);
            }
            self.pending_match = (remaining > count).then_some((distance, remaining - count));
            return Ok(());
        }

        match self.block {
            Block::Header => self.start_block(reader)?,
            Block::Stored(0) => self.end_block(reader),
            Block::Stored(remaining) => {
                let bytes = reader.stored_bytes(remaining.min(limit - output.len()));
                if bytes.is_empty() {
                    return Err(InflateError::MoreInput);
                }
                for &byte in bytes {
                    self.remember(byte);
                }
                output.extend_from_slice(bytes);
                self.block = Block::Stored(remaining - bytes.len());
            }
            Block::Coded => {
                let codes = self.dynamic.as_deref().unwrap_or(&self.fixed);
                match codes.token(reader)? {
                    Token::Literal(byte) => {
                        self.remember(byte);
                        output.push(byte);
                    }
                    Token::Match { distance, length } => {
                        if distance > self.available {
                            return Err(InflateError::Distance);
                        }
                        self.pending_match = Some((distance, length));
                    }
                    Token::End => self.end_block(reader),
                }
            }
            Block::Done => {}
        }
        Ok(())
    }

    fn start_block(&mut self, reader: &mut BitReader<'_>) -> Result<(), InflateError> {
        let last = reader.read(1)? != 0;
        match reader.read(2)? {
            0 => {
                reader.align();
                let length = reader.read(16)?;
                if reader.read(16)? != !length {
                    return Err(InflateError::StoredLength);
                }
                self.block = Block::Stored(usize::from(length));
            }
            1 => {
                self.dynamic = None;
                self.block = Block::Coded;
            }
            2 => {
                self.dynamic = Some(Box::new(Codes::dynamic(reader)?));
                self.block = Block::Coded;
            }
            _ => return Err(InflateError::BlockType),
        }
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

    fn remember(&mut self, byte: u8) {
        self.window[self.next] = byte;
        self.next = (self.next + 1) & (self.window.len() - 1);
        self.available = (self.available + 1).min(self.window.len());
    }
}
