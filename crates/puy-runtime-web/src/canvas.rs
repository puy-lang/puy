//! The section `canvas` (M7-94): the canvases of the page (`Puy.Canvas.Browser`;
//! `docs/design/canvas.md` 3.8, `docs/spec/web.md` 3.13).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `canvas` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! The page gives canvases by name (the option `canvases` of `start`, `run.canvases`). Each
//! command is an import of its own, which never throws: the glue keeps the text of the first
//! failure until `puy_canvas_failure` takes it.

use puy_host::HostFuture;
use puy_stdlib_ext::puy_canvas_browser::{
    BrowserCanvases, CanvasFont, CanvasImage, CanvasLine, CanvasPath, CanvasSize, CanvasSource,
    CanvasSurface,
};

use crate::imports;
use crate::value::JsValue;
use crate::wait;

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut puy_host::HostSet) {
    host.extras.insert(BrowserCanvases(Box::new(PageCanvases)));
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

// The results of `puy_canvas_open` that are not a canvas (`docs/spec/web.md` 3.13)
const OPEN_NONE: i32 = 0;
const OPEN_FAILED: i32 = -1;

/// Whose failure `puy_canvas_failure` takes when no canvas is open yet: that of the last
/// `puy_canvas_open` or `puy_canvas_image`.
const NO_CANVAS: u32 = 0;

/// The text of the failure the glue keeps for the canvas `handle`; empty for none.
fn take_failure(handle: u32) -> String {
    let mut buf = Vec::new();
    loop {
        // SAFETY: the glue writes at most `buf.len()` bytes at the pointer
        let len = unsafe { imports::puy_canvas_failure(handle, buf.as_mut_ptr(), buf.len()) };
        if len <= buf.len() {
            buf.truncate(len);
            return String::from_utf8_lossy(&buf).into_owned();
        }
        buf.resize(len, 0);
    }
}

/// The canvases of the page.
struct PageCanvases;

// SAFETY of the imports below: the glue reads and writes the lengths given, during the call, and
// as many coordinates of a path as it says

impl CanvasSource for PageCanvases {
    fn open(&mut self, name: &str) -> Result<Option<Box<dyn CanvasSurface>>, String> {
        match unsafe { imports::puy_canvas_open(name.as_ptr(), name.len()) } {
            OPEN_NONE => Ok(None),
            OPEN_FAILED => Err(take_failure(NO_CANVAS)),
            handle => Ok(Some(Box::new(PageCanvas(JsValue::from_handle(
                handle.cast_unsigned(),
            ))))),
        }
    }

    fn wait(&mut self, name: &str) -> HostFuture<()> {
        let op = wait::begin();
        unsafe { imports::puy_canvas_wait(op.id(), name.as_ptr(), name.len()) };
        Box::pin(async move {
            op.await;
            Ok(())
        })
    }

    fn image(
        &mut self,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Result<Box<dyn CanvasImage>, String> {
        assert_eq!(
            pixels.len() as u64,
            u64::from(width) * u64::from(height) * 4,
            "the unit checked the pixels"
        );
        match unsafe { imports::puy_canvas_image(width, height, pixels.as_ptr()) } {
            0 => Err(take_failure(NO_CANVAS)),
            handle => Ok(Box::new(PageImage(JsValue::from_handle(handle)))),
        }
    }
}

/// Pixels in a canvas of the glue's.
struct PageImage(JsValue);

impl CanvasImage for PageImage {
    fn id(&self) -> u32 {
        self.0.handle()
    }
}

/// An open canvas of the page.
struct PageCanvas(JsValue);

impl Drop for PageCanvas {
    fn drop(&mut self) {
        // Before the number is released
        unsafe { imports::puy_canvas_close(self.0.handle()) }
    }
}

impl CanvasSurface for PageCanvas {
    fn size(&self) -> CanvasSize {
        let mut out = [0.0; 3];
        unsafe { imports::puy_canvas_size(self.0.handle(), out.as_mut_ptr()) };
        let [width, height, scale] = out;
        CanvasSize {
            width: width as u32,
            height: height as u32,
            scale,
        }
    }

    fn save(&mut self) {
        unsafe { imports::puy_canvas_save(self.0.handle()) }
    }

    fn restore(&mut self) {
        unsafe { imports::puy_canvas_restore(self.0.handle()) }
    }

    fn transform(&mut self, [a, b, c, d, e, f]: [f64; 6]) {
        unsafe { imports::puy_canvas_transform(self.0.handle(), a, b, c, d, e, f) }
    }

    fn clip(&mut self, path: CanvasPath<'_>, even_odd: bool) {
        unsafe {
            imports::puy_canvas_clip(
                self.0.handle(),
                path.ops.as_ptr(),
                path.ops.len(),
                path.points.as_ptr(),
                path.points.len(),
                u32::from(even_odd),
            )
        }
    }

    fn set_color(&mut self, rgba: u32, alpha: f64) {
        unsafe { imports::puy_canvas_color(self.0.handle(), rgba, alpha) }
    }

    fn set_gradient(&mut self, at: &[f64], offsets: &[f64], colors: &[u32], alpha: f64) {
        assert_eq!(offsets.len(), colors.len(), "the unit checked the colors");
        unsafe {
            imports::puy_canvas_gradient(
                self.0.handle(),
                at.as_ptr(),
                at.len(),
                offsets.as_ptr(),
                colors.as_ptr(),
                colors.len(),
                alpha,
            )
        }
    }

    fn fill(&mut self, path: CanvasPath<'_>, even_odd: bool) {
        unsafe {
            imports::puy_canvas_fill(
                self.0.handle(),
                path.ops.as_ptr(),
                path.ops.len(),
                path.points.as_ptr(),
                path.points.len(),
                u32::from(even_odd),
            )
        }
    }

    fn stroke(&mut self, path: CanvasPath<'_>, line: &CanvasLine<'_>) {
        unsafe {
            imports::puy_canvas_stroke(
                self.0.handle(),
                path.ops.as_ptr(),
                path.ops.len(),
                path.points.as_ptr(),
                path.points.len(),
                line.width,
                u32::from(line.cap),
                u32::from(line.join),
                line.miter_limit,
                line.dash.as_ptr(),
                line.dash.len(),
                line.dash_offset,
            )
        }
    }

    fn fill_text(&mut self, text: &str, x: f64, y: f64, align: u8, font: &CanvasFont<'_>) {
        unsafe {
            imports::puy_canvas_text(
                self.0.handle(),
                text.as_ptr(),
                text.len(),
                x,
                y,
                u32::from(align),
                font.families.as_ptr(),
                font.families.len(),
                font.size,
                font.weight,
                u32::from(font.italic),
            )
        }
    }

    fn draw_image(&mut self, image: u32, at: &[f64; 8], smooth: bool, alpha: f64) {
        unsafe {
            imports::puy_canvas_draw(
                self.0.handle(),
                image,
                at.as_ptr(),
                u32::from(smooth),
                alpha,
            )
        }
    }

    fn measure_text(&mut self, text: &str, font: &CanvasFont<'_>) -> [f64; 3] {
        let mut out = [0.0; 3];
        unsafe {
            imports::puy_canvas_measure(
                self.0.handle(),
                text.as_ptr(),
                text.len(),
                font.families.as_ptr(),
                font.families.len(),
                font.size,
                font.weight,
                u32::from(font.italic),
                out.as_mut_ptr(),
            )
        };
        out
    }

    fn read(&mut self, width: u32, height: u32, out: &mut [u8]) {
        unsafe {
            imports::puy_canvas_read(self.0.handle(), width, height, out.as_mut_ptr(), out.len())
        }
    }

    fn failure(&mut self) -> Option<String> {
        Some(take_failure(self.0.handle())).filter(|text| !text.is_empty())
    }
}
