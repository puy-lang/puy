//! The work on the pixels of `Puy.Imaging`, one module for each group of functions. Written from
//! the public standards and `docs/spec/stdlib/Puy.Imaging/`.

#[cfg(test)]
pub mod broken;
pub mod exif;
pub mod jpeg_read;
pub mod jpeg_write;
pub mod memory;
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
