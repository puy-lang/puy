//! The Rust part of `Puy.Imaging` (`docs/spec/stdlib/Puy.Imaging/README.md`): the work on every
//! pixel of an image. The checks of the arguments and the API are in Pascal; the functions here
//! check again only what they index with.
//!
//! The code of each format is in a module of `src/puy_imaging/`; this file holds the functions
//! Pascal calls, in the order of those modules.
//!
//! A function that takes pixels or a file must not take the `CallCtx` too: with it, the bytes are
//! copied before the call instead of borrowed (`docs/spec/extensions.md` 7.5). What needs the
//! context, `check_memory`, is a call of its own before the work.

// The code is written with no `unsafe`, as it reads files from outside (docs/design/image.md 3.6).
#[path = "../puy_imaging/mod.rs"]
#[forbid(unsafe_code)]
pub(crate) mod imaging;

#[puy_ext::pascal_module(unit = "Puy.Imaging.Native")]
pub mod native {
    use super::imaging::{Failure, Info, jpeg_read, jpeg_write, pixels, png, resize};
    use crate::memory;
    use puy_ext::prelude::*;

    /// Raises `EOutOfMemory` unless `bytes` more fit in what is left to the process and to the
    /// isolate. Pascal calls it before the work, with the most the work will hold at one time.
    #[pascal_function]
    pub fn check_memory(ctx: &mut CallCtx<'_>, bytes: i64) -> Result<(), PasError> {
        memory::check(ctx, bytes)
    }

    // ---- Pixels (`puy_imaging/pixels.rs`) ----

    /// The rectangle of `new_width` by `new_height` pixels whose top left corner is at (`x`, `y`).
    #[pascal_function]
    pub fn crop_pixels(
        source: &[u8],
        width: i32,
        x: i32,
        y: i32,
        new_width: i32,
        new_height: i32,
    ) -> Result<Vec<u8>, PasError> {
        let source = pixels::Pixels::new(source, width)?;
        let area = pixels::Area::new(&source, x, y, new_width, new_height)?;
        let out = memory::reserve(area.byte_len())?;
        Ok(pixels::crop(&source, &area, out))
    }

    /// The image turned clockwise by `quarters` times 90 degrees (1 to 3).
    #[pascal_function]
    pub fn rotate_pixels(
        source: &[u8],
        width: i32,
        quarters: u8,
    ) -> Result<Vec<u8>, PasError> {
        let turn = pixels::Turn::from_quarters(quarters)?;
        let source = pixels::Pixels::new(source, width)?;
        let out = memory::reserve(source.byte_len())?;
        Ok(pixels::rotate(&source, turn, out))
    }

    /// The image mirrored: the columns in the reverse order, or the rows if `vertical`.
    #[pascal_function]
    pub fn flip_pixels(
        source: &[u8],
        width: i32,
        vertical: bool,
    ) -> Result<Vec<u8>, PasError> {
        let source = pixels::Pixels::new(source, width)?;
        let out = memory::reserve(source.byte_len())?;
        Ok(pixels::flip(&source, vertical, out))
    }

    /// The image turned and mirrored as its Exif orientation (1 to 8) says.
    #[pascal_function]
    pub fn orient_pixels(
        source: &[u8],
        width: i32,
        orientation: i32,
    ) -> Result<Vec<u8>, PasError> {
        let source = pixels::Pixels::new(source, width)?;
        let out = memory::reserve(source.byte_len())?;
        pixels::orient(&source, orientation, out)
    }

    // ---- What the readers of all formats return ----

    /// What a file tells of its image without its pixels.
    #[pascal_record(name = "TImageHeader")]
    #[derive(Default)]
    pub struct ImageHeader {
        /// Why the header cannot be read; empty if the other fields are valid.
        pub failure: String,
        /// As stored.
        pub width: i32,
        pub height: i32,
        /// 1 to 8, as in Exif.
        pub orientation: i32,
        /// The most bytes that reading the pixels holds at one time.
        pub memory: i64,
        /// Why reading the pixels is sure to fail; empty if it may succeed.
        pub refusal: String,
    }

    /// The pixels as stored, or why they cannot be read.
    #[pascal_record(name = "TDecodedPixels")]
    pub struct DecodedPixels {
        pub failure: String,
        pub pixels: Vec<u8>,
    }

    /// The reason of a failure in the data; other failures are raised.
    fn reason(failure: Failure) -> Result<String, PasError> {
        match failure {
            Failure::Data(reason) => Ok(reason.into()),
            Failure::Raise(error) => Err(error),
        }
    }

    fn header(result: Result<Info, Failure>) -> Result<ImageHeader, PasError> {
        let info = match result {
            Ok(info) => info,
            Err(failure) => {
                return Ok(ImageHeader { failure: reason(failure)?, ..ImageHeader::default() });
            }
        };
        Ok(ImageHeader {
            failure: String::new(),
            width: info.width,
            height: info.height,
            orientation: info.orientation,
            memory: i64::try_from(info.memory).unwrap_or(i64::MAX),
            refusal: info.readable.err().map_or(Ok(String::new()), reason)?,
        })
    }

    fn decoded(result: Result<Vec<u8>, Failure>) -> Result<DecodedPixels, PasError> {
        match result {
            Ok(pixels) => Ok(DecodedPixels { failure: String::new(), pixels }),
            Err(failure) => Ok(DecodedPixels { failure: reason(failure)?, pixels: Vec::new() }),
        }
    }

    // ---- PNG (`puy_imaging/png.rs`) ----

    #[pascal_function]
    pub fn read_png_header(source: &[u8]) -> Result<ImageHeader, PasError> {
        header(png::info(source))
    }

    #[pascal_function]
    pub fn decode_png_pixels(source: &[u8]) -> Result<DecodedPixels, PasError> {
        decoded(png::decode(source))
    }

    /// The most bytes that `encode_png_pixels` holds at one time.
    #[pascal_function]
    pub fn png_encode_memory(width: i32, height: i32) -> i64 {
        png::encode_memory(width, height)
    }

    /// `level` is 1 (fast) to 3 (small).
    #[pascal_function]
    pub fn encode_png_pixels(source: &[u8], width: i32, level: u8) -> Result<Vec<u8>, PasError> {
        png::encode(source, width, level)
    }

    // ---- Reading JPEG (`puy_imaging/jpeg_read.rs`) ----

    #[pascal_function]
    pub fn read_jpeg_header(source: &[u8]) -> Result<ImageHeader, PasError> {
        header(jpeg_read::info(source))
    }

    #[pascal_function]
    pub fn decode_jpeg_pixels(source: &[u8]) -> Result<DecodedPixels, PasError> {
        decoded(jpeg_read::decode(source))
    }

    // ---- Writing JPEG (`puy_imaging/jpeg_write.rs`) ----

    #[pascal_record(name = "TJpegSettings")]
    pub struct JpegSettings {
        /// 1 to 100.
        pub quality: u8,
        /// 4:4:4 instead of 4:2:0.
        pub full_colors: bool,
        /// The background of the transparent pixels.
        pub red: u8,
        pub green: u8,
        pub blue: u8,
    }

    impl JpegSettings {
        fn settings(&self) -> jpeg_write::Settings {
            jpeg_write::Settings {
                quality: self.quality,
                full_colors: self.full_colors,
                background: [self.red, self.green, self.blue],
            }
        }
    }

    /// What `plan_jpeg` finds out for `encode_jpeg_pixels`.
    #[pascal_record(name = "TJpegPlan")]
    pub struct JpegPlan {
        /// The most bytes that `encode_jpeg_pixels` holds at one time.
        pub memory: i64,
        pub lengths: Vec<u8>,
    }

    /// The most bytes that `plan_jpeg` holds at one time.
    #[pascal_function]
    pub fn jpeg_plan_memory(width: i32, full_colors: bool) -> i64 {
        jpeg_write::plan_memory(width, full_colors)
    }

    /// Goes over the image once, which tells how much memory the second time takes.
    #[pascal_function]
    pub fn plan_jpeg(
        source: &[u8],
        width: i32,
        settings: JpegSettings,
    ) -> Result<JpegPlan, PasError> {
        let plan = jpeg_write::plan(source, width, &settings.settings())?;
        Ok(JpegPlan {
            memory: i64::try_from(plan.memory).unwrap_or(i64::MAX),
            lengths: plan.lengths,
        })
    }

    #[pascal_function]
    pub fn encode_jpeg_pixels(
        source: &[u8],
        width: i32,
        settings: JpegSettings,
        plan: JpegPlan,
    ) -> Result<Vec<u8>, PasError> {
        jpeg_write::encode(source, width, &settings.settings(), &plan.lengths, plan.memory)
    }

    // ---- Resizing (`puy_imaging/resize.rs`) ----

    /// The most bytes that `resize_pixels` holds at one time.
    #[pascal_function]
    pub fn resize_memory(
        width: i32,
        height: i32,
        new_width: i32,
        new_height: i32,
        resampling: u8,
    ) -> Result<i64, PasError> {
        let columns = resize::Side::new(width, new_width)?;
        let rows = resize::Side::new(height, new_height)?;
        let filter = resize::Filter::from_ordinal(resampling)?;
        Ok(resize::memory(columns, rows, filter))
    }

    /// The image with `new_width` by `new_height` pixels. `resampling` is the ordinal of a
    /// `TResampling`.
    #[pascal_function]
    pub fn resize_pixels(
        source: &[u8],
        width: i32,
        new_width: i32,
        new_height: i32,
        resampling: u8,
    ) -> Result<Vec<u8>, PasError> {
        let filter = resize::Filter::from_ordinal(resampling)?;
        resize::resize(source, width, new_width, new_height, filter)
    }
}
