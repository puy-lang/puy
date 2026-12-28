//! Writing JPEG (`docs/spec/stdlib/Puy.Imaging/JpegWrite.md`), from ITU-T T.81 (the baseline
//! process) and T.871 (JFIF).
//!
//! The Huffman codes are made for the image, which takes counting its symbols before the first of
//! them is written. Keeping the coefficients in between would take 3 to 6 bytes a pixel, so the
//! image is transformed twice instead: [`plan`] counts, [`encode`] writes. Beside the file, only
//! the samples of one row of blocks are held.

use super::dct::{Samples, forward};
use super::jpeg_read::{ZIGZAG, marker};
use crate::memory::{filled, out_of_memory, reserve};
use crate::system_zlib::codec::code_lengths;
use puy_ext::prelude::PasError;

/// The bytes of a pixel: R, G, B, A.
const PIXEL: usize = 4;
/// The samples of a block.
const BLOCK: usize = 64;
/// The largest width and height that the frame header holds.
const MAX_SIDE: usize = 65_535;
/// The components: the brightness Y and the colors Cb and Cr.
const COMPONENTS: usize = 3;
/// The Huffman tables: DC and AC of the brightness, DC and AC of the colors.
const TABLES: usize = 4;
/// The possible symbols of a table.
const SYMBOLS: usize = 256;
/// The longest code. The format allows 16 bits; hardly a code of an image is that long.
const MAX_CODE: usize = 15;
/// More than the segments before the data take, with all tables full.
const HEAD_BYTES: usize = 2048;
/// More than choosing the lengths of the codes takes.
const CODE_MEMORY: i64 = 16 * 1024;

/// The marker of the start of an image, which has no segment.
const START: [u8; 2] = [0xff, 0xd8];

/// The symbol of 16 coefficients of 0, and the one that says that only zeros are left.
const SIXTEEN_ZEROS: u8 = 0xf0;
const END_OF_BLOCK: u8 = 0x00;

/// The steps of the coefficients that T.81 gives as an example (tables K.1 and K.2), row by row:
/// for the brightness and for the colors.
const LUMA_STEPS: [u8; BLOCK] = [
    16, 11, 10, 16, 24, 40, 51, 61, //
    12, 12, 14, 19, 26, 58, 60, 55, //
    14, 13, 16, 24, 40, 57, 69, 56, //
    14, 17, 22, 29, 51, 87, 80, 62, //
    18, 22, 37, 56, 68, 109, 103, 77, //
    24, 35, 55, 64, 81, 104, 113, 92, //
    49, 64, 78, 87, 103, 121, 120, 101, //
    72, 92, 95, 98, 112, 100, 103, 99,
];
const CHROMA_STEPS: [u8; BLOCK] = [
    17, 18, 24, 47, 99, 99, 99, 99, //
    18, 21, 26, 66, 99, 99, 99, 99, //
    24, 26, 56, 99, 99, 99, 99, 99, //
    47, 66, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99, //
    99, 99, 99, 99, 99, 99, 99, 99,
];

/// How to write an image.
pub struct Settings {
    /// 1 to 100.
    pub quality: u8,
    /// The colors at the full size (4:4:4) instead of half of it both ways (4:2:0).
    pub full_colors: bool,
    /// R, G and B of what shows through the transparent pixels.
    pub background: [u8; 3],
}

/// What [`plan`] finds out for [`encode`].
pub struct Plan {
    /// The most bytes that [`encode`] holds at one time.
    pub memory: u64,
    /// The length of the code of every symbol, [`SYMBOLS`] for each table; 0 if it has none.
    pub lengths: Vec<u8>,
}

/// Goes over the image to choose the Huffman codes.
pub fn plan(pixels: &[u8], width: i32, settings: &Settings) -> Result<Plan, PasError> {
    let image = Image::new(pixels, width, settings)?;
    // An image has at most 3 times 2^29 samples, and none has more than one symbol
    let mut counts = [[0u32; SYMBOLS + 1]; TABLES];
    let mut value_bits = 0;
    image.each_symbol(|table, symbol, _, size| {
        counts[table][usize::from(symbol)] += 1;
        value_bits += u64::from(size);
    })?;

    let mut lengths = Vec::with_capacity(TABLES * SYMBOLS);
    let mut bits = value_bits;
    for counts in &mut counts {
        let table = lengths_for(counts);
        for (&count, &length) in counts.iter().zip(&table) {
            bits += u64::from(count) * u64::from(length);
        }
        lengths.extend_from_slice(&table);
    }
    // A TBytes cannot be longer
    if bits / 8 > i32::MAX as u64 {
        return Err(out_of_memory());
    }
    Ok(Plan { memory: file_bound(bits) + image.samples_memory(), lengths })
}

/// The most bytes of memory that [`plan`] holds at one time.
pub fn plan_memory(width: i32, full_colors: bool) -> i64 {
    let side = if full_colors { 8 } else { 16 };
    // The samples of the rows of an MCU, with up to one less than its side more in each
    (i64::from(width) + side - 1) * side * (COMPONENTS * size_of::<i16>()) as i64 + CODE_MEMORY
}

/// The most bytes of a file whose data has `bits` bits: a byte of ones is followed by a 0, so
/// the data may take twice the room.
fn file_bound(bits: u64) -> u64 {
    HEAD_BYTES as u64 + 2 * bits.div_ceil(8)
}

/// Writes `pixels`, rows of `width` pixels, as a JPEG with the `lengths` of [`plan`].
pub fn encode(
    pixels: &[u8],
    width: i32,
    settings: &Settings,
    lengths: &[u8],
    memory: i64,
) -> Result<Vec<u8>, PasError> {
    let image = Image::new(pixels, width, settings)?;
    let (tables, []) = lengths.as_chunks::<SYMBOLS>() else {
        return Err(invalid());
    };
    let tables: &[_; TABLES] = tables.try_into().map_err(|_| invalid())?;
    let codes = tables.map(|lengths| Code::new(&lengths));

    let room = u64::try_from(memory).unwrap_or(0).saturating_sub(image.samples_memory());
    let mut file = reserve(usize::try_from(room).unwrap_or(usize::MAX))?;
    image.write_head(&codes, &mut file);
    let mut writer = BitWriter { file, buffer: 0, count: 0 };
    image.each_symbol(|table, symbol, value, size| {
        let (code, length) = codes[table].codes[usize::from(symbol)];
        writer.put(u32::from(code) << size | value, u32::from(length) + size);
    })?;
    let mut file = writer.finish();
    file.extend_from_slice(&[0xff, marker::EOI]);
    // The bytes after those of ones may take it over the limit that `plan` compared with
    if i32::try_from(file.len()).is_err() {
        return Err(out_of_memory());
    }
    file.shrink_to_fit();
    Ok(file)
}

fn invalid() -> PasError {
    PasError::argument("invalid pixels")
}

// ---- From the pixels to the symbols ----

struct Image<'a> {
    pixels: &'a [u8],
    width: usize,
    height: usize,
    background: [u8; 3],
    /// How many samples of the brightness there are for one of a color, each way: 1 or 2.
    factor: usize,
    /// Of the brightness and of the colors.
    steps: [Steps; 2],
}

impl<'a> Image<'a> {
    fn new(pixels: &'a [u8], width: i32, settings: &Settings) -> Result<Image<'a>, PasError> {
        let width = usize::try_from(width).unwrap_or(0);
        let row = width * PIXEL;
        if row == 0 || pixels.is_empty() || !pixels.len().is_multiple_of(row) {
            return Err(invalid());
        }
        let height = pixels.len() / row;
        if width > MAX_SIDE || height > MAX_SIDE || !(1..=100).contains(&settings.quality) {
            return Err(invalid());
        }
        Ok(Image {
            pixels,
            width,
            height,
            background: settings.background,
            factor: if settings.full_colors { 1 } else { 2 },
            steps: [&LUMA_STEPS, &CHROMA_STEPS]
                .map(|steps| Steps::new(steps, settings.quality)),
        })
    }

    /// The side of an MCU, the part of the image that the components take turns for.
    fn mcu_side(&self) -> usize {
        8 * self.factor
    }

    /// The width with the last MCU full.
    fn padded_width(&self) -> usize {
        self.width.next_multiple_of(self.mcu_side())
    }

    /// The bytes of the samples that [`Image::each_symbol`] holds.
    fn samples_memory(&self) -> u64 {
        (self.padded_width() * self.mcu_side() * COMPONENTS * size_of::<i16>()) as u64
    }

    /// Calls `action` with every symbol of the data in the order of the file: its table, the
    /// symbol, and the bits that follow it with their number.
    fn each_symbol(&self, mut action: impl FnMut(usize, u8, u32, u32)) -> Result<(), PasError> {
        let mut predictions = [0; COMPONENTS];
        self.each_block(|component, block| {
            let first_table = if component == 0 { 0 } else { 2 };
            block_symbols(block, &mut predictions[component], |is_ac, symbol, value, size| {
                action(first_table + usize::from(is_ac), symbol, value, size);
            });
        })
    }

    /// Calls `action` with the component and the quantized coefficients of every block in the
    /// order of the file.
    fn each_block(&self, mut action: impl FnMut(usize, &[i16; BLOCK])) -> Result<(), PasError> {
        let side = self.mcu_side();
        let stride = self.padded_width();
        let mut planes = [
            filled(stride * side, 0i16)?,
            filled(stride * side, 0)?,
            filled(stride * side, 0)?,
        ];
        for top in (0..self.height).step_by(side) {
            self.fill_planes(top, &mut planes);
            for left in (0..stride).step_by(side) {
                let mut write = |component: usize, samples: &Samples| {
                    let steps = &self.steps[usize::from(component != 0)];
                    action(component, &steps.divide(&forward(samples)));
                };
                for y in (0..side).step_by(8) {
                    for x in (left..left + side).step_by(8) {
                        write(0, &samples_at(&planes[0], stride, x, y));
                    }
                }
                for (component, plane) in planes.iter().enumerate().skip(1) {
                    let samples = if self.factor == 1 {
                        samples_at(plane, stride, left, 0)
                    } else {
                        halved_samples_at(plane, stride, left)
                    };
                    write(component, &samples);
                }
            }
        }
        Ok(())
    }

    /// The samples of the rows from `top` that a row of MCUs covers. Beyond the edges of the image
    /// its last pixels are repeated.
    fn fill_planes(&self, top: usize, planes: &mut [Vec<i16>; COMPONENTS]) {
        let stride = self.padded_width();
        let row_bytes = self.width * PIXEL;
        let [luma, blue, red] = planes;
        let rows = luma
            .chunks_exact_mut(stride)
            .zip(blue.chunks_exact_mut(stride))
            .zip(red.chunks_exact_mut(stride));
        for (y, ((luma, blue), red)) in rows.enumerate() {
            let start = (top + y).min(self.height - 1) * row_bytes;
            let pixels = self.pixels[start..start + row_bytes].as_chunks::<PIXEL>().0;
            for (((pixel, luma), blue), red) in
                pixels.iter().zip(&mut *luma).zip(&mut *blue).zip(&mut *red)
            {
                [*luma, *blue, *red] = to_ycc(over(pixel, &self.background));
            }
            for plane in [luma, blue, red] {
                let last = plane[self.width - 1];
                plane[self.width..].fill(last);
            }
        }
    }
}

/// The color of a pixel that lies on `background`.
#[inline(always)]
fn over(&[r, g, b, a]: &[u8; PIXEL], background: &[u8; 3]) -> [i32; 3] {
    let color = [r, g, b].map(i32::from);
    if a == 255 {
        return color;
    }
    let a = i32::from(a);
    std::array::from_fn(|index| {
        (color[index] * a + i32::from(background[index]) * (255 - a) + 127) / 255
    })
}

/// The equations of JFIF (T.871) with 16 bits of the fraction, moved from 0..255 to -128..127.
#[inline(always)]
fn to_ycc([r, g, b]: [i32; 3]) -> [i16; COMPONENTS] {
    const HALF: i32 = 1 << 15;
    [
        ((19_595 * r + 38_470 * g + 7_471 * b + HALF) >> 16) - 128,
        // One less than a half, as 128 for the strongest blue or red would be too much
        (-11_059 * r - 21_709 * g + 32_768 * b + HALF - 1) >> 16,
        (32_768 * r - 27_439 * g - 5_329 * b + HALF - 1) >> 16,
    ]
    .map(|sample| sample as i16)
}

/// The block whose top left corner is at (`x`, `y`).
#[inline(always)]
fn samples_at(plane: &[i16], stride: usize, x: usize, y: usize) -> Samples {
    std::array::from_fn(|row| {
        let start = (y + row) * stride + x;
        *plane[start..].first_chunk().expect("the planes hold whole blocks")
    })
}

/// The block of the averages of the 16 by 16 samples from `x`, two by two.
#[inline(always)]
fn halved_samples_at(plane: &[i16], stride: usize, x: usize) -> Samples {
    let line = |y: usize| {
        let start = y * stride + x;
        plane[start..].first_chunk::<16>().expect("the planes hold whole blocks")
    };
    std::array::from_fn(|row| {
        let (upper, lower) = (line(2 * row), line(2 * row + 1));
        std::array::from_fn(|column| {
            let pair = |line: &[i16; 16]| {
                i32::from(line[2 * column]) + i32::from(line[2 * column + 1])
            };
            ((pair(upper) + pair(lower) + 2) >> 2) as i16
        })
    })
}

/// What the coefficients are divided by.
struct Steps {
    /// Row by row, 1 to 255.
    steps: [u8; BLOCK],
    /// `2^RECIPROCAL_BITS` divided by the step, rounded up.
    reciprocals: [i32; BLOCK],
}

/// Enough for [`divide`] to be exact for all coefficients and steps.
const RECIPROCAL_BITS: u32 = 19;

impl Steps {
    /// The meaning of `quality` that most programs share: 50 stands for the `example`, 100 for
    /// steps of 1.
    fn new(example: &[u8; BLOCK], quality: u8) -> Steps {
        let quality = u32::from(quality);
        let percent = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
        let steps = example.map(|step| {
            ((u32::from(step) * percent + 50) / 100).clamp(1, 255) as u8
        });
        Steps {
            steps,
            reciprocals: steps.map(|step| (1u32 << RECIPROCAL_BITS).div_ceil(u32::from(step)) as i32),
        }
    }

    /// The quantized coefficients, row by row, from the ones times 8.
    #[inline(always)]
    fn divide(&self, coefficients: &[i16; BLOCK]) -> [i16; BLOCK] {
        // AC takes at most 10 bits in the baseline process. It cuts DC only at -1024 with a step of
        // 1, an eighth of a level that the reader rounds away
        const LARGEST: i32 = 1023;
        let mut result = [0; BLOCK];
        for index in 0..BLOCK {
            let value = i32::from(coefficients[index]);
            let quotient =
                divide(value.abs(), i32::from(self.steps[index]), self.reciprocals[index]);
            let quotient = quotient.min(LARGEST);
            result[index] = (if value < 0 { -quotient } else { quotient }) as i16;
        }
        result
    }
}

/// `value / (8 * step)`, rounded, for values below 2^14.
#[inline(always)]
fn divide(value: i32, step: i32, reciprocal: i32) -> i32 {
    (((value + 4 * step) >> 3) * reciprocal) >> RECIPROCAL_BITS
}

/// Calls `action` with every symbol of a block: whether it is one of AC, the symbol, and the bits
/// that follow it with their number. `prediction` is the last DC coefficient of the component.
#[inline(always)]
fn block_symbols(
    block: &[i16; BLOCK],
    prediction: &mut i32,
    mut action: impl FnMut(bool, u8, u32, u32),
) {
    let first = i32::from(block[0]);
    let (value, size) = value_bits(first - *prediction);
    *prediction = first;
    action(false, size as u8, value, size);

    // One bit for each coefficient that is not 0, the first of the file lowest
    let mut left = 0u64;
    for (index, &place) in ZIGZAG.iter().enumerate() {
        left |= u64::from(block[usize::from(place)] != 0) << index;
    }
    left &= !1;
    let mut last = 0;
    while left != 0 {
        let index = left.trailing_zeros();
        left &= left - 1;
        let mut zeros = index - last - 1;
        last = index;
        while zeros >= 16 {
            action(true, SIXTEEN_ZEROS, 0, 0);
            zeros -= 16;
        }
        let coefficient = block[usize::from(ZIGZAG[index as usize])];
        let (value, size) = value_bits(i32::from(coefficient));
        action(true, (zeros << 4 | size) as u8, value, size);
    }
    if last as usize != BLOCK - 1 {
        action(true, END_OF_BLOCK, 0, 0);
    }
}

/// The bits that stand for a value, and how many they are: as many as its magnitude needs, and
/// for a negative value one less than it.
#[inline(always)]
fn value_bits(value: i32) -> (u32, u32) {
    let size = u32::BITS - value.unsigned_abs().leading_zeros();
    let bits = if value < 0 { value - 1 } else { value };
    (bits as u32 & ((1 << size) - 1), size)
}

// ---- The Huffman codes ----

/// The lengths of the codes for symbols that occur as often as `counts` says. The last count is
/// for the code of ones alone, which must stay free.
fn lengths_for(counts: &mut [u32; SYMBOLS + 1]) -> [u8; SYMBOLS] {
    counts[SYMBOLS] = 1;
    let mut lengths = [0; SYMBOLS + 1];
    code_lengths(counts, MAX_CODE, &mut lengths);
    counts[SYMBOLS] = 0;
    // The code of ones is the last of the longest. Another symbol that occurs once may have got a
    // longer code; then the two change places
    let longest = (0..=SYMBOLS).max_by_key(|&symbol| lengths[symbol]).unwrap_or(SYMBOLS);
    lengths.swap(SYMBOLS, longest);
    *lengths.first_chunk().expect("one length more")
}

struct Code {
    /// How many codes there are of each length from 1 to 16.
    counts: [u8; 16],
    /// The symbols in the order of their codes.
    symbols: Vec<u8>,
    /// The code and its length, by the symbol.
    codes: [(u16, u8); SYMBOLS],
}

impl Code {
    /// The codes of each length follow each other in the order of the symbols (T.81, annex C).
    fn new(lengths: &[u8; SYMBOLS]) -> Code {
        let mut result =
            Code { counts: [0; 16], symbols: Vec::new(), codes: [(0, 0); SYMBOLS] };
        let mut code = 0u16;
        for length in 1..=MAX_CODE as u8 {
            for (symbol, _) in (0u8..=255).zip(lengths).filter(|&(_, &bits)| bits == length) {
                result.counts[usize::from(length) - 1] += 1;
                result.symbols.push(symbol);
                result.codes[usize::from(symbol)] = (code, length);
                code = code.wrapping_add(1);
            }
            code = code.wrapping_shl(1);
        }
        result
    }
}

// ---- The file ----

impl Image<'_> {
    /// All segments before the data.
    fn write_head(&self, codes: &[Code; TABLES], file: &mut Vec<u8>) {
        file.extend_from_slice(&START);
        // JFIF 1.01, square pixels of no given size, no thumbnail
        segment(file, marker::APP0, &[b"JFIF\0\x01\x01", &[0, 0, 1, 0, 1, 0, 0]]);
        for (number, steps) in (0..).zip(&self.steps) {
            let in_file_order = ZIGZAG.map(|place| steps.steps[usize::from(place)]);
            segment(file, marker::DQT, &[&[number], &in_file_order]);
        }
        let factors = (self.factor * 0x11) as u8;
        segment(
            file,
            marker::SOF0,
            &[
                &[8],
                &(self.height as u16).to_be_bytes(),
                &(self.width as u16).to_be_bytes(),
                // The number, the factors and the table of the steps of each component
                &[COMPONENTS as u8, 1, factors, 0, 2, 0x11, 1, 3, 0x11, 1],
            ],
        );
        // The table is in the low half of the number, and 1 in the high half stands for AC
        for (number, code) in [0x00, 0x10, 0x01, 0x11].into_iter().zip(codes) {
            segment(file, marker::DHT, &[&[number], &code.counts, &code.symbols]);
        }
        // The tables of each component, and all coefficients from 0 to 63 with all their bits
        segment(
            file,
            marker::SOS,
            &[&[COMPONENTS as u8, 1, 0x00, 2, 0x11, 3, 0x11], &[0, 63, 0]],
        );
    }
}

fn segment(file: &mut Vec<u8>, marker: u8, parts: &[&[u8]]) {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    file.extend_from_slice(&[0xff, marker]);
    file.extend_from_slice(&(length as u16 + 2).to_be_bytes());
    for part in parts {
        file.extend_from_slice(part);
    }
}

struct BitWriter {
    file: Vec<u8>,
    /// The bits that are not in the file yet are the lowest `count`.
    buffer: u64,
    count: u32,
}

impl BitWriter {
    /// Adds the lowest `count` bits of `bits`, at most 32 and none above them, the highest first.
    #[inline(always)]
    fn put(&mut self, bits: u32, count: u32) {
        self.buffer = self.buffer << count | u64::from(bits);
        self.count += count;
        if self.count >= 32 {
            self.count -= 32;
            let bytes = ((self.buffer >> self.count) as u32).to_be_bytes();
            if bytes.contains(&0xff) {
                bytes.into_iter().for_each(|byte| self.push(byte));
            } else {
                self.file.extend_from_slice(&bytes);
            }
        }
    }

    /// A byte of ones is followed by a 0, so that it does not look like a marker.
    fn push(&mut self, byte: u8) {
        self.file.push(byte);
        if byte == 0xff {
            self.file.push(0);
        }
    }

    /// The last byte is filled up with ones.
    fn finish(mut self) -> Vec<u8> {
        self.put(0x7f, 7);
        while self.count >= 8 {
            self.count -= 8;
            self.push((self.buffer >> self.count) as u8);
        }
        self.file
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::puy_imaging::imaging::jpeg_read;

    // The shortcut gives what a division rounds to, for every step and every coefficient.
    #[test]
    fn divide_is_exact() {
        for step in 1..=255 {
            let reciprocal = Steps::new(&[step as u8; BLOCK], 50).reciprocals[0];
            for value in 0..1 << 14 {
                let expected = (value + 4 * step) / (8 * step);
                assert_eq!(divide(value, step, reciprocal), expected, "{value} by {step}");
            }
        }
    }

    // The code of ones alone is not given to a symbol, also when others are as rare as the
    // place that is kept for it, or need codes of all lengths; and no other code is wasted.
    #[test]
    fn code_of_ones_stays_free() {
        let mut fibonacci = vec![1, 1];
        while fibonacci.len() < 30 {
            fibonacci.push(fibonacci.iter().rev().take(2).sum());
        }
        for used in [&[7][..], &[1, 1, 5, 9, 20], &[1; 256], &fibonacci] {
            let mut counts = [0; SYMBOLS + 1];
            counts[..used.len()].copy_from_slice(used);
            let code = Code::new(&lengths_for(&mut counts));
            let units: u32 =
                (1..).zip(&code.counts).map(|(bits, &n)| u32::from(n) << (16 - bits)).sum();
            let longest = code.codes.iter().map(|&(_, length)| length).max().unwrap();
            assert_eq!(units, (1 << 16) - (1 << (16 - longest)), "{used:?}");
            assert_eq!(code.symbols.len(), used.len(), "{used:?}");
        }
    }

    // Noise and the largest contrasts reach long codes, long values and bytes of ones. The files
    // fit in the memory of the plan, and at steps of 1 the reader gives the samples back.
    #[test]
    fn written_files_can_be_read() {
        let mut seed = 3u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        for (width, height) in [(1, 1), (8, 8), (17, 9), (200, 150)] {
            for (gray, contrast) in [(true, false), (true, true), (false, false), (false, true)] {
                let mut pixels = Vec::new();
                for _ in 0..width * height {
                    let mut sample = || if contrast { (noise() >> 7) * 255 } else { noise() };
                    let [r, g, b] = [sample(), sample(), sample()];
                    pixels.extend_from_slice(&if gray { [r, r, r, 255] } else { [r, g, b, 255] });
                }
                for (quality, full_colors) in [(1, true), (50, false), (85, true), (100, false), (100, true)] {
                    let name = format!(
                        "{width} x {height}, gray {gray}, contrast {contrast}, \
                         quality {quality}, full {full_colors}"
                    );
                    let settings = Settings { quality, full_colors, background: [0; 3] };
                    let plan = plan(&pixels, width, &settings).unwrap();
                    let file =
                        encode(&pixels, width, &settings, &plan.lengths, plan.memory as i64)
                            .unwrap();
                    assert!(file.len() as u64 <= plan.memory, "{name}");
                    let read = jpeg_read::decode(&file).unwrap_or_else(|failure| {
                        panic!("{name}: {failure:?}");
                    });
                    assert_eq!(read.len(), pixels.len(), "{name}");
                    // Averages of the colors do not give single pixels back
                    if quality == 100 && (gray || full_colors) {
                        let off = pixels.iter().zip(&read).map(|(a, b)| a.abs_diff(*b)).max();
                        // The equations of the colors stretch the rounding of Cb and Cr
                        assert!(off <= Some(if gray { 3 } else { 4 }), "{name}: {off:?}");
                    }
                }
            }
        }
    }
}
