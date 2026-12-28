//! The work on the pixels of `Puy.Imaging`, one module for each group of functions. Written from
//! the public standards and `docs/spec/stdlib/Puy.Imaging/`.

#[cfg(test)]
pub mod broken;
pub mod dct;
pub mod exif;
pub mod jpeg_read;
pub mod jpeg_write;
pub mod pixels;
pub mod png;
pub mod resize;

use puy_ext::prelude::PasError;

/// Why an image cannot be read.
#[derive(Debug)]
pub enum Failure {
    /// The data is broken or of a kind that is not supported: Pascal raises `EImageError` with
    /// this reason after the name of its method.
    Data(&'static str),
    Raise(PasError),
}

impl From<PasError> for Failure {
    fn from(error: PasError) -> Failure {
        Failure::Raise(error)
    }
}

/// What the reader of a format tells of an image without reading its pixels.
pub struct Info {
    /// As stored.
    pub width: i32,
    pub height: i32,
    /// 1 to 8, as in Exif.
    pub orientation: i32,
    /// The most bytes that reading the pixels holds at one time, the pixels among them.
    pub memory: u64,
    /// Fails if reading the pixels is sure to fail, before anything large is allocated.
    pub readable: Result<(), Failure>,
}
