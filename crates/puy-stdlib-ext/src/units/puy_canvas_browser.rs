//! The Rust part of `Puy.Canvas.Browser`: the commands to a canvas of the page
//! (`docs/spec/stdlib/Puy.Canvas.Browser/README.md`, `docs/design/canvas.md` 3.8).
//!
//! A runtime whose page gives canvases (the browser's, `puy-runtime-web`) adds its source of them
//! to the `HostSet` of the isolates as a [`BrowserCanvases`] in `HostSet::extras`
//! (`docs/design/host-interface.md` 3.1). A command without an answer that fails says so later, in
//! [`CanvasSurface::failure`].

use puy_ext::HostFuture;

/// The canvases of an isolate, as a runtime adds them to `HostSet::extras`.
pub struct BrowserCanvases(pub Box<dyn CanvasSource>);

/// The canvases the page gives by name.
pub trait CanvasSource {
    /// Opens the canvas given under `name`: `None` when there is none, the text of the reason when
    /// it cannot be drawn on.
    fn open(&mut self, name: &str) -> Result<Option<Box<dyn CanvasSurface>>, String>;
    /// Waits until a canvas is given under `name`: at once if one is.
    fn wait(&mut self, name: &str) -> HostFuture<()>;
    /// Makes of `pixels` (R, G, B and A of each, row by row) what [`CanvasSurface::draw_image`]
    /// draws. The error is the text of the reason.
    fn image(
        &mut self,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<Box<dyn CanvasImage>, String>;
}

/// Pixels in a form of the host, given up when dropped.
pub trait CanvasImage {
    /// The number the host knows them by.
    fn id(&self) -> u32;
}

/// The size of a canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasSize {
    /// In pixels.
    pub width: u32,
    pub height: u32,
    /// How many pixels 1 of the coordinates is before any transform of the program.
    pub scale: f64,
}

/// A path: its commands (the numbers of `TPathOp`) and as many coordinates as they need, which
/// [`path`] has checked.
#[derive(Clone, Copy)]
pub struct CanvasPath<'a> {
    pub ops: &'a [u8],
    pub points: &'a [f64],
}

/// How a path is stroked. `cap` and `join` are the numbers of `TLineCap` and `TLineJoin`.
pub struct CanvasLine<'a> {
    pub width: f64,
    pub cap: u8,
    pub join: u8,
    pub miter_limit: f64,
    pub dash: &'a [f64],
    pub dash_offset: f64,
}

/// A font. `families` are the names in the order they are tried, separated by commas.
pub struct CanvasFont<'a> {
    pub families: &'a str,
    pub size: f64,
    pub weight: u32,
    pub italic: bool,
}

/// An open canvas. Dropping it gives the page its state back.
pub trait CanvasSurface {
    fn size(&self) -> CanvasSize;
    fn save(&mut self);
    fn restore(&mut self);
    fn transform(&mut self, matrix: [f64; 6]);
    fn clip(&mut self, path: CanvasPath<'_>, even_odd: bool);
    /// The color (`0xRRGGBBAA`) and the opacity of the fills, strokes and texts that follow.
    fn set_color(&mut self, rgba: u32, alpha: f64);
    /// As [`CanvasSurface::set_color`], with a gradient: `at` holds 4 numbers for a linear one and
    /// 6 for a radial one, and `offsets` as many as `colors`.
    fn set_gradient(&mut self, at: &[f64], offsets: &[f64], colors: &[u32], alpha: f64);
    fn fill(&mut self, path: CanvasPath<'_>, even_odd: bool);
    fn stroke(&mut self, path: CanvasPath<'_>, line: &CanvasLine<'_>);
    /// `align` is the number of a `TTextAlign`.
    fn fill_text(&mut self, text: &str, x: f64, y: f64, align: u8, font: &CanvasFont<'_>);
    /// Draws the pixels `image` from the rectangle of the first 4 numbers of `at` to the one of the
    /// others.
    fn draw_image(&mut self, image: u32, at: &[f64; 8], smooth: bool, alpha: f64);
    /// The width of `text`, and the ascent and the descent of the font.
    fn measure_text(&mut self, text: &str, font: &CanvasFont<'_>) -> [f64; 3];
    /// Writes the pixels of the canvas, whose size is `width` by `height`, to `out`.
    fn read(&mut self, width: u32, height: u32, out: &mut [u8]);
    /// Why the first command that failed since the last call did, if one did.
    fn failure(&mut self) -> Option<String>;
}

/// The path of `ops` and `points`. `None` for one that is not to be drawn: a coordinate is not
/// finite (`docs/spec/stdlib/Puy.Canvas/README.md` 7). The host reads as many coordinates as the
/// commands need, so another count is an error.
fn path<'a>(ops: &'a [u8], points: &'a [f64]) -> Result<Option<CanvasPath<'a>>, &'static str> {
    // By the numbers of `TPathOp`: MoveTo, LineTo, QuadTo, CurveTo, Close
    const NUMBERS: [usize; 5] = [2, 2, 4, 6, 0];
    let mut needed = 0;
    for &op in ops {
        needed += NUMBERS
            .get(usize::from(op))
            .ok_or("not a command of a path")?;
    }
    if needed != points.len() {
        return Err("not the coordinates of the path");
    }
    let finite = points.iter().all(|n| n.is_finite());
    Ok(finite.then_some(CanvasPath { ops, points }))
}

#[puy_ext::pascal_module(unit = "Puy.Canvas.Browser.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;

    use super::{
        BrowserCanvases, CanvasFont, CanvasImage, CanvasLine, CanvasPath, CanvasSource,
        CanvasSurface,
    };
    use crate::memory;

    #[pascal_record(name = "TNativeTextSize")]
    pub struct TextSize {
        pub width: f64,
        pub ascent: f64,
        pub descent: f64,
    }

    /// The size of a canvas: in pixels, and the pixels of 1 of the coordinates.
    #[pascal_record(name = "TNativeCanvasSize")]
    pub struct Size {
        pub width: i32,
        pub height: i32,
        pub scale: f64,
    }

    /// Whether the page of the isolate's host gives canvases.
    #[pascal_function]
    pub fn has_canvases(ctx: &mut CallCtx<'_>) -> bool {
        ctx.host().extras.get::<BrowserCanvases>().is_some()
    }

    fn source<'a>(ctx: &'a mut CallCtx<'_>) -> Result<&'a mut dyn CanvasSource, PasError> {
        match ctx.host().extras.get_mut::<BrowserCanvases>() {
            Some(canvases) => Ok(canvases.0.as_mut()),
            None => Err(failed("the host has no canvases")),
        }
    }

    fn failed(reason: impl std::fmt::Display) -> PasError {
        PasError::new("EInvalidOperation", format!("TBrowserCanvas: {reason}"))
    }

    fn path<'a>(ops: &'a [u8], points: &'a [f64]) -> Result<Option<CanvasPath<'a>>, PasError> {
        super::path(ops, points).map_err(failed)
    }

    /// Waits until the page gives a canvas under `Name`; the other tasks go on.
    #[pascal_function(cancel = "drop", watch = false)]
    pub fn wait_for_canvas(
        ctx: &mut CallCtx<'_>,
        name: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let wait = source(ctx).map(|s| s.wait(name));
        async move { wait?.await.map_err(|e| failed(e.message)) }
    }

    /// The canvas the page gave under `Name`; nil when it gave none.
    #[pascal_function]
    pub fn open_canvas(ctx: &mut CallCtx<'_>, name: &str) -> Result<Option<Surface>, PasError> {
        let surface = source(ctx)?.open(name).map_err(failed)?;
        Ok(surface.map(Surface))
    }

    /// Pixels as the canvas draws them.
    #[pascal_class(name = "TNativeCanvasImage")]
    pub struct Image(Box<dyn CanvasImage>);

    #[pascal_methods]
    impl Image {
        #[pascal_constructor]
        pub fn new(
            ctx: &mut CallCtx<'_>,
            width: i32,
            height: i32,
            pixels: &[u8],
        ) -> Result<Self, PasError> {
            let size =
                |n: i32| u32::try_from(n).map_err(|_| failed("the size of an image is negative"));
            let (width, height) = (size(width)?, size(height)?);
            if pixels.len() as u64 != u64::from(width) * u64::from(height) * 4 {
                return Err(failed("not the pixels of the image"));
            }
            let image = source(ctx)?.image(width, height, pixels).map_err(failed)?;
            Ok(Image(image))
        }
    }

    #[pascal_class(name = "TNativeCanvas")]
    pub struct Surface(Box<dyn CanvasSurface>);

    #[pascal_methods]
    impl Surface {
        pub fn size(&self) -> Size {
            let size = self.0.size();
            // A canvas is at most 65535 pixels on a side in every browser
            let side = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
            Size {
                width: side(size.width),
                height: side(size.height),
                scale: size.scale,
            }
        }

        pub fn save(&mut self) {
            self.0.save();
        }

        pub fn restore(&mut self) {
            self.0.restore();
        }

        pub fn transform(&mut self, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) {
            self.0.transform([a, b, c, d, e, f]);
        }

        pub fn clip(&mut self, ops: &[u8], points: &[f64], even_odd: bool) -> Result<(), PasError> {
            if let Some(path) = path(ops, points)? {
                self.0.clip(path, even_odd);
            }
            Ok(())
        }

        /// `Rgba` is `$RRGGBBAA`.
        pub fn set_color(&mut self, rgba: u32, alpha: f64) {
            self.0.set_color(rgba, alpha);
        }

        pub fn set_gradient(
            &mut self,
            at: &[f64],
            offsets: &[f64],
            colors: &[u32],
            alpha: f64,
        ) -> Result<(), PasError> {
            if !matches!(at.len(), 4 | 6) || offsets.len() != colors.len() {
                return Err(failed("not the numbers of a gradient"));
            }
            self.0.set_gradient(at, offsets, colors, alpha);
            Ok(())
        }

        pub fn fill(&mut self, ops: &[u8], points: &[f64], even_odd: bool) -> Result<(), PasError> {
            if let Some(path) = path(ops, points)? {
                self.0.fill(path, even_odd);
            }
            Ok(())
        }

        /// `Cap` and `Join` are the numbers of a `TLineCap` and a `TLineJoin`.
        #[allow(clippy::too_many_arguments)]
        pub fn stroke(
            &mut self,
            ops: &[u8],
            points: &[f64],
            width: f64,
            cap: u8,
            join: u8,
            miter_limit: f64,
            dash: &[f64],
            dash_offset: f64,
        ) -> Result<(), PasError> {
            if let Some(path) = path(ops, points)? {
                let line = CanvasLine {
                    width,
                    cap,
                    join,
                    miter_limit,
                    dash,
                    dash_offset,
                };
                self.0.stroke(path, &line);
            }
            Ok(())
        }

        /// `Align` is the number of a `TTextAlign`.
        #[allow(clippy::too_many_arguments)]
        pub fn fill_text(
            &mut self,
            text: &str,
            x: f64,
            y: f64,
            align: u8,
            families: &str,
            size: f64,
            weight: u32,
            italic: bool,
        ) {
            let font = CanvasFont {
                families,
                size,
                weight,
                italic,
            };
            self.0.fill_text(text, x, y, align, &font);
        }

        /// The parts of the image and of the canvas, each X, Y, the width and the height.
        pub fn draw_image(
            &mut self,
            image: PasObj<Image>,
            at: &[f64],
            smooth: bool,
            alpha: f64,
        ) -> Result<(), PasError> {
            let at = at
                .try_into()
                .map_err(|_| failed("not the places of an image"))?;
            self.0.draw_image(image.borrow()?.0.id(), at, smooth, alpha);
            Ok(())
        }

        pub fn measure_text(
            &mut self,
            text: &str,
            families: &str,
            size: f64,
            weight: u32,
            italic: bool,
        ) -> Result<TextSize, PasError> {
            let font = CanvasFont {
                families,
                size,
                weight,
                italic,
            };
            let [width, ascent, descent] = self.0.measure_text(text, &font);
            self.check()?;
            Ok(TextSize {
                width,
                ascent,
                descent,
            })
        }

        /// The pixels of the canvas: R, G, B and A of each, row by row. `Width` and `Height` are
        /// those of `Size`.
        pub fn read(
            &mut self,
            ctx: &mut CallCtx<'_>,
            width: i32,
            height: i32,
        ) -> Result<Vec<u8>, PasError> {
            let size = self.0.size();
            if (i64::from(width), i64::from(height))
                != (i64::from(size.width), i64::from(size.height))
            {
                return Err(failed("not the size of the canvas"));
            }
            let bytes = i64::from(width) * i64::from(height) * 4;
            // An array of Pascal holds no more
            let count = i32::try_from(bytes).map_err(|_| memory::out_of_memory())?;
            memory::check(ctx, bytes)?;
            let mut out = memory::filled(count as usize, 0u8)?;
            if !out.is_empty() {
                self.0.read(size.width, size.height, &mut out);
            }
            self.check()?;
            Ok(out)
        }

        /// Raises what made a command before this fail.
        pub fn check(&mut self) -> Result<(), PasError> {
            match self.0.failure() {
                Some(reason) => Err(failed(reason)),
                None => Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::path;

    // A path whose commands need another number of coordinates never gets to the host, which would
    // read past the end of them.
    #[test]
    fn coordinates_must_be_those_of_the_commands() {
        for (idx, (ops, count, ok)) in [
            (&[0u8, 1, 2, 3, 4][..], 14, true),
            (&[], 0, true),
            (&[0, 1], 3, false),
            (&[0, 1], 5, false),
            (&[4], 2, false),
            (&[5], 0, false),
            (&[255], 0, false),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(path(ops, &vec![1.0; count]).is_ok(), ok, "{idx}");
        }
    }

    // One coordinate that is not finite leaves out the whole path.
    #[test]
    fn path_that_is_not_finite_is_left_out() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let points = [0.0, 0.0, 1.0, bad];
            let path = path(&[0, 1], &points).expect("the count is right");
            assert!(path.is_none(), "{bad}");
        }
    }
}
