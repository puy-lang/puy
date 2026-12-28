//! Reading JPEG (`docs/spec/stdlib/Puy.Imaging/JpegRead.md`), from ITU-T T.81 and T.871: the
//! baseline, extended and progressive processes with Huffman codes and 8 bits a sample, in gray,
//! YCbCr or RGB.

use crate::memory::{filled, reserve};
use super::{Failure, Info, dct, exif};

/// The bytes of a pixel of `TPixelImage`: R, G, B, A.
const PIXEL: usize = 4;
/// The samples of a block.
const BLOCK: usize = 64;
/// More than what is held beside the samples, the coefficients and the pixels: the tables.
const TABLE_MEMORY: u64 = 64 * 1024;
/// The blocks that all scans together may go over: many times what the usual ten scans of an
/// image of the default limit need. A scan can go over all blocks with a few bytes, so without
/// this limit a small file could keep the reader busy for a long time.
const MAX_VISITS: usize = 100_000_000;

const CUT_OFF: Failure = Failure::Data("the data ends too early");
const SEGMENT: Failure = Failure::Data("a segment is not valid");
const ORDER: Failure = Failure::Data("a segment is missing, repeated or out of place");
const TABLES: Failure = Failure::Data("a Huffman table is not valid");
const CODES: Failure = Failure::Data("the compressed data is damaged");
const SCANS: Failure = Failure::Data("the scans do not follow each other as they have to");
const TOO_MANY_SCANS: Failure = Failure::Data("the scans go over the image too many times");
const RESTART: Failure = Failure::Data("a restart marker is missing or out of place");
const TOO_SHORT: Failure = Failure::Data("the data is too short for the size of the image");
const NO_HEIGHT: Failure = Failure::Data("a height after the image data is not supported");

/// The position in a block (row * 8 + column) of every coefficient in the order of the file.
pub const ZIGZAG: [u8; BLOCK] = zigzag();

const fn zigzag() -> [u8; BLOCK] {
    let mut order = [0; BLOCK];
    let mut index = 0;
    // Along the diagonals, whose places have the same sum of row and column: up to the right if
    // the sum is even, down to the left if it is odd
    let mut sum = 0;
    while sum < 15 {
        let mut step = 0;
        while step <= sum {
            let (row, column) =
                if sum % 2 == 0 { (sum - step, step) } else { (step, sum - step) };
            if row < 8 && column < 8 {
                order[index] = (row * 8 + column) as u8;
                index += 1;
            }
            step += 1;
        }
        sum += 1;
    }
    order
}

// ---- The segments ----

pub mod marker {
    pub const TEM: u8 = 0x01;
    /// The first of the frame headers, which go up to 0xcf with three others among them.
    pub const SOF0: u8 = 0xc0;
    pub const SOF1: u8 = 0xc1;
    pub const SOF2: u8 = 0xc2;
    pub const DHT: u8 = 0xc4;
    pub const JPG: u8 = 0xc8;
    pub const DAC: u8 = 0xcc;
    pub const SOF15: u8 = 0xcf;
    pub const RST0: u8 = 0xd0;
    pub const RST7: u8 = 0xd7;
    pub const EOI: u8 = 0xd9;
    pub const SOS: u8 = 0xda;
    pub const DQT: u8 = 0xdb;
    pub const DNL: u8 = 0xdc;
    pub const DRI: u8 = 0xdd;
    /// The header of a hierarchical image, with the layout of a frame header.
    pub const DHP: u8 = 0xde;
    pub const APP0: u8 = 0xe0;
    pub const APP1: u8 = 0xe1;
    pub const APP14: u8 = 0xee;
    pub const APP15: u8 = 0xef;
    pub const COM: u8 = 0xfe;

    /// Whether the segment is a frame header, of a process that can be read or not.
    pub fn is_frame(marker: u8) -> bool {
        matches!(marker, SOF0..=SOF15 | DHP) && !matches!(marker, DHT | JPG | DAC)
    }
}

/// The file with the place it is read at.
struct Input<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Input<'a> {
    fn new(source: &[u8]) -> Result<Input<'_>, Failure> {
        if !source.starts_with(&[0xff, 0xd8]) {
            return Err(Failure::Data("the signature is not the one of a JPEG"));
        }
        Ok(Input { data: source, position: 2 })
    }

    /// Moves behind the next marker and returns it. What comes before it is skipped: the rest of
    /// the coded data, bytes that fill up, and bytes that should not be there.
    fn next_marker(&mut self) -> Result<u8, Failure> {
        loop {
            match self.data.get(self.position..) {
                Some([0xff, 0 | 0xff, ..]) => self.position += 1,
                Some([0xff, marker, ..]) => {
                    self.position += 2;
                    return Ok(*marker);
                }
                Some([_, _, ..]) => self.position += 1,
                _ => return Err(CUT_OFF),
            }
        }
    }

    /// The next marker that starts a segment or ends the image.
    fn next_segment_marker(&mut self) -> Result<u8, Failure> {
        loop {
            match self.next_marker()? {
                // They stand alone. After the end of a scan they mean nothing
                marker::TEM | marker::RST0..=marker::RST7 => {}
                marker => return Ok(marker),
            }
        }
    }

    /// The contents of the segment whose marker was just read.
    fn segment(&mut self) -> Result<&'a [u8], Failure> {
        let rest = self.data.get(self.position..).ok_or(CUT_OFF)?;
        let length = rest.first_chunk::<2>().ok_or(CUT_OFF)?;
        let length = usize::from(u16::from_be_bytes(*length));
        if length < 2 {
            return Err(SEGMENT);
        }
        let contents = rest.get(2..length).ok_or(CUT_OFF)?;
        self.position += length;
        Ok(contents)
    }
}

/// Reads the header of the frame, and the orientation if it comes before the first scan.
pub fn info(source: &[u8]) -> Result<Info, Failure> {
    let mut input = Input::new(source)?;
    let mut orientation = None;
    let frame = loop {
        let marker = input.next_segment_marker()?;
        if matches!(marker, marker::SOS | marker::EOI) {
            return Err(ORDER);
        }
        let segment = input.segment()?;
        if marker::is_frame(marker) {
            break Frame::parse(marker, segment)?;
        }
        orientation = orientation.or_else(|| read_exif(marker, segment));
    };
    // The data may end anywhere from here on. What is wrong before the first scan keeps `decode`
    // from reading the pixels, so its reasons are given
    let rest = loop {
        match input.next_segment_marker() {
            Ok(marker::SOS) => break Ok(()),
            Ok(marker::EOI) => break Err(ORDER),
            Ok(marker::DNL) => break Err(NO_HEIGHT),
            Ok(marker) if marker::is_frame(marker) => break Err(ORDER),
            Ok(marker) => match input.segment() {
                Ok(segment) => orientation = orientation.or_else(|| read_exif(marker, segment)),
                Err(failure) => break Err(failure),
            },
            Err(failure) => break Err(failure),
        }
    };
    let readable = match frame.refusal {
        Some(reason) => Err(Failure::Data(reason)),
        None => rest.and_then(|()| frame.check_length(source.len())),
    };
    Ok(Info {
        width: frame.width as i32,
        height: frame.height as i32,
        orientation: orientation.unwrap_or(exif::UPRIGHT),
        memory: frame.memory(),
        readable,
    })
}

/// The orientation if the segment holds Exif data.
fn read_exif(marker: u8, segment: &[u8]) -> Option<i32> {
    if marker != marker::APP1 {
        return None;
    }
    segment.strip_prefix(b"Exif\0\0").map(exif::orientation)
}

/// Reads the pixels: R, G, B, A of each, as the image is stored.
pub fn decode(source: &[u8]) -> Result<Vec<u8>, Failure> {
    decode_within(source, MAX_VISITS)
}

/// Fails if the scans go over more than `most_visits` blocks.
fn decode_within(source: &[u8], most_visits: usize) -> Result<Vec<u8>, Failure> {
    let mut input = Input::new(source)?;
    let mut tables = Tables::default();
    let mut frame: Option<Frame> = None;
    let mut restart_interval = 0;
    let mut kind = ColorHints::default();
    let mut visits = 0;
    loop {
        let marker = input.next_segment_marker()?;
        if marker == marker::EOI {
            break;
        }
        let segment = input.segment()?;
        match marker {
            marker::DQT => tables.read_quantization(segment)?,
            marker::DHT => tables.read_huffman(segment)?,
            marker::DRI => {
                let bytes = segment.try_into().map_err(|_| SEGMENT)?;
                restart_interval = usize::from(u16::from_be_bytes(bytes));
            }
            marker::SOS => {
                let frame = frame.as_mut().ok_or(ORDER)?;
                let scan = Scan::parse(segment, frame)?;
                for component in scan.components(frame) {
                    let (columns, rows) = component.grid(scan.interleaved);
                    visits += columns * rows;
                    // A later segment may replace the table that this component uses
                    if component.steps.is_none() {
                        let table = tables.quantization[component.quantization];
                        component.steps = Some(table.ok_or(ORDER)?);
                    }
                }
                if visits > most_visits {
                    return Err(TOO_MANY_SCANS);
                }
                read_scan(&mut input, frame, &scan, &tables, restart_interval)?;
            }
            marker::DNL => return Err(NO_HEIGHT),
            marker::APP0..=marker::APP15 => kind.read(marker, segment),
            // Arithmetic codes, which only frames that are refused use
            marker::COM | marker::DAC => {}
            _ if !marker::is_frame(marker) => return Err(SEGMENT),
            _ if frame.is_some() => return Err(ORDER),
            _ => {
                let mut new = Frame::parse(marker, segment)?;
                if let Some(reason) = new.refusal {
                    return Err(Failure::Data(reason));
                }
                new.check_length(source.len())?;
                new.allocate()?;
                frame = Some(new);
            }
        }
    }
    let mut frame = frame.ok_or(ORDER)?;
    // The first scan of a component always has the coefficient of the frequency 0
    if frame.components.iter().any(|component| component.precision[0].is_none()) {
        return Err(ORDER);
    }
    if frame.progressive {
        frame.components.iter_mut().try_for_each(Component::transform)?;
    }
    frame.pixels(kind.is_rgb(&frame))
}

/// What tells whether three components are RGB or YCbCr.
#[derive(Default)]
struct ColorHints {
    jfif: bool,
    /// The number of the transformation in the segment of Adobe; 0 is none.
    adobe: Option<u8>,
}

impl ColorHints {
    fn read(&mut self, marker: u8, segment: &[u8]) {
        if marker == marker::APP0 && segment.starts_with(b"JFIF\0") {
            self.jfif = true;
        } else if marker == marker::APP14
            && let Some(rest) = segment.strip_prefix(b"Adobe")
            // After the version and the flags, of 2 bytes each
            && let Some(&transformation) = rest.get(6)
        {
            self.adobe = Some(transformation);
        }
    }

    fn is_rgb(&self, frame: &Frame) -> bool {
        // JFIF only knows YCbCr
        !self.jfif
            && match self.adobe {
                Some(transformation) => transformation == 0,
                // Some files only name their components
                None => frame.components.iter().map(|c| c.id).eq(*b"RGB"),
            }
    }
}

// ---- The tables ----

#[derive(Default)]
struct Tables {
    /// The steps of the coefficients, row by row.
    quantization: [Option<[u16; BLOCK]>; 4],
    dc: [Option<Huffman>; 4],
    ac: [Option<Huffman>; 4],
}

impl Tables {
    fn read_quantization(&mut self, mut segment: &[u8]) -> Result<(), Failure> {
        while let Some((&head, rest)) = segment.split_first() {
            let (wide, number) = (head >> 4, usize::from(head & 15));
            let slot = self.quantization.get_mut(number).ok_or(SEGMENT)?;
            if wide > 1 {
                return Err(SEGMENT);
            }
            let bytes = usize::from(wide) + 1;
            let (steps, rest) = rest.split_at_checked(BLOCK * bytes).ok_or(SEGMENT)?;
            let mut table = [0; BLOCK];
            for (step, place) in steps.chunks_exact(bytes).zip(ZIGZAG) {
                table[usize::from(place)] =
                    step.iter().fold(0, |value, &byte| value << 8 | u16::from(byte));
            }
            *slot = Some(table);
            segment = rest;
        }
        Ok(())
    }

    fn read_huffman(&mut self, mut segment: &[u8]) -> Result<(), Failure> {
        while let Some((&head, rest)) = segment.split_first() {
            let (class, number) = (head >> 4, usize::from(head & 15));
            let tables = match class {
                0 => &mut self.dc,
                1 => &mut self.ac,
                _ => return Err(TABLES),
            };
            let slot = tables.get_mut(number).ok_or(TABLES)?;
            let (counts, rest) = rest.split_first_chunk().ok_or(TABLES)?;
            let total = counts.iter().map(|&count| usize::from(count)).sum();
            let (values, rest) = rest.split_at_checked(total).ok_or(TABLES)?;
            // The values are the sizes of the differences, which `Bits::signed` takes up to 15 of
            if class == 0 && values.iter().any(|&value| value > 15) {
                return Err(TABLES);
            }
            *slot = Some(Huffman::new(counts, values)?);
            segment = rest;
        }
        Ok(())
    }
}

struct Huffman {
    /// The value and the length of the code that the next [`Huffman::SHORT`] bits start with;
    /// the length is 0 if the code is longer or there is none.
    short: [(u8, u8); 1 << Huffman::SHORT],
    /// For every length: the end of its codes, moved to the top of 16 bits, and what to add to a
    /// code to get the index of its value.
    ends: [u32; 17],
    offsets: [i32; 17],
    values: Vec<u8>,
}

impl Huffman {
    const SHORT: usize = 9;

    /// `counts` has the number of codes of every length from 1. The codes of a length count up,
    /// from twice the end of the codes that are one bit shorter.
    fn new(counts: &[u8; 16], values: &[u8]) -> Result<Huffman, Failure> {
        let mut table = Huffman {
            short: [(0, 0); 1 << Huffman::SHORT],
            ends: [0; 17],
            offsets: [0; 17],
            values: values.to_vec(),
        };
        let mut code = 0usize;
        let mut index = 0usize;
        for (length, &count) in (1..).zip(counts) {
            let count = usize::from(count);
            if code + count > 1 << length {
                return Err(TABLES);
            }
            table.offsets[length] = index as i32 - code as i32;
            for &value in &values[index..index + count] {
                if length <= Huffman::SHORT {
                    let free = Huffman::SHORT - length;
                    table.short[code << free..(code + 1) << free].fill((value, length as u8));
                }
                code += 1;
            }
            index += count;
            table.ends[length] = (code << (16 - length)) as u32;
            code <<= 1;
        }
        Ok(table)
    }
}

/// The bits of the coded data, the next one highest. Where a marker or the end of the file
/// follows, it gives zeros and counts them.
struct Bits<'a> {
    input: &'a [u8],
    position: usize,
    buffer: u64,
    count: u32,
    /// How many of the bits given since the last marker are not in the file.
    missing: u32,
}

impl Bits<'_> {
    /// Makes at least 32 bits available: a code (16) and the bits that follow it (15).
    #[inline(always)]
    fn refill(&mut self) {
        if self.count >= 32 {
            return;
        }
        if let Some(bytes) = self.input.get(self.position..).and_then(|rest| rest.first_chunk())
            && !bytes.contains(&0xff)
        {
            self.buffer |= u64::from(u32::from_be_bytes(*bytes)) << (32 - self.count);
            self.count += 32;
            self.position += 4;
            return;
        }
        self.refill_bytes();
    }

    fn refill_bytes(&mut self) {
        while self.count <= 56 {
            let byte = match self.input.get(self.position..) {
                // A zero follows a byte 0xff of the data; anything else makes it a marker
                Some([0xff, 0, ..]) => {
                    self.position += 2;
                    0xff
                }
                Some([byte, ..]) if *byte != 0xff => {
                    self.position += 1;
                    *byte
                }
                _ => {
                    self.missing += 8;
                    0
                }
            };
            self.buffer |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    /// Takes 1 to 16 bits.
    #[inline(always)]
    fn take(&mut self, count: u32) -> i32 {
        let value = (self.buffer >> (64 - count)) as i32;
        self.buffer <<= count;
        self.count -= count;
        value
    }

    /// The value of the next code.
    #[inline(always)]
    fn code(&mut self, table: &Huffman) -> Result<u8, Failure> {
        let (value, length) = table.short[(self.buffer >> (64 - Huffman::SHORT)) as usize];
        if length != 0 {
            self.take(u32::from(length));
            return Ok(value);
        }
        let next = (self.buffer >> 48) as u32;
        let length = (Huffman::SHORT + 1..=16)
            .find(|&length| next < table.ends[length])
            .ok_or(CODES)?;
        let code = self.take(length as u32);
        Ok(table.values[(code + table.offsets[length]) as usize])
    }

    /// A number of `size` bits (0 to 15): the lower half of the values stands for negative ones.
    #[inline(always)]
    fn signed(&mut self, size: u32) -> i32 {
        if size == 0 {
            return 0;
        }
        let value = self.take(size);
        if value < 1 << (size - 1) { value - (1 << size) + 1 } else { value }
    }

    /// Fails if bits were taken that are not in the file.
    #[inline(always)]
    fn check(&self) -> Result<(), Failure> {
        if self.missing > self.count { Err(CUT_OFF) } else { Ok(()) }
    }

    /// Goes to the restart marker with this number, 0 to 7, and starts again behind it.
    fn restart(&mut self, number: u8) -> Result<(), Failure> {
        let mut input = Input { data: self.input, position: self.position };
        if input.next_marker()? != marker::RST0 + number {
            return Err(RESTART);
        }
        *self = Bits { input: self.input, position: input.position, buffer: 0, count: 0, missing: 0 };
        Ok(())
    }
}

// ---- The frame ----

struct Component {
    id: u8,
    /// The blocks in every MCU: the smallest part of the image that has whole blocks of all
    /// components.
    horizontal: usize,
    vertical: usize,
    /// The number of the table of the steps, and that table at the first scan of the component.
    quantization: usize,
    steps: Option<[u16; BLOCK]>,
    /// The blocks of a row and of a column, with those that only fill up the last MCU.
    columns: usize,
    rows: usize,
    /// The same without the filling: what a scan of this component alone holds.
    own_columns: usize,
    own_rows: usize,
    /// The samples, `columns * 8` in a row.
    plane: Vec<u8>,
    /// Every block of a progressive image.
    coefficients: Vec<[i16; BLOCK]>,
    /// How many low bits are still missing from each coefficient, in the order of the file;
    /// `None` before its first scan.
    precision: [Option<u8>; BLOCK],
}

struct Frame {
    width: usize,
    height: usize,
    progressive: bool,
    /// The largest of the components.
    horizontal: usize,
    vertical: usize,
    /// Empty if there is a `refusal`.
    components: Vec<Component>,
    /// Why this kind of image cannot be read.
    refusal: Option<&'static str>,
}

impl Frame {
    /// Allocates nothing large.
    fn parse(marker: u8, segment: &[u8]) -> Result<Frame, Failure> {
        const HEADER: Failure = Failure::Data("the header is not valid");
        let [bits, h1, h0, w1, w0, count, parts @ ..] = segment else {
            return Err(HEADER);
        };
        let height = usize::from(u16::from_be_bytes([*h1, *h0]));
        let width = usize::from(u16::from_be_bytes([*w1, *w0]));
        let (parts, rest) = parts.as_chunks::<3>();
        if width == 0 || parts.is_empty() || parts.len() != usize::from(*count) || !rest.is_empty()
        {
            return Err(HEADER);
        }
        if height == 0 {
            return Err(NO_HEIGHT);
        }
        let mut frame = Frame {
            width,
            height,
            progressive: marker == marker::SOF2,
            horizontal: 1,
            vertical: 1,
            components: Vec::new(),
            refusal: None,
        };
        frame.refusal = match (marker, bits, count) {
            (marker::SOF0..=marker::SOF2, 8, 1 | 3) => None,
            (marker::SOF0..=marker::SOF2, 8, _) => {
                Some("only gray, YCbCr and RGB images are supported")
            }
            (marker::SOF1 | marker::SOF2, 12, _) => Some("12 bits a sample are not supported"),
            (marker::SOF0..=marker::SOF2, ..) => return Err(HEADER),
            _ => Some("lossless, hierarchical and arithmetic coding are not supported"),
        };
        if frame.refusal.is_some() {
            return Ok(frame);
        }
        for &[id, sampling, quantization] in parts {
            let (horizontal, vertical) = (usize::from(sampling >> 4), usize::from(sampling & 15));
            let valid = (1..=4).contains(&horizontal) && (1..=4).contains(&vertical);
            let known = frame.components.iter().any(|component| component.id == id);
            if !valid || known || quantization > 3 {
                return Err(HEADER);
            }
            // The blocks of an only component come one by one whatever its factors are
            let (horizontal, vertical) = if *count == 1 { (1, 1) } else { (horizontal, vertical) };
            frame.horizontal = frame.horizontal.max(horizontal);
            frame.vertical = frame.vertical.max(vertical);
            frame.components.push(Component {
                id,
                horizontal,
                vertical,
                quantization: usize::from(quantization),
                steps: None,
                columns: 0,
                rows: 0,
                own_columns: 0,
                own_rows: 0,
                plane: Vec::new(),
                coefficients: Vec::new(),
                precision: [None; BLOCK],
            });
        }
        let (mcu_columns, mcu_rows) = frame.mcus();
        let (mcu_width, mcu_height) = (8 * frame.horizontal, 8 * frame.vertical);
        for component in &mut frame.components {
            let (horizontal, vertical) = (component.horizontal, component.vertical);
            component.columns = mcu_columns * horizontal;
            component.rows = mcu_rows * vertical;
            component.own_columns = (width * horizontal).div_ceil(mcu_width);
            component.own_rows = (height * vertical).div_ceil(mcu_height);
            let whole = frame.horizontal.is_multiple_of(horizontal)
                && frame.vertical.is_multiple_of(vertical);
            if !whole {
                frame.refusal = Some("this subsampling of the colors is not supported");
            }
        }
        if frame.refusal.is_some() {
            frame.components.clear();
        }
        Ok(frame)
    }

    /// The columns and the rows of the MCUs.
    fn mcus(&self) -> (usize, usize) {
        (self.width.div_ceil(8 * self.horizontal), self.height.div_ceil(8 * self.vertical))
    }

    /// Fails if a file of `size` bytes cannot hold the image: every block takes at least one bit,
    /// in the scan of its coefficient of the frequency 0.
    fn check_length(&self, size: usize) -> Result<(), Failure> {
        let blocks: usize = self.components.iter().map(|c| c.own_columns * c.own_rows).sum();
        if blocks / 8 > size { Err(TOO_SHORT) } else { Ok(()) }
    }

    /// The bytes of the pixels, in 64 bits as this may not fit in memory.
    fn pixel_bytes(&self) -> u64 {
        self.width as u64 * self.height as u64 * PIXEL as u64
    }

    /// The most bytes that [`decode`] holds at one time.
    fn memory(&self) -> u64 {
        let samples = |component: &Component| {
            component.columns as u64 * component.rows as u64 * BLOCK as u64
        };
        let planes: u64 = self.components.iter().map(samples).sum();
        // The rows of samples and of sums
        let rows = 5 * self.width as u64;
        let mut most = planes + self.pixel_bytes() + rows;
        if self.progressive {
            // The coefficients of a component are given up when its samples are made
            let mut held = 2 * planes;
            for component in &self.components {
                held += samples(component);
                most = most.max(held);
                held -= 2 * samples(component);
            }
        }
        most + TABLE_MEMORY
    }

    fn allocate(&mut self) -> Result<(), Failure> {
        // The blocks are at most three times the pixels and what fills up the edges, so that their
        // number does not overflow for an image that passes
        if i32::try_from(self.pixel_bytes()).is_err() {
            return Err(Failure::Data("the pixels do not fit in one TBytes"));
        }
        for component in &mut self.components {
            let blocks = component.columns * component.rows;
            if self.progressive {
                component.coefficients = filled(blocks, [0; BLOCK])?;
            } else {
                component.plane = filled(blocks * BLOCK, 0)?;
            }
        }
        Ok(())
    }
}

// ---- The scans ----

struct Scan {
    /// By the index of the component: the numbers of its DC and AC tables if it is in the scan.
    parts: [Option<(usize, usize)>; 3],
    /// Whether the scan has more than one component, which come by turns then.
    interleaved: bool,
    /// The coefficients, in the order of the file.
    start: usize,
    end: usize,
    /// The low bits that were missing before the scan (0 if it is the first) and are after it.
    high: u8,
    low: u8,
}

impl Scan {
    /// Also checks that the scan goes on from what the scans before it have read, and notes it.
    fn parse(segment: &[u8], frame: &mut Frame) -> Result<Scan, Failure> {
        let (&count, rest) = segment.split_first().ok_or(SEGMENT)?;
        let (parts, rest) = rest.split_at_checked(2 * usize::from(count)).ok_or(SEGMENT)?;
        let &[start, end, approximation] = rest else {
            return Err(SEGMENT);
        };
        let mut scan = Scan {
            parts: [None; 3],
            interleaved: count > 1,
            start: usize::from(start),
            end: usize::from(end),
            high: approximation >> 4,
            low: approximation & 15,
        };
        let mut next = 0;
        for &[id, tables] in parts.as_chunks::<2>().0 {
            // The components stand in the order of the frame
            let index = (next..frame.components.len())
                .find(|&index| frame.components[index].id == id)
                .ok_or(SEGMENT)?;
            let (dc, ac) = (usize::from(tables >> 4), usize::from(tables & 15));
            if dc > 3 || ac > 3 {
                return Err(SEGMENT);
            }
            scan.parts[index] = Some((dc, ac));
            next = index + 1;
        }
        if count == 0 {
            return Err(SEGMENT);
        }
        if !frame.progressive {
            // Some writers leave other values here, which mean nothing for these processes
            (scan.start, scan.end, scan.high, scan.low) = (0, 63, 0, 0);
        } else if scan.end >= BLOCK || scan.start > scan.end || scan.low > 13 {
            return Err(SCANS);
        } else if scan.start == 0 && scan.end > 0 || scan.start > 0 && scan.interleaved {
            // The coefficient of the frequency 0 has scans of its own, and only those may have
            // more than one component
            return Err(SCANS);
        }
        for component in scan.components(frame) {
            if scan.start > 0 && component.precision[0].is_none() {
                return Err(SCANS);
            }
            for missing in &mut component.precision[scan.start..=scan.end] {
                let continues = match *missing {
                    None => scan.high == 0,
                    Some(low) => scan.high == low && scan.low + 1 == low,
                };
                if !continues {
                    return Err(SCANS);
                }
                *missing = Some(scan.low);
            }
        }
        Ok(scan)
    }

    fn components<'a>(&'a self, frame: &'a mut Frame) -> impl Iterator<Item = &'a mut Component> {
        let parts = self.parts.iter();
        frame.components.iter_mut().zip(parts).filter_map(|(c, part)| part.is_some().then_some(c))
    }
}

/// How a scan codes the blocks, with the tables it needs.
enum Coding<'a> {
    /// Whole blocks.
    Sequential { dc: &'a Huffman, ac: &'a Huffman },
    FirstDc(&'a Huffman),
    RefineDc,
    FirstAc(&'a Huffman),
    RefineAc(&'a Huffman),
}

struct Part<'a> {
    component: &'a mut Component,
    coding: Coding<'a>,
    /// The blocks in every step of the scan.
    across: usize,
    down: usize,
    /// The coefficient of the frequency 0 of the last block.
    previous: i32,
}

/// Reads the data of a scan, which `input` is at the start of, and moves `input` behind it.
fn read_scan(
    input: &mut Input,
    frame: &mut Frame,
    scan: &Scan,
    tables: &Tables,
    restart_interval: usize,
) -> Result<(), Failure> {
    let progressive = frame.progressive;
    let (mut columns, mut rows) = frame.mcus();
    let mut parts: Vec<Part> = Vec::new();
    for (component, tables_of) in frame.components.iter_mut().zip(scan.parts) {
        let Some((dc, ac)) = tables_of else {
            continue;
        };
        let (dc, ac) = (tables.dc[dc].as_ref().ok_or(ORDER), tables.ac[ac].as_ref().ok_or(ORDER));
        let coding = match (progressive, scan.start, scan.high) {
            (false, ..) => Coding::Sequential { dc: dc?, ac: ac? },
            (true, 0, 0) => Coding::FirstDc(dc?),
            (true, 0, _) => Coding::RefineDc,
            (true, _, 0) => Coding::FirstAc(ac?),
            (true, ..) => Coding::RefineAc(ac?),
        };
        let (mut across, mut down) = (component.horizontal, component.vertical);
        if !scan.interleaved {
            (columns, rows) = component.grid(false);
            (across, down) = (1, 1);
        }
        parts.push(Part { component, coding, across, down, previous: 0 });
    }

    let mut bits =
        Bits { input: input.data, position: input.position, buffer: 0, count: 0, missing: 0 };
    // The blocks that a run of ends of blocks still covers
    let mut end_run = 0u32;
    let mut until_restart = restart_interval;
    let mut restarts = 0;
    for row in 0..rows {
        for column in 0..columns {
            if restart_interval != 0 {
                if until_restart == 0 {
                    bits.restart(restarts)?;
                    restarts = (restarts + 1) % 8;
                    until_restart = restart_interval;
                    end_run = 0;
                    parts.iter_mut().for_each(|part| part.previous = 0);
                }
                until_restart -= 1;
            }
            for part in &mut parts {
                for y in row * part.down..(row + 1) * part.down {
                    for x in column * part.across..(column + 1) * part.across {
                        part.read_block(&mut bits, scan, x, y, &mut end_run)?;
                    }
                }
            }
            bits.check()?;
        }
    }
    input.position = bits.position;
    Ok(())
}

impl Part<'_> {
    /// Reads the block in the column `x` and the row `y` of the component.
    #[inline(always)]
    fn read_block(
        &mut self,
        bits: &mut Bits,
        scan: &Scan,
        x: usize,
        y: usize,
        end_run: &mut u32,
    ) -> Result<(), Failure> {
        let place = y * self.component.columns + x;
        match &self.coding {
            Coding::Sequential { dc, ac } => {
                let steps = self.component.steps.as_ref().ok_or(ORDER)?;
                let mut values = [0; BLOCK];
                let flat = read_whole(bits, &mut values, dc, ac, steps, &mut self.previous)?;
                self.component.put(x, y, &values, flat);
            }
            Coding::FirstDc(table) => {
                bits.refill();
                let size = u32::from(bits.code(table)?);
                self.previous = self.previous.wrapping_add(bits.signed(size));
                self.component.coefficients[place][0] = (self.previous << scan.low) as i16;
            }
            Coding::RefineDc => {
                bits.refill();
                if bits.take(1) == 1 {
                    self.component.coefficients[place][0] |= 1 << scan.low;
                }
            }
            Coding::FirstAc(table) => {
                let block = &mut self.component.coefficients[place];
                read_first_ac(bits, block, scan, table, end_run)?;
            }
            Coding::RefineAc(table) => {
                let block = &mut self.component.coefficients[place];
                read_refined_ac(bits, block, scan, table, end_run)?;
            }
        }
        Ok(())
    }
}

/// Splits the value of a code for the coefficients after the first: the zeros to skip, and the
/// bits of the coefficient after them. No bits stand for 16 zeros if `zeros` is [`ALL_ZEROS`], and
/// for the end of the block otherwise.
#[inline(always)]
fn split_symbol(symbol: u8) -> (usize, u32) {
    (usize::from(symbol >> 4), u32::from(symbol & 15))
}

const ALL_ZEROS: usize = 15;

/// Reads a block with all its coefficients, multiplied by the steps. Returns whether there is only
/// the one of the frequency 0.
#[inline(always)]
fn read_whole(
    bits: &mut Bits,
    values: &mut [i32; BLOCK],
    dc: &Huffman,
    ac: &Huffman,
    steps: &[u16; BLOCK],
    previous: &mut i32,
) -> Result<bool, Failure> {
    bits.refill();
    let size = u32::from(bits.code(dc)?);
    *previous = previous.wrapping_add(bits.signed(size));
    values[0] = previous.wrapping_mul(i32::from(steps[0]));
    let mut index = 1;
    while index < BLOCK {
        bits.refill();
        let (zeros, size) = split_symbol(bits.code(ac)?);
        if size == 0 && zeros != ALL_ZEROS {
            break;
        }
        index += zeros;
        let place = usize::from(*ZIGZAG.get(index).ok_or(CODES)?);
        // 15 bits by 16 bits fit. The last of 16 zeros takes no bits and is 0
        values[place] = bits.signed(size) * i32::from(steps[place]);
        index += 1;
    }
    Ok(index == 1)
}

fn read_first_ac(
    bits: &mut Bits,
    block: &mut [i16; BLOCK],
    scan: &Scan,
    table: &Huffman,
    end_run: &mut u32,
) -> Result<(), Failure> {
    if *end_run > 0 {
        *end_run -= 1;
        return Ok(());
    }
    let mut index = scan.start;
    while index <= scan.end {
        bits.refill();
        let (zeros, size) = split_symbol(bits.code(table)?);
        if size == 0 && zeros != ALL_ZEROS {
            // This block is the first of the run
            *end_run = read_end_run(bits, zeros) - 1;
            break;
        }
        index += zeros;
        if index > scan.end {
            return Err(CODES);
        }
        block[usize::from(ZIGZAG[index])] = (bits.signed(size) << scan.low) as i16;
        index += 1;
    }
    Ok(())
}

/// The number of blocks in a row that end, whose size in bits (0 to 14) was read.
fn read_end_run(bits: &mut Bits, size: usize) -> u32 {
    let rest = if size == 0 { 0 } else { bits.take(size as u32) as u32 };
    (1 << size) + rest
}

/// Reads one more bit of the coefficients that are not zero, and the ones that become so.
fn read_refined_ac(
    bits: &mut Bits,
    block: &mut [i16; BLOCK],
    scan: &Scan,
    table: &Huffman,
    end_run: &mut u32,
) -> Result<(), Failure> {
    let bit = 1i16 << scan.low;
    let refine = |bits: &mut Bits, value: &mut i16| {
        bits.refill();
        if bits.take(1) == 1 {
            *value = value.wrapping_add(if *value > 0 { bit } else { -bit });
        }
    };
    let mut index = scan.start;
    while *end_run == 0 && index <= scan.end {
        bits.refill();
        let (mut zeros, size) = split_symbol(bits.code(table)?);
        let new = match size {
            0 if zeros != ALL_ZEROS => {
                *end_run = read_end_run(bits, zeros);
                break;
            }
            0 => 0,
            1 if bits.take(1) == 1 => bit,
            1 => -bit,
            _ => return Err(CODES),
        };
        // The coefficient belongs after the zeros of the run. The others on the way do not count,
        // and their bits come here
        loop {
            if index > scan.end {
                return Err(CODES);
            }
            let value = &mut block[usize::from(ZIGZAG[index])];
            index += 1;
            if *value != 0 {
                refine(bits, value);
            } else if zeros == 0 {
                *value = new;
                break;
            } else {
                zeros -= 1;
            }
        }
    }
    if *end_run > 0 {
        for &place in &ZIGZAG[index..=scan.end] {
            let value = &mut block[usize::from(place)];
            if *value != 0 {
                refine(bits, value);
            }
        }
        *end_run -= 1;
    }
    Ok(())
}

// ---- From the coefficients to the pixels ----

impl Component {
    /// The columns and the rows of the blocks that a scan goes over.
    fn grid(&self, interleaved: bool) -> (usize, usize) {
        if interleaved { (self.columns, self.rows) } else { (self.own_columns, self.own_rows) }
    }

    /// Puts the samples of a block into the plane. `flat` tells that only the coefficient of the
    /// frequency 0 may be other than 0.
    #[inline(always)]
    fn put(&mut self, x: usize, y: usize, coefficients: &[i32; BLOCK], flat: bool) {
        let stride = self.columns * 8;
        let rows = self.plane[y * 8 * stride + x * 8..].chunks_mut(stride).take(8);
        if flat {
            let sample = dct::inverse_flat(coefficients[0]);
            rows.for_each(|row| row[..8].fill(sample));
        } else {
            let samples = dct::inverse(coefficients);
            for (row, samples) in rows.zip(samples.as_chunks::<8>().0) {
                row[..8].copy_from_slice(samples);
            }
        }
    }

    /// Makes the samples of a progressive image from its coefficients.
    fn transform(&mut self) -> Result<(), Failure> {
        let steps = self.steps.ok_or(ORDER)?;
        let blocks = std::mem::take(&mut self.coefficients);
        self.plane = filled(blocks.len() * BLOCK, 0)?;
        for (index, block) in blocks.iter().enumerate() {
            let mut values = [0i32; BLOCK];
            for ((value, &coefficient), &step) in values.iter_mut().zip(block).zip(&steps) {
                *value = i32::from(coefficient) * i32::from(step);
            }
            let flat = block[1..].iter().all(|&coefficient| coefficient == 0);
            self.put(index % self.columns, index / self.columns, &values, flat);
        }
        Ok(())
    }

    /// Writes the row `y` of the image, made as wide as the image, to `target`. `sums` is room
    /// that is used again for every row.
    fn row(&self, y: usize, frame: &Frame, sums: &mut Vec<u16>, target: &mut [u8]) {
        let stride = self.columns * 8;
        let across = frame.horizontal / self.horizontal;
        let down = frame.vertical / self.vertical;
        // What lies beyond the image only fills up the blocks and must not show at the edge
        let width = frame.width.div_ceil(across);
        let height = frame.height.div_ceil(down);
        let line = |row: usize| &self.plane[row * stride..][..width];
        let near = line(y / down);
        if (across, down) == (1, 1) {
            target.copy_from_slice(near);
            return;
        }
        if across > 2 || down > 2 {
            for (part, &sample) in target.chunks_mut(across).zip(near) {
                part.fill(sample);
            }
            return;
        }
        // The samples of a halved plane lie in the middle between two of the image. So a pixel is
        // three times as far from the next one as from its own, which gives the weights 3 and 1 in
        // each direction
        let far = match (down, y % 2) {
            (1, _) => near,
            (_, 0) => line((y / 2).saturating_sub(1)),
            _ => line((y / 2 + 1).min(height - 1)),
        };
        sums.clear();
        sums.extend(near.iter().zip(far).map(|(&near, &far)| 3 * u16::from(near) + u16::from(far)));
        if across == 1 {
            for (target, &sum) in target.iter_mut().zip(&*sums) {
                *target = ((sum + 2) / 4) as u8;
            }
            return;
        }
        let mut left = sums[0];
        for (x, pair) in target.chunks_mut(2).enumerate() {
            let sum = sums[x];
            let right = *sums.get(x + 1).unwrap_or(&sum);
            pair[0] = ((3 * sum + left + 8) / 16) as u8;
            if let Some(second) = pair.get_mut(1) {
                *second = ((3 * sum + right + 8) / 16) as u8;
            }
            left = sum;
        }
    }
}

impl Frame {
    fn pixels(&self, rgb: bool) -> Result<Vec<u8>, Failure> {
        let size = usize::try_from(self.pixel_bytes()).map_err(|_| crate::memory::out_of_memory())?;
        let mut pixels = filled(size, 0)?;
        let row = || filled::<u8>(self.width, 0);
        let mut samples = [row()?, row()?, row()?];
        let mut sums = reserve(self.width)?;
        for (y, target) in pixels.chunks_exact_mut(self.width * PIXEL).enumerate() {
            for (component, samples) in self.components.iter().zip(&mut samples) {
                component.row(y, self, &mut sums, samples);
            }
            let [first, second, third] = &samples;
            let target = target.as_chunks_mut::<PIXEL>().0.iter_mut();
            if self.components.len() == 1 {
                target.zip(first).for_each(|(target, &gray)| *target = [gray, gray, gray, 255]);
                continue;
            }
            let colors = target.zip(first).zip(second).zip(third);
            if rgb {
                colors.for_each(|(((target, &r), &g), &b)| *target = [r, g, b, 255]);
            } else {
                colors.for_each(|(((target, &y), &cb), &cr)| *target = to_rgb(y, cb, cr));
            }
        }
        Ok(pixels)
    }
}

/// The equations of JFIF (T.871), with 16 bits of fraction.
#[inline(always)]
fn to_rgb(y: u8, cb: u8, cr: u8) -> [u8; PIXEL] {
    let y = (i32::from(y) << 16) + (1 << 15);
    let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
    let sample = |value: i32| (value >> 16).clamp(0, 255) as u8;
    [
        // 1.402, 0.344136, 0.714136 and 1.772
        sample(y + 91_881 * cr),
        sample(y - 22_554 * cb - 46_802 * cr),
        sample(y + 116_130 * cb),
        255,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::puy_imaging::imaging::broken;

    // Tables whose codes are short for what is usual, so that almost all noise is valid data:
    // blocks end long before they are full.
    /// The sizes 0 to 3.
    const DC: (u8, &[u8]) = (0x00, &[0, 1, 2, 3]);
    /// The end of the block for half of the codes, then sizes 1 and 2 after 0 to 2 zeros.
    const AC: (u8, &[u8]) = (0x10, &[0x00, 0x01, 0x11, 0x02, 0x21]);
    /// Runs of ends of blocks up to 7, and the size 1 after 0 to 2 zeros.
    const RUNS: (u8, &[u8]) = (0x11, &[0x00, 0x01, 0x10, 0x11, 0x20, 0x21]);

    /// One value for every length of codes from 1.
    fn huffman((head, values): (u8, &[u8])) -> Vec<u8> {
        let mut table = vec![head];
        table.extend((0..16).map(|index| u8::from(index < values.len())));
        table.extend_from_slice(values);
        table
    }

    /// Data for a scan, without markers.
    fn noise(length: usize) -> Vec<u8> {
        let mut seed = 42u32;
        let next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8 & 0xfe
        };
        std::iter::repeat_with(next).take(length).collect()
    }

    fn segment(file: &mut Vec<u8>, marker: u8, data: &[u8]) {
        file.extend_from_slice(&[0xff, marker]);
        file.extend_from_slice(&(data.len() as u16 + 2).to_be_bytes());
        file.extend_from_slice(data);
    }

    /// A file of `width` x `height` pixels whose components have the factors given. Each scan is
    /// the contents of its segment and the data after it.
    fn jpeg(
        marker: u8,
        (width, height): (u16, u16),
        factors: &[u8],
        restart_interval: u16,
        scans: &[(Vec<u8>, Vec<u8>)],
    ) -> Vec<u8> {
        let mut file = vec![0xff, 0xd8];
        segment(&mut file, marker::APP1, b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0");
        segment(&mut file, marker::DQT, &[&[0][..], &[3; BLOCK]].concat());
        let (h, w) = (height.to_be_bytes(), width.to_be_bytes());
        let mut header = vec![8, h[0], h[1], w[0], w[1], factors.len() as u8];
        for (id, &factors) in (1..).zip(factors) {
            header.extend_from_slice(&[id, factors, 0]);
        }
        segment(&mut file, marker, &header);
        segment(&mut file, marker::DHT, &[huffman(DC), huffman(AC), huffman(RUNS)].concat());
        segment(&mut file, marker::DRI, &restart_interval.to_be_bytes());
        for (scan, data) in scans {
            segment(&mut file, marker::SOS, scan);
            file.extend_from_slice(data);
        }
        file.extend_from_slice(&[0xff, marker::EOI]);
        file
    }

    /// The segment of a progressive scan of the components `ids`.
    fn scan(ids: &[u8], start: u8, end: u8, high: u8, low: u8) -> Vec<u8> {
        let mut scan = vec![ids.len() as u8];
        ids.iter().for_each(|&id| scan.extend_from_slice(&[id, 0x01]));
        scan.extend_from_slice(&[start, end, high << 4 | low]);
        scan
    }

    fn seeds() -> Vec<Vec<u8>> {
        let whole = |ids: &[u8]| {
            let mut scan = scan(ids, 0, 63, 0, 0);
            // The table of whole blocks
            (0..ids.len()).for_each(|index| scan[2 + 2 * index] = 0x00);
            scan
        };
        let mut restarts = Vec::new();
        for number in 0..6 {
            restarts.extend(noise(60));
            restarts.extend_from_slice(&[0xff, marker::RST0 + number]);
        }
        restarts.extend(noise(60));
        let size = (20, 13);
        let mut seeds = vec![
            jpeg(marker::SOF0, size, &[0x11], 0, &[(whole(&[1]), noise(200))]),
            jpeg(marker::SOF1, size, &[0x22, 0x11, 0x11], 0, &[(whole(&[1, 2, 3]), noise(300))]),
            jpeg(marker::SOF0, size, &[0x11; 3], 1, &[(whole(&[1, 2, 3]), restarts[..368].to_vec())]),
            jpeg(marker::SOF0, size, &[0x12, 0x11, 0x12], 0, &[
                (whole(&[1]), noise(200)),
                (whole(&[2, 3]), noise(200)),
            ]),
        ];
        for factors in [&[0x11][..], &[0x21, 0x11, 0x11], &[0x41, 0x11, 0x21]] {
            let ids = &[1, 2, 3][..factors.len()];
            let mut scans = vec![(scan(ids, 0, 0, 0, 1), noise(80))];
            for &id in ids {
                scans.push((scan(&[id], 1, 20, 0, 2), noise(100)));
                scans.push((scan(&[id], 21, 63, 0, 0), noise(100)));
                scans.push((scan(&[id], 1, 20, 2, 1), noise(200)));
                scans.push((scan(&[id], 1, 20, 1, 0), noise(200)));
            }
            scans.push((scan(ids, 0, 0, 1, 0), noise(20)));
            seeds.push(jpeg(marker::SOF2, size, factors, 0, &scans));
        }
        seeds
    }

    /// Reads as Pascal does: the size is checked before the pixels are read.
    fn read(file: &[u8]) -> Result<Vec<u8>, Failure> {
        let info = info(file)?;
        info.readable?;
        let pixels = i64::from(info.width) * i64::from(info.height);
        if pixels > 1 << 20 {
            return Err(TOO_SHORT);
        }
        let decoded = decode(file)?;
        assert_eq!(decoded.len() as i64, pixels * 4);
        Ok(decoded)
    }

    // Broken files are failures, never panics, and an image has all the pixels of its header.
    #[test]
    fn broken_files() {
        let seeds = seeds();
        for (index, seed) in seeds.iter().enumerate() {
            assert!(read(seed).is_ok(), "seed {index}: {:?}", read(seed).err());
        }
        broken::feed(&seeds, |_| {}, read);
    }

    // The blocks of all scans are counted, with those of every component. A file that reaches the
    // real limit would take seconds to read.
    #[test]
    fn scans_over_the_image_are_limited() {
        // Two MCUs of 4, 1 and 1 blocks: 12 in the scans of all components. Alone, the first
        // component has only the 3 x 2 blocks that the image touches
        let file = jpeg(
            marker::SOF2,
            (20, 13),
            &[0x22, 0x11, 0x11],
            0,
            &[
                (scan(&[1, 2, 3], 0, 0, 0, 1), noise(80)),
                (scan(&[1], 1, 63, 0, 0), noise(100)),
                (scan(&[1, 2, 3], 0, 0, 1, 0), noise(20)),
            ],
        );
        let visits = 12 + 6 + 12;
        assert!(decode_within(&file, visits).is_ok());
        let failure = decode_within(&file, visits - 1);
        assert!(matches!(
            failure,
            Err(Failure::Data("the scans go over the image too many times"))
        ));
    }

    // The largest sizes a header can state: nothing overflows.
    #[test]
    fn largest_sizes_are_refused() {
        for size in [(0xffff, 0xffff), (0xffff, 1), (1, 0xffff)] {
            for marker in [marker::SOF0, marker::SOF2] {
                let file = jpeg(marker, size, &[0x44, 0x11, 0x44], 0, &[(scan(&[1, 2, 3], 0, 0, 0, 0), Vec::new())]);
                let info = info(&file).unwrap_or_else(|failure| panic!("{size:?}: {failure:?}"));
                assert_eq!((info.width, info.height), (size.0.into(), size.1.into()));
                assert!(info.readable.is_err(), "{size:?}");
                assert!(decode(&file).is_err(), "{size:?}");
            }
        }
    }

    // The pixels take most of the memory that is announced, and the coefficients of a progressive
    // image count until they are given up.
    #[test]
    fn memory_covers_every_step() {
        let memory = |marker, factors: &[u8]| {
            let file = jpeg(marker, (800, 800), factors, 0, &[(scan(&[1], 0, 0, 0, 0), Vec::new())]);
            let info = info(&file).expect("a valid header");
            info.memory - TABLE_MEMORY
        };
        const PIXELS: u64 = 800 * 800;
        const ROWS: u64 = 5 * 800;
        assert_eq!(memory(marker::SOF0, &[0x11]), 5 * PIXELS + ROWS);
        assert_eq!(memory(marker::SOF0, &[0x11; 3]), 7 * PIXELS + ROWS);
        assert_eq!(memory(marker::SOF0, &[0x22, 0x11, 0x11]), 4 * PIXELS + PIXELS * 3 / 2 + ROWS);
        // The coefficients of all, and the samples of the first
        assert_eq!(memory(marker::SOF2, &[0x11; 3]), 7 * PIXELS + ROWS);
    }
}
