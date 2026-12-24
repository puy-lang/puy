//! Reading and writing PNG (`docs/spec/stdlib/Puy.Imaging/Png.md`), from the PNG specification of
//! the W3C and RFC 1950. The compressed data goes through the DEFLATE codec of System.ZLib.
//!
//! Both ways work row by row: beside the pixels and the file, only two rows are held.

use super::memory::reserve;
use super::{Failure, exif};
use crate::system_zlib::codec::{CHUNK, Deflater, Inflater, crc32};
use crate::system_zlib::native::update_adler32;
use puy_ext::prelude::PasError;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
/// The bytes of a pixel of `TPixelImage`: R, G, B, A.
const PIXEL: usize = 4;
/// The window of DEFLATE.
const WINDOW: usize = 32 * 1024;
/// More than the state of the decompressor and its output of one call take.
const INFLATE_MEMORY: usize = 256 * 1024;
/// More than the state of the compressor takes.
const DEFLATE_MEMORY: usize = 2 * 1024 * 1024;

const CUT_OFF: Failure = Failure::Data("the data ends too early");
const CHECKSUM: Failure = Failure::Data("a checksum does not match");
const HEADER: Failure = Failure::Data("the header is not valid");
const PALETTE: Failure = Failure::Data("the palette is not valid");
const TRANSPARENCY: Failure = Failure::Data("the transparent color is not valid");
const ORDER: Failure = Failure::Data("a chunk is missing, repeated or out of place");
const UNKNOWN_CHUNK: Failure = Failure::Data("a chunk it depends on is not known");
const COMPRESSED: Failure = Failure::Data("the compressed data is damaged");
const TOO_SHORT: Failure = Failure::Data("the data is too short for the size of the image");
const TOO_LONG: Failure = Failure::Data("the data goes on after the last row");
const FILTER: Failure = Failure::Data("the filter of a row is not known");

/// The value of the `N` bytes at the start of `data`, and the rest.
fn split<const N: usize>(data: &[u8]) -> Result<(&[u8; N], &[u8]), Failure> {
    data.split_first_chunk().ok_or(CUT_OFF)
}

// ---- The header ----

#[derive(Clone, Copy, PartialEq, Eq)]
enum Color {
    Gray,
    Rgb,
    Palette,
    GrayAlpha,
    Rgba,
}

#[derive(Clone, Copy)]
struct Header {
    width: usize,
    height: usize,
    /// The bits of a sample.
    depth: usize,
    color: Color,
    interlaced: bool,
}

impl Header {
    fn parse(data: &[u8]) -> Result<Header, Failure> {
        let data: &[u8; 13] = data.try_into().map_err(|_| HEADER)?;
        let [w0, w1, w2, w3, h0, h1, h2, h3, depth, color, compression, filter, interlace] = *data;
        let (color, depths): (Color, &[u8]) = match color {
            0 => (Color::Gray, &[1, 2, 4, 8, 16]),
            2 => (Color::Rgb, &[8, 16]),
            3 => (Color::Palette, &[1, 2, 4, 8]),
            4 => (Color::GrayAlpha, &[8, 16]),
            6 => (Color::Rgba, &[8, 16]),
            _ => return Err(HEADER),
        };
        // The sizes go up to 2^31 - 1, as an Integer does
        let side = |bytes: [u8; 4]| {
            let side = i32::try_from(u32::from_be_bytes(bytes)).map_err(|_| HEADER)?;
            usize::try_from(side).map_err(|_| HEADER)
        };
        let width = side([w0, w1, w2, w3])?;
        let height = side([h0, h1, h2, h3])?;
        let valid = depths.contains(&depth) && compression == 0 && filter == 0 && interlace <= 1;
        if width == 0 || height == 0 || !valid {
            return Err(HEADER);
        }
        Ok(Header { width, height, depth: depth.into(), color, interlaced: interlace == 1 })
    }

    fn bits_per_pixel(&self) -> usize {
        let samples = match self.color {
            Color::Gray | Color::Palette => 1,
            Color::GrayAlpha => 2,
            Color::Rgb => 3,
            Color::Rgba => 4,
        };
        samples * self.depth
    }

    /// The bytes of a row of `width` pixels, without the byte of its filter. In 64 bits, as all
    /// the sizes that are worked out before the image is known to fit in memory.
    fn row_bytes(&self, width: usize) -> u64 {
        (width as u64 * self.bits_per_pixel() as u64).div_ceil(8)
    }

    /// The parts the rows come in, without the empty ones.
    fn passes(&self) -> impl Iterator<Item = Pass> {
        /// The first column and row, and the steps to the next ones.
        const INTERLACED: [(usize, usize, usize, usize); 7] = [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        let steps = if self.interlaced { &INTERLACED[..] } else { &[(0, 0, 1, 1)] };
        let (width, height) = (self.width, self.height);
        steps
            .iter()
            .map(move |&(x, y, step_x, step_y)| Pass {
                x,
                y,
                step_x,
                step_y,
                width: width.saturating_sub(x).div_ceil(step_x),
                height: height.saturating_sub(y).div_ceil(step_y),
            })
            .filter(|pass| pass.width > 0 && pass.height > 0)
    }

    /// The bytes of all the rows with the bytes of their filters.
    fn raw_bytes(&self) -> u64 {
        self.passes()
            .map(|pass| (self.row_bytes(pass.width) + 1).saturating_mul(pass.height as u64))
            .fold(0, u64::saturating_add)
    }

    /// The bytes of the pixels in memory.
    fn pixel_bytes(&self) -> u64 {
        (self.width as u64 * self.height as u64).saturating_mul(PIXEL as u64)
    }

    /// Fails if `compressed` bytes cannot hold all the rows: DEFLATE makes at most 1032 bytes out
    /// of one.
    fn check_length(&self, compressed: u64) -> Result<(), Failure> {
        if self.raw_bytes() / 1032 > compressed { Err(TOO_SHORT) } else { Ok(()) }
    }
}

struct Pass {
    x: usize,
    y: usize,
    step_x: usize,
    step_y: usize,
    width: usize,
    height: usize,
}

// ---- The chunks ----

struct Chunk<'a> {
    kind: &'a [u8; 4],
    data: &'a [u8],
    /// Whether the checksum matches.
    intact: bool,
}

/// Takes the next chunk off `rest`. `check` tells whether its checksum matters.
fn next_chunk<'a>(
    rest: &mut &'a [u8],
    check: impl Fn(&[u8; 4]) -> bool,
) -> Result<Chunk<'a>, Failure> {
    let (length, after) = split::<4>(rest)?;
    let length = u32::from_be_bytes(*length) as usize;
    let (kind, _) = split::<4>(after)?;
    let (body, after) = after
        .split_at_checked(length.saturating_add(kind.len()))
        .ok_or(CUT_OFF)?;
    let (checksum, after) = split::<4>(after)?;
    *rest = after;
    let intact = !check(kind) || crc32(0, body) == u32::from_be_bytes(*checksum);
    Ok(Chunk { kind, data: &body[kind.len()..], intact })
}

/// What can be told of an image without reading its pixels.
pub struct Info {
    pub width: i32,
    pub height: i32,
    pub orientation: i32,
    /// The most bytes [`decode`] holds at one time, the pixels among them.
    pub memory: u64,
    /// Fails if [`decode`] is sure to fail, before anything large is allocated.
    pub readable: Result<(), Failure>,
}

/// Reads the header, and looks through the other chunks as far as the data goes.
pub fn info(source: &[u8]) -> Result<Info, Failure> {
    let (header, mut rest) = read_header(source)?;
    let mut orientation = exif::UPRIGHT;
    let mut compressed = 0u64;
    let mut parts = 0;
    let mut ended = false;
    while let Ok(chunk) = next_chunk(&mut rest, |kind| kind == b"eXIf") {
        match chunk.kind {
            b"eXIf" if chunk.intact => orientation = exif::orientation(chunk.data),
            b"IDAT" => {
                compressed += chunk.data.len() as u64;
                parts += 1;
            }
            b"IEND" => {
                ended = true;
                break;
            }
            _ => {}
        }
    }
    let joined = if parts > 1 { compressed } else { 0 };
    let rows = 2 * header.row_bytes(header.width);
    Ok(Info {
        width: header.width as i32,
        height: header.height as i32,
        orientation,
        memory: header
            .pixel_bytes()
            .saturating_add(joined + rows + INFLATE_MEMORY as u64),
        readable: if ended { header.check_length(compressed) } else { Err(CUT_OFF) },
    })
}

/// The header, and what follows its chunk.
fn read_header(source: &[u8]) -> Result<(Header, &[u8]), Failure> {
    let mut rest = source
        .strip_prefix(&SIGNATURE)
        .ok_or(Failure::Data("the signature is not the one of a PNG"))?;
    let chunk = next_chunk(&mut rest, |_| true)?;
    if chunk.kind != b"IHDR" {
        return Err(ORDER);
    }
    if !chunk.intact {
        return Err(CHECKSUM);
    }
    Ok((Header::parse(chunk.data)?, rest))
}

/// How the samples become colors, from `PLTE` and `tRNS`.
struct Colors {
    palette: Vec<[u8; PIXEL]>,
    /// The samples of the one color that is transparent, three times the same for gray.
    transparent: Option<[u16; 3]>,
}

/// Reads the pixels: R, G, B, A of each, as the image is stored.
pub fn decode(source: &[u8]) -> Result<Vec<u8>, Failure> {
    let (header, mut rest) = read_header(source)?;
    let mut colors = Colors { palette: Vec::new(), transparent: None };
    // The chunks of the data follow each other, so where they start and how many they are is enough
    // to find them again. A list of them could take more memory than the file, if they are empty
    let mut first_part = rest;
    let mut parts = 0usize;
    let mut compressed = 0;
    let mut transparency_read = false;
    let mut parts_ended = false;
    loop {
        let start = rest;
        let chunk = next_chunk(&mut rest, |_| true)?;
        if !chunk.intact {
            return Err(CHECKSUM);
        }
        parts_ended |= chunk.kind != b"IDAT" && parts > 0;
        match chunk.kind {
            b"IDAT" if parts_ended => return Err(ORDER),
            b"IDAT" => {
                if parts == 0 {
                    first_part = start;
                }
                parts += 1;
                compressed += chunk.data.len();
            }
            b"IEND" => break,
            // The other types may come with a palette, as a hint for screens of few colors
            b"PLTE" if header.color != Color::Palette => {}
            b"PLTE" => {
                if !colors.palette.is_empty() || parts > 0 {
                    return Err(ORDER);
                }
                colors.palette = read_palette(chunk.data, header.depth)?;
            }
            b"tRNS" => {
                let early = header.color == Color::Palette && colors.palette.is_empty();
                if early || transparency_read || parts > 0 {
                    return Err(ORDER);
                }
                transparency_read = true;
                read_transparency(chunk.data, &header, &mut colors)?;
            }
            b"IHDR" => return Err(ORDER),
            // The case of the first letter tells whether an image can be read without the chunk
            kind if kind[0].is_ascii_lowercase() => {}
            _ => return Err(UNKNOWN_CHUNK),
        }
    }
    if parts == 0 || header.color == Color::Palette && colors.palette.is_empty() {
        return Err(ORDER);
    }
    header.check_length(compressed as u64)?;

    let size = usize::try_from(header.pixel_bytes())
        .ok()
        .filter(|&size| i32::try_from(size).is_ok())
        .ok_or(Failure::Data("the pixels do not fit in one TBytes"))?;
    let mut pixels = reserve(size)?;
    pixels.resize(size, 0);
    let mut rows = Rows::new(&header, &colors, &mut pixels)?;
    // Their checksums were compared above
    let mut next_part = || next_chunk(&mut first_part, |_| false).map(|chunk| chunk.data);
    if parts == 1 {
        inflate(next_part()?, &mut rows)?;
    } else {
        let mut joined = reserve(compressed)?;
        for _ in 0..parts {
            joined.extend_from_slice(next_part()?);
        }
        inflate(&joined, &mut rows)?;
    }
    Ok(pixels)
}

fn read_palette(data: &[u8], depth: usize) -> Result<Vec<[u8; PIXEL]>, Failure> {
    let (entries, rest) = data.as_chunks::<3>();
    if !rest.is_empty() || entries.is_empty() || entries.len() > 1 << depth {
        return Err(PALETTE);
    }
    Ok(entries.iter().map(|&[r, g, b]| [r, g, b, 255]).collect())
}

fn read_transparency(data: &[u8], header: &Header, colors: &mut Colors) -> Result<(), Failure> {
    // Only the bits of the depth count; the ones above may hold anything
    let sample = |bytes: [u8; 2]| u16::from_be_bytes(bytes) & (u16::MAX >> (16 - header.depth));
    match (header.color, data) {
        (Color::Palette, alphas) if alphas.len() <= colors.palette.len() => {
            for (color, &alpha) in colors.palette.iter_mut().zip(alphas) {
                color[3] = alpha;
            }
        }
        (Color::Gray, &[a, b]) => colors.transparent = Some([sample([a, b]); 3]),
        (Color::Rgb, &[a, b, c, d, e, f]) => {
            colors.transparent = Some([[a, b], [c, d], [e, f]].map(sample));
        }
        // These hold the opacity of every pixel already
        (Color::GrayAlpha | Color::Rgba, _) => {}
        _ => return Err(TRANSPARENCY),
    }
    Ok(())
}

/// Decompresses the zlib stream into the rows and checks its trailer.
fn inflate(stream: &[u8], rows: &mut Rows<'_>) -> Result<(), Failure> {
    let (&[method, flags], mut rest) = split::<2>(stream)?;
    let checked = u16::from_be_bytes([method, flags]).is_multiple_of(31);
    let dictionary = flags & 0x20 != 0;
    if method & 0x0f != 8 || method >> 4 > 7 || !checked || dictionary {
        return Err(COMPRESSED);
    }
    // Always the largest window: some writers state one that is too small
    let mut inflater = Inflater::new(WINDOW);
    let mut checksum = 1;
    while !inflater.is_done() {
        let output = inflater.pull(rest, CHUNK).map_err(|_| COMPRESSED)?;
        if output.consumed == 0 && output.bytes.is_empty() && !inflater.is_done() {
            return Err(CUT_OFF);
        }
        rest = &rest[output.consumed..];
        checksum = update_adler32(checksum, &output.bytes, 0, output.bytes.len() as u32)?;
        rows.push(&output.bytes)?;
    }
    if !rows.is_complete() {
        return Err(TOO_SHORT);
    }
    let (trailer, _) = split::<4>(rest)?;
    if checksum == u32::from_be_bytes(*trailer) { Ok(()) } else { Err(CHECKSUM) }
}

// ---- The rows ----

/// Puts the decompressed bytes, in parts of any size, into the pixels.
struct Rows<'a> {
    header: &'a Header,
    colors: &'a Colors,
    pixels: &'a mut [u8],
    passes: std::vec::IntoIter<Pass>,
    /// `None` after the last row.
    pass: Option<Pass>,
    /// The row of the pass that is being filled.
    y: usize,
    filter: Option<u8>,
    /// The bytes of the row so far; it is as long as the row at the end.
    row: Vec<u8>,
    /// The row above without its filter: zeros at the start of a pass.
    above: Vec<u8>,
}

impl<'a> Rows<'a> {
    fn new(
        header: &'a Header,
        colors: &'a Colors,
        pixels: &'a mut [u8],
    ) -> Result<Rows<'a>, PasError> {
        // No pass has a longer row than the image
        let longest = usize::try_from(header.row_bytes(header.width)).unwrap_or(usize::MAX);
        let mut rows = Rows {
            header,
            colors,
            pixels,
            passes: header.passes().collect::<Vec<_>>().into_iter(),
            pass: None,
            y: 0,
            filter: None,
            row: reserve(longest)?,
            above: reserve(longest)?,
        };
        rows.next_pass();
        Ok(rows)
    }

    fn next_pass(&mut self) {
        self.pass = self.passes.next();
        self.y = 0;
        self.above.clear();
        self.above.resize(self.row_bytes(), 0);
    }

    fn row_bytes(&self) -> usize {
        let width = self.pass.as_ref().map_or(0, |pass| pass.width);
        self.header.row_bytes(width) as usize
    }

    fn is_complete(&self) -> bool {
        self.pass.is_none()
    }

    fn push(&mut self, mut bytes: &[u8]) -> Result<(), Failure> {
        while let Some((&first, after)) = bytes.split_first() {
            if self.is_complete() {
                return Err(TOO_LONG);
            }
            if self.filter.is_none() {
                self.filter = Some(first);
                bytes = after;
            }
            let missing = self.row_bytes() - self.row.len();
            let (part, after) = bytes.split_at(missing.min(bytes.len()));
            self.row.extend_from_slice(part);
            bytes = after;
            if part.len() == missing {
                self.finish_row()?;
            }
        }
        Ok(())
    }

    fn finish_row(&mut self) -> Result<(), Failure> {
        let (Some(filter), Some(pass)) = (self.filter.take(), &self.pass) else {
            return Ok(());
        };
        unfilter(filter, &mut self.row, &self.above, self.header.bits_per_pixel().div_ceil(8))?;
        let first = ((pass.y + self.y * pass.step_y) * self.header.width + pass.x) * PIXEL;
        let targets = self.pixels[first..]
            .chunks_mut(pass.step_x * PIXEL)
            .take(pass.width)
            .map(|chunk| chunk.first_chunk_mut().expect("the chunks start at whole pixels"));
        expand(&self.row, self.header, self.colors, targets)?;
        self.y += 1;
        std::mem::swap(&mut self.row, &mut self.above);
        self.row.clear();
        if self.y == pass.height {
            self.next_pass();
        }
        Ok(())
    }
}

/// Undoes the filter of a row. `step` is the distance to the byte to the left: the bytes of a
/// pixel, at least 1.
fn unfilter(filter: u8, row: &mut [u8], above: &[u8], step: usize) -> Result<(), Failure> {
    match (filter, step) {
        (0, _) => {}
        (2, _) => {
            for (byte, &up) in row.iter_mut().zip(above) {
                *byte = byte.wrapping_add(up);
            }
        }
        (1 | 3 | 4, 1) => unfilter_left::<1>(filter, row, above),
        (1 | 3 | 4, 2) => unfilter_left::<2>(filter, row, above),
        (1 | 3 | 4, 3) => unfilter_left::<3>(filter, row, above),
        (1 | 3 | 4, 4) => unfilter_left::<4>(filter, row, above),
        (1 | 3 | 4, 6) => unfilter_left::<6>(filter, row, above),
        (1 | 3 | 4, 8) => unfilter_left::<8>(filter, row, above),
        _ => return Err(FILTER),
    }
    Ok(())
}

/// The filters that use the pixel to the left, of `N` bytes: 1, 3 and 4. A row is always whole
/// pixels here, as pixels of less than a byte have an `N` of 1.
fn unfilter_left<const N: usize>(filter: u8, row: &mut [u8], above: &[u8]) {
    let mut left = [0u8; N];
    let mut corner = [0u8; N];
    let pixels = row.as_chunks_mut::<N>().0.iter_mut();
    let pixels = pixels.zip(above.as_chunks::<N>().0);
    // One loop for each filter, so that each is compiled on its own
    match filter {
        1 => {
            for (pixel, _) in pixels {
                for i in 0..N {
                    left[i] = pixel[i].wrapping_add(left[i]);
                }
                *pixel = left;
            }
        }
        3 => {
            for (pixel, up) in pixels {
                for i in 0..N {
                    left[i] = pixel[i].wrapping_add(average(left[i], up[i]));
                }
                *pixel = left;
            }
        }
        _ => {
            for (pixel, up) in pixels {
                for i in 0..N {
                    left[i] = pixel[i].wrapping_add(paeth(left[i], up[i], corner[i]));
                }
                *pixel = left;
                corner = *up;
            }
        }
    }
}

/// What filter 3 predicts.
#[inline(always)]
fn average(left: u8, up: u8) -> u8 {
    ((u16::from(left) + u16::from(up)) / 2) as u8
}

/// What filter 4 predicts: of the three neighbors, the one closest to `left + up - corner`; if
/// two are as close, the first in the order left, up, corner.
#[inline(always)]
fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let (a, b, c) = (i16::from(left), i16::from(up), i16::from(corner));
    let to_left = (b - c).abs();
    let to_up = (a - c).abs();
    let to_corner = (a + b - 2 * c).abs();
    if to_left <= to_up && to_left <= to_corner {
        left
    } else if to_up <= to_corner {
        up
    } else {
        corner
    }
}

/// Turns a row of the file into pixels.
fn expand<'a>(
    row: &[u8],
    header: &Header,
    colors: &Colors,
    targets: impl Iterator<Item = &'a mut [u8; PIXEL]>,
) -> Result<(), Failure> {
    let alpha = |color: [u16; 3]| if colors.transparent == Some(color) { 0 } else { 255 };
    // 16 bits to 8, to the nearest
    let narrow = |sample: u16| ((u32::from(sample) * 255 + 32767) / 65535) as u8;
    let depth = header.depth;
    match (header.color, depth) {
        (Color::Gray | Color::Palette, 1..=8) => {
            let most = (1u16 << depth) - 1;
            for (x, target) in targets.enumerate() {
                // The first pixel is in the highest bits
                let shift = 8 - depth - x * depth % 8;
                let sample = u16::from(row[x * depth / 8]) >> shift & most;
                *target = if header.color == Color::Palette {
                    *colors
                        .palette
                        .get(usize::from(sample))
                        .ok_or(Failure::Data("a pixel is outside the palette"))?
                } else {
                    let gray = (sample * (255 / most)) as u8;
                    [gray, gray, gray, alpha([sample; 3])]
                };
            }
        }
        (Color::Gray | Color::Palette, _) => {
            for (&bytes, target) in row.as_chunks::<2>().0.iter().zip(targets) {
                let sample = u16::from_be_bytes(bytes);
                let gray = narrow(sample);
                *target = [gray, gray, gray, alpha([sample; 3])];
            }
        }
        (Color::GrayAlpha, 8) => {
            for (&[gray, alpha], target) in row.as_chunks::<2>().0.iter().zip(targets) {
                *target = [gray, gray, gray, alpha];
            }
        }
        (Color::GrayAlpha, _) => {
            for (&[a, b, c, d], target) in row.as_chunks::<4>().0.iter().zip(targets) {
                let gray = narrow(u16::from_be_bytes([a, b]));
                *target = [gray, gray, gray, narrow(u16::from_be_bytes([c, d]))];
            }
        }
        (Color::Rgb, 8) => {
            for (&[r, g, b], target) in row.as_chunks::<3>().0.iter().zip(targets) {
                *target = [r, g, b, alpha([r, g, b].map(u16::from))];
            }
        }
        (Color::Rgb, _) => {
            for (&[a, b, c, d, e, f], target) in row.as_chunks::<6>().0.iter().zip(targets) {
                let color = [[a, b], [c, d], [e, f]].map(u16::from_be_bytes);
                let [r, g, b] = color.map(narrow);
                *target = [r, g, b, alpha(color)];
            }
        }
        (Color::Rgba, 8) => {
            for (pixel, target) in row.as_chunks::<4>().0.iter().zip(targets) {
                *target = *pixel;
            }
        }
        (Color::Rgba, _) => {
            for (samples, target) in row.as_chunks::<8>().0.iter().zip(targets) {
                for (&bytes, value) in samples.as_chunks::<2>().0.iter().zip(target) {
                    *value = narrow(u16::from_be_bytes(bytes));
                }
            }
        }
    }
    Ok(())
}

// ---- Writing ----

/// The most bytes of a file whose rows, with the bytes of their filters, are `raw` bytes.
fn file_bound(raw: usize) -> usize {
    // The compressor stores what it cannot shrink, in blocks of 32 KiB or more (except the last)
    // that each take a few bytes more; the constant covers the chunks around the data
    raw + raw / 1024 + 128
}

/// The most bytes that [`encode`] holds at one time beside the pixels it is given.
pub fn encode_memory(width: i32, height: i32) -> i64 {
    let row = i64::from(width) * PIXEL as i64;
    let raw = (row + 1) * i64::from(height);
    raw + raw / 1024 + 128 + 4 * row + DEFLATE_MEMORY as i64
}

/// Writes `pixels`, rows of `width` pixels, as a PNG of 8 bits a sample: RGBA, or RGB if every
/// pixel is opaque. `level` is one of the codec of System.ZLib, 1 to 3.
pub fn encode(pixels: &[u8], width: i32, level: u8) -> Result<Vec<u8>, PasError> {
    let row = usize::try_from(width).unwrap_or(0) * PIXEL;
    if row == 0 || pixels.is_empty() || !pixels.len().is_multiple_of(row) {
        return Err(PasError::argument("invalid pixels"));
    }
    if !(1..=3).contains(&level) {
        return Err(PasError::argument("invalid compression level"));
    }
    let opaque = pixels.as_chunks::<PIXEL>().0.iter().all(|pixel| pixel[3] == 255);
    if opaque {
        write::<3>(pixels, row, level, 2)
    } else {
        write::<4>(pixels, row, level, 6)
    }
}

/// `N` is the number of samples that are written of each pixel, `color` the number of the type.
fn write<const N: usize>(
    pixels: &[u8],
    pixel_row: usize,
    level: u8,
    color: u8,
) -> Result<Vec<u8>, PasError> {
    let width = pixel_row / PIXEL;
    let height = pixels.len() / pixel_row;
    let mut file = reserve(file_bound((width * N + 1) * height))?;
    file.extend_from_slice(&SIGNATURE);
    chunk(&mut file, b"IHDR", |file| {
        file.extend_from_slice(&(width as u32).to_be_bytes());
        file.extend_from_slice(&(height as u32).to_be_bytes());
        file.extend_from_slice(&[8, color, 0, 0, 0]);
        Ok(())
    })?;
    chunk(&mut file, b"IDAT", |file| {
        // The zlib header for a window of 32 KiB
        file.extend_from_slice(&[0x78, 0x9c]);
        let mut filters = Filters::<N>::new(width * N)?;
        let mut deflater = Deflater::new(WINDOW, level);
        let mut checksum = 1;
        for (y, row) in pixels.chunks_exact(pixel_row).enumerate() {
            let filtered = filters.next_row(row);
            checksum = update_adler32(checksum, filtered, 0, filtered.len() as u32)?;
            deflater.write(filtered, y + 1 == height, file);
        }
        file.extend_from_slice(&checksum.to_be_bytes());
        Ok(())
    })?;
    chunk(&mut file, b"IEND", |_| Ok(()))?;
    // Neither a chunk nor a TBytes can be longer; only pixels close to that size get here
    if i32::try_from(file.len()).is_err() {
        return Err(super::memory::out_of_memory());
    }
    file.shrink_to_fit();
    Ok(file)
}

fn chunk(
    file: &mut Vec<u8>,
    kind: &[u8; 4],
    data: impl FnOnce(&mut Vec<u8>) -> Result<(), PasError>,
) -> Result<(), PasError> {
    let start = file.len();
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(kind);
    data(file)?;
    let length = (file.len() - start - 8) as u32;
    file[start..start + 4].copy_from_slice(&length.to_be_bytes());
    let checksum = crc32(0, &file[start + 4..]);
    file.extend_from_slice(&checksum.to_be_bytes());
    Ok(())
}

/// Chooses the filter of every row: the one whose result has the smallest sum of absolute values
/// when its bytes are taken as signed, which the PNG specification suggests.
struct Filters<const N: usize> {
    row: Vec<u8>,
    above: Vec<u8>,
    /// Each with the byte of its filter first.
    best: Vec<u8>,
    trial: Vec<u8>,
}

impl<const N: usize> Filters<N> {
    fn new(row_bytes: usize) -> Result<Self, PasError> {
        let zeros = |size: usize| {
            let mut buffer = reserve(size)?;
            buffer.resize(size, 0);
            Ok::<_, PasError>(buffer)
        };
        Ok(Self {
            row: zeros(row_bytes)?,
            above: zeros(row_bytes)?,
            best: zeros(row_bytes + 1)?,
            trial: zeros(row_bytes + 1)?,
        })
    }

    /// The filter and the filtered bytes of the next row of pixels.
    fn next_row(&mut self, pixels: &[u8]) -> &[u8] {
        std::mem::swap(&mut self.row, &mut self.above);
        let samples = self.row.as_chunks_mut::<N>().0;
        for (pixel, target) in pixels.as_chunks::<PIXEL>().0.iter().zip(samples) {
            target.copy_from_slice(&pixel[..N]);
        }
        let mut best_cost = u64::MAX;
        for filter in 0..=4 {
            self.trial[0] = filter;
            apply::<N>(filter, &self.row, &self.above, &mut self.trial[1..]);
            let cost = cost(&self.trial[1..]);
            if cost < best_cost {
                best_cost = cost;
                std::mem::swap(&mut self.best, &mut self.trial);
            }
        }
        &self.best
    }
}

fn cost(filtered: &[u8]) -> u64 {
    // In parts whose sums fit in 32 bits, which is faster
    let sum = |part: &[u8]| part.iter().map(|&b| u32::from((b as i8).unsigned_abs())).sum::<u32>();
    filtered.chunks(4096).map(|part| u64::from(sum(part))).sum()
}

fn apply<const N: usize>(filter: u8, row: &[u8], above: &[u8], target: &mut [u8]) {
    // The first pixel has nothing to its left
    let (first, rest) = target.split_at_mut(N);
    for (i, byte) in first.iter_mut().enumerate() {
        let predicted = match filter {
            0 | 1 => 0,
            3 => average(0, above[i]),
            _ => above[i],
        };
        *byte = row[i].wrapping_sub(predicted);
    }
    let bytes = rest
        .iter_mut()
        .zip(&row[N..])
        .zip(row)
        .zip(&above[N..])
        .zip(above)
        .map(|((((target, byte), left), up), corner)| (target, byte, left, up, corner));
    match filter {
        0 => bytes.for_each(|(t, b, ..)| *t = *b),
        1 => bytes.for_each(|(t, b, l, ..)| *t = b.wrapping_sub(*l)),
        2 => bytes.for_each(|(t, b, _, u, _)| *t = b.wrapping_sub(*u)),
        3 => bytes.for_each(|(t, b, l, u, _)| *t = b.wrapping_sub(average(*l, *u))),
        _ => bytes.for_each(|(t, b, l, u, c)| *t = b.wrapping_sub(paeth(*l, *u, *c))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::puy_imaging::imaging::broken;

    /// A PNG with the chunks given, whose checksums are right.
    fn png(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut file = SIGNATURE.to_vec();
        for (kind, data) in chunks {
            chunk(&mut file, kind, |file| {
                file.extend_from_slice(data);
                Ok(())
            })
            .expect("nothing here fails");
        }
        file
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut stream = vec![0x78, 0x9c];
        Deflater::new(WINDOW, 3).write(data, true, &mut stream);
        let checksum = update_adler32(1, data, 0, data.len() as u32).expect("a valid range");
        stream.extend_from_slice(&checksum.to_be_bytes());
        stream
    }

    fn header(width: u32, height: u32, depth: u8, color: u8, interlace: u8) -> Vec<u8> {
        let mut data = [width.to_be_bytes(), height.to_be_bytes()].concat();
        data.extend_from_slice(&[depth, color, 0, 0, interlace]);
        data
    }

    /// A small image of every type, with noise for rows of every filter.
    fn seeds() -> Vec<Vec<u8>> {
        let mut seeds = Vec::new();
        for (color, depths) in
            [(0, &[1, 2, 4, 8, 16][..]), (2, &[8, 16]), (3, &[1, 2, 4, 8]), (4, &[8, 16]), (6, &[8, 16])]
        {
            for &depth in depths {
                for interlace in 0..=1 {
                    let ihdr = header(9, 6, depth, color, interlace);
                    let parsed = Header::parse(&ihdr).unwrap_or_else(|_| panic!("{ihdr:?}"));
                    let mut raw = Vec::new();
                    for pass in parsed.passes() {
                        for y in 0..pass.height {
                            raw.push((y % 5) as u8);
                            let bytes = parsed.row_bytes(pass.width) as usize;
                            raw.extend((0..bytes).map(|x| (x * 37 + y * 11) as u8));
                        }
                    }
                    let data = zlib(&raw);
                    let (first, second) = data.split_at(data.len() / 2);
                    let palette: Vec<u8> = (0..3 << depth.min(8)).map(|i| i as u8).collect();
                    let mut chunks: Vec<(&[u8; 4], &[u8])> = vec![(b"IHDR", &ihdr)];
                    if color == 3 {
                        chunks.push((b"PLTE", &palette));
                        chunks.push((b"tRNS", &[0, 128]));
                    } else if color == 0 {
                        chunks.push((b"tRNS", &[0, 1]));
                    }
                    chunks.extend([(b"IDAT", first), (b"IDAT", second)]);
                    chunks.push((b"eXIf", b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0"));
                    chunks.push((b"IEND", &[]));
                    seeds.push(png(&chunks));
                }
            }
        }
        seeds
    }

    /// Makes the checksums of the chunks right, as far as the lengths make sense.
    fn repair(file: &mut [u8]) {
        let mut at = SIGNATURE.len();
        while let Some(length) = file.get(at..).and_then(|rest| rest.first_chunk()) {
            let body = at + 4..at + 8 + u32::from_be_bytes(*length) as usize;
            let Some(checksum) = file.get(body.clone()).map(|body| crc32(0, body)) else {
                return;
            };
            let Some(slot) = file.get_mut(body.end..body.end + 4) else {
                return;
            };
            slot.copy_from_slice(&checksum.to_be_bytes());
            at = body.end + 4;
        }
    }

    // Broken files are failures, never panics, and an image has all the pixels of its header.
    #[test]
    fn broken_files() {
        broken::feed(&seeds(), repair, |file| {
            // As Pascal does: the size is checked before the pixels are read
            let info = info(file)?;
            info.readable?;
            let pixels = i64::from(info.width) * i64::from(info.height);
            if pixels > 1 << 20 {
                return Err(TOO_SHORT);
            }
            let decoded = decode(file)?;
            assert_eq!(decoded.len() as i64, pixels * 4);
            Ok(decoded)
        });
    }

    // The longest file fits in what is reserved for it: noise cannot be compressed, so its rows
    // are stored.
    #[test]
    fn noise_stays_within_the_bound() {
        for (width, height) in [(1, 1), (100, 1), (1, 3000), (700, 300)] {
            let mut seed = 42u32;
            let pixels: Vec<u8> = (0..width * height * 4)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24) as u8
                })
                .collect();
            for level in 1..=3 {
                let file = encode(&pixels, width as i32, level).expect("valid pixels");
                let bound = file_bound((width * 4 + 1) * height);
                assert!(file.len() <= bound, "{width} x {height}: {} > {bound}", file.len());
                assert!(decode(&file).expect("a valid file") == pixels, "{width} x {height}");
            }
        }
    }

    // The largest sizes a header can state: nothing overflows, on 32 bits as well.
    #[test]
    fn largest_sizes_are_refused() {
        for (width, height) in [(0x7fff_ffff, 0x7fff_ffff), (0x7fff_ffff, 1), (1, 0x7fff_ffff)] {
            for interlace in 0..=1 {
                let ihdr = header(width, height, 16, 6, interlace);
                let file = png(&[(b"IHDR", &ihdr), (b"IDAT", &zlib(&[0; 9])), (b"IEND", &[])]);
                let info = info(&file).unwrap_or_else(|_| panic!("{width} x {height}"));
                assert_eq!((info.width as u32, info.height as u32), (width, height));
                assert!(info.readable.is_err(), "{width} x {height}");
                assert!(decode(&file).is_err(), "{width} x {height}");
            }
        }
    }
}
