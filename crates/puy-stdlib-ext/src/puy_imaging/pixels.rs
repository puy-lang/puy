//! Cropping, turning and mirroring: the pixels are moved, never changed
//! (`docs/spec/stdlib/Puy.Imaging/README.md` 4).
//!
//! The functions append to an empty buffer the caller reserved, so that they allocate nothing.

use puy_ext::prelude::*;

/// The bytes of a pixel: R, G, B, A.
const PIXEL: usize = 4;

/// The pixels of an image that is not empty: rows of `width` pixels from the top, no padding.
pub struct Pixels<'a> {
    bytes: &'a [u8],
    width: usize,
    height: usize,
}

impl<'a> Pixels<'a> {
    pub fn new(bytes: &'a [u8], width: i32) -> Result<Pixels<'a>, PasError> {
        let width = usize::try_from(width).unwrap_or(0);
        if width == 0 || bytes.is_empty() || !bytes.len().is_multiple_of(width * PIXEL) {
            return Err(PasError::argument("invalid pixels"));
        }
        let height = bytes.len() / (width * PIXEL);
        Ok(Pixels { bytes, width, height })
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    /// The rows from the top.
    fn rows(&self) -> std::slice::ChunksExact<'a, u8> {
        self.bytes.chunks_exact(self.width * PIXEL)
    }

    fn pixel(&self, x: usize, y: usize) -> &'a [u8] {
        let start = (y * self.width + x) * PIXEL;
        &self.bytes[start..start + PIXEL]
    }
}

/// A rectangle inside an image.
pub struct Area {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl Area {
    pub fn new(
        of: &Pixels<'_>,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<Area, PasError> {
        // The part of `size` pixels from `start` on a side of `side` pixels
        let part = |start: i32, size: i32, side: usize| {
            let (start, size) = (usize::try_from(start).ok()?, usize::try_from(size).ok()?);
            (size > 0 && start < side && size <= side - start).then_some((start, size))
        };
        match (part(x, width, of.width), part(y, height, of.height)) {
            (Some((x, width)), Some((y, height))) => Ok(Area { x, y, width, height }),
            _ => Err(PasError::argument("the area is outside the image")),
        }
    }

    pub fn byte_len(&self) -> usize {
        self.width * self.height * PIXEL
    }
}

pub fn crop(source: &Pixels<'_>, area: &Area, mut out: Vec<u8>) -> Vec<u8> {
    let columns = area.x * PIXEL..(area.x + area.width) * PIXEL;
    for row in source.rows().skip(area.y).take(area.height) {
        out.extend_from_slice(&row[columns.clone()]);
    }
    out
}

/// A clockwise turn.
#[derive(Clone, Copy)]
pub enum Turn {
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    pub fn from_quarters(quarters: u8) -> Result<Turn, PasError> {
        match quarters {
            1 => Ok(Turn::Quarter),
            2 => Ok(Turn::Half),
            3 => Ok(Turn::ThreeQuarters),
            _ => Err(PasError::argument("invalid rotation")),
        }
    }
}

pub fn rotate(source: &Pixels<'_>, turn: Turn, mut out: Vec<u8>) -> Vec<u8> {
    let (width, height) = (source.width, source.height);
    match turn {
        // The new rows are the old columns: the first from the left, read from the bottom
        Turn::Quarter => {
            for x in 0..width {
                for y in (0..height).rev() {
                    out.extend_from_slice(source.pixel(x, y));
                }
            }
        }
        Turn::Half => {
            for pixel in source.bytes.rchunks_exact(PIXEL) {
                out.extend_from_slice(pixel);
            }
        }
        Turn::ThreeQuarters => {
            for x in (0..width).rev() {
                for y in 0..height {
                    out.extend_from_slice(source.pixel(x, y));
                }
            }
        }
    }
    out
}

pub fn flip(source: &Pixels<'_>, vertical: bool, mut out: Vec<u8>) -> Vec<u8> {
    if vertical {
        for row in source.rows().rev() {
            out.extend_from_slice(row);
        }
    } else {
        for row in source.rows() {
            for pixel in row.rchunks_exact(PIXEL) {
                out.extend_from_slice(pixel);
            }
        }
    }
    out
}

/// The image as its Exif orientation shows it (1 to 8: `docs/spec/stdlib/Puy.Imaging/Files.md` 2).
/// From 5 on, the width and the height change places.
pub fn orient(
    source: &Pixels<'_>,
    orientation: i32,
    mut out: Vec<u8>,
) -> Result<Vec<u8>, PasError> {
    let (width, height) = (source.width, source.height);
    Ok(match orientation {
        1 => {
            out.extend_from_slice(source.bytes);
            out
        }
        2 => flip(source, false, out),
        3 => rotate(source, Turn::Half, out),
        4 => flip(source, true, out),
        // Mirrored along the diagonal from the top left corner
        5 => {
            for x in 0..width {
                for y in 0..height {
                    out.extend_from_slice(source.pixel(x, y));
                }
            }
            out
        }
        6 => rotate(source, Turn::Quarter, out),
        // Mirrored along the other diagonal
        7 => {
            for x in (0..width).rev() {
                for y in (0..height).rev() {
                    out.extend_from_slice(source.pixel(x, y));
                }
            }
            out
        }
        8 => rotate(source, Turn::ThreeQuarters, out),
        _ => return Err(PasError::argument("invalid orientation")),
    })
}
