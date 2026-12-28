//! Resizing (`docs/spec/stdlib/Puy.Imaging/Resize.md`): the rows and the columns one after the
//! other, with weights in fixed point.
//!
//! The weights are the only thing computed with fractions. They use nothing but the basic
//! operations and `libm`, whose results are the same on every target.

use crate::memory::{filled, reserve};
use puy_ext::prelude::PasError;

/// The bytes of a pixel: R, G, B, A.
const PIXEL: usize = 4;

/// `TResampling`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Nearest,
    /// A triangle.
    Linear,
    /// The sinc function windowed to three lobes on each side.
    Lanczos3,
}

impl Filter {
    pub fn from_ordinal(ordinal: u8) -> Result<Filter, PasError> {
        match ordinal {
            0 => Ok(Filter::Nearest),
            1 => Ok(Filter::Linear),
            2 => Ok(Filter::Lanczos3),
            _ => Err(PasError::argument("invalid resampling")),
        }
    }

    /// How far the filter reaches to each side, in pixels of the smaller image.
    fn radius(self) -> usize {
        match self {
            Filter::Nearest | Filter::Linear => 1,
            Filter::Lanczos3 => 3,
        }
    }

    /// The height of the filter at the distance `x` from its center.
    fn at(self, x: f64) -> f64 {
        match self {
            Filter::Nearest | Filter::Linear => (1.0 - x.abs()).max(0.0),
            Filter::Lanczos3 if x == 0.0 => 1.0,
            Filter::Lanczos3 if x.abs() >= 3.0 => 0.0,
            Filter::Lanczos3 => {
                let angle = std::f64::consts::PI * x;
                3.0 * libm::sin(angle) * libm::sin(angle / 3.0) / (angle * angle)
            }
        }
    }
}

/// The number of pixels along a side of the image, before and after; neither is 0.
#[derive(Clone, Copy)]
pub struct Side {
    old: usize,
    new: usize,
}

impl Side {
    pub fn new(old: i32, new: i32) -> Result<Side, PasError> {
        match (usize::try_from(old), usize::try_from(new)) {
            (Ok(old @ 1..), Ok(new @ 1..)) => Ok(Side { old, new }),
            _ => Err(invalid()),
        }
    }

    /// The old pixel under the center of the new pixel `index`.
    fn nearest(self, index: usize) -> usize {
        // Below 2^63, also where `usize` has 32 bits
        ((2 * index as u64 + 1) * self.old as u64 / (2 * self.new as u64)) as usize
    }

    /// No new pixel is made of more old ones than this.
    fn longest_span(self, filter: Filter) -> usize {
        // When reducing, the filter is widened so that every old pixel counts
        let reach = 2 * filter.radius() as u64;
        let widened = (reach * self.old as u64).div_ceil(self.new as u64).max(reach);
        // One more for the two ends, and one for the rounding of the center
        (widened + 2).min(self.old as u64) as usize
    }
}

fn invalid() -> PasError {
    PasError::argument("invalid pixels")
}

// ---- Weights ----

const WEIGHT_BITS: u32 = 14;
const ONE: i32 = 1 << WEIGHT_BITS;

/// The old pixels that a new one is made of.
struct Span {
    /// The first of them.
    start: usize,
    /// Where their weights begin and end in [`Weights::values`].
    first: usize,
    end: usize,
}

/// What every new pixel along a side is made of.
struct Weights {
    spans: Vec<Span>,
    /// The weights of a span add up to [`ONE`].
    values: Vec<i32>,
}

impl Weights {
    fn new(side: Side, filter: Filter) -> Result<Weights, PasError> {
        let longest = side.longest_span(filter);
        let mut spans = reserve(side.new)?;
        let count = side.new.saturating_mul(longest);
        let mut values = reserve(count)?;
        let mut heights = reserve(longest)?;

        let ratio = side.old as f64 / side.new as f64;
        let scale = ratio.max(1.0);
        let radius = scale * filter.radius() as f64;
        for index in 0..side.new {
            // The old pixel `n` has its center at n + 0.5
            let center = (index as f64 + 0.5) * ratio;
            let start = (center - radius - 0.5).ceil().max(0.0) as usize;
            let end = ((center + radius - 0.5).floor() as usize + 1).min(side.old);
            heights.clear();
            heights.extend(
                (start..end).map(|old| filter.at((old as f64 + 0.5 - center) / scale)),
            );
            let total: f64 = heights.iter().sum();

            // Rounding the running sums instead of the weights keeps the total at one, so that a
            // plain area keeps its color. It also gives every old pixel its share where there
            // are more of them than steps of a weight.
            let first = values.len();
            let (mut sum, mut before) = (0.0, 0);
            for height in &heights {
                sum += height;
                let rounded = (sum / total * f64::from(ONE)).round() as i32;
                values.push(rounded - before);
                before = rounded;
            }
            spans.push(Span { start, first, end: values.len() });
        }
        Ok(Weights { spans, values })
    }

    /// The most bytes that [`Weights::new`] holds.
    fn memory(side: Side, filter: Filter) -> u64 {
        let longest = side.longest_span(filter) as u64;
        side.new as u64 * (size_of::<Span>() as u64 + longest * size_of::<i32>() as u64)
            + longest * size_of::<f64>() as u64
    }

    fn of(&self, span: &Span) -> &[i32] {
        &self.values[span.first..span.end]
    }
}

// ---- Pixels ----

/// A pixel between the steps: the colors times alpha, and alpha times 255. This is exact, so
/// that a faint pixel keeps its color, and a transparent one adds nothing to its neighbors.
type Weighted = [u16; PIXEL];
/// The sums of weighted pixels times weights. The positive weights of a span add up to less
/// than twice [`ONE`], and so do the negative ones: 32 bits are enough.
type Sums = [i32; PIXEL];

/// The largest value in a [`Weighted`].
const FULL: u16 = 255 * 255;

fn load(pixels: &[u8], out: &mut [Weighted]) {
    for (pixel, out) in pixels.as_chunks::<PIXEL>().0.iter().zip(out) {
        let [r, g, b, a] = pixel.map(u16::from);
        *out = [r * a, g * a, b * a, 255 * a];
    }
}

/// Appends the pixels of a finished row.
fn store(row: &[Weighted], out: &mut Vec<u8>) {
    out.extend(row.iter().flat_map(|pixel| {
        let [r, g, b, full_alpha] = pixel.map(u32::from);
        let alpha = (full_alpha + 127) / 255;
        if full_alpha == u32::from(FULL) {
            [r, g, b, full_alpha].map(|value| ((value + 127) / 255) as u8)
        } else if alpha == 0 {
            [0; PIXEL]
        } else {
            // Lanczos may leave a color above its alpha
            let color = |value: u32| ((value * 255 + full_alpha / 2) / full_alpha).min(255) as u8;
            [color(r), color(g), color(b), alpha as u8]
        }
    }));
}

fn add(sums: &mut Sums, pixel: &Weighted, weight: i32) {
    for (sum, &value) in sums.iter_mut().zip(pixel) {
        *sum += i32::from(value) * weight;
    }
}

fn round(sums: &Sums) -> Weighted {
    let full = i32::from(FULL);
    // Lanczos may go below 0 and above the largest value
    let rounded = sums.map(|sum| (sum + ONE / 2) >> WEIGHT_BITS);
    let alpha = rounded[3];
    if alpha <= full {
        // A color may stay above its alpha here, also where nothing of the alpha is left. Such
        // an excess beside an edge is balanced by the weights of the next step; cutting it off
        // takes the result further from the exact one. `store` cuts what is left at the end.
        return rounded.map(|value| value.clamp(0, full) as u16);
    }
    // The colors go down with the alpha, as cutting only the alpha would make them brighter
    let scaled = |value: i32| {
        let value = i64::from(value) * i64::from(full) / i64::from(alpha);
        value.clamp(0, i64::from(full)) as u16
    };
    [scaled(rounded[0]), scaled(rounded[1]), scaled(rounded[2]), FULL]
}

/// Changes the width of a row.
fn resize_row(row: &[Weighted], columns: &Weights, out: &mut [Weighted]) {
    for (span, out) in columns.spans.iter().zip(out) {
        let mut sums = [0; PIXEL];
        for (pixel, &weight) in row[span.start..].iter().zip(columns.of(span)) {
            add(&mut sums, pixel, weight);
        }
        *out = round(&sums);
    }
}

fn add_row(sums: &mut [Sums], row: &[Weighted], weight: i32) {
    for (sums, pixel) in sums.iter_mut().zip(row) {
        add(sums, pixel, weight);
    }
}

fn round_row(sums: &[Sums], out: &mut [Weighted]) {
    for (sums, out) in sums.iter().zip(out) {
        *out = round(sums);
    }
}

// ---- Images ----

/// Whether to change the width first. The order that makes fewer pixels in between is faster.
fn width_first(columns: Side, rows: Side) -> bool {
    columns.new as u64 * rows.old as u64 <= columns.old as u64 * rows.new as u64
}

/// The most bytes that [`resize`] holds at one time.
pub fn memory(columns: Side, rows: Side, filter: Filter) -> i64 {
    let pixels = columns.new as u64 * rows.new as u64 * PIXEL as u64;
    let work = if filter == Filter::Nearest {
        (columns.new * size_of::<usize>()) as u64
    } else {
        let weighted = size_of::<Weighted>() as u64;
        let sums = size_of::<Sums>() as u64;
        let (old, new) = (columns.old as u64, columns.new as u64);
        let buffers = if width_first(columns, rows) {
            let kept = rows.longest_span(filter) as u64;
            new * (kept * weighted + sums + weighted) + old * weighted
        } else {
            old * (2 * weighted + sums) + new * weighted
        };
        Weights::memory(columns, filter) + Weights::memory(rows, filter) + buffers
    };
    i64::try_from(pixels + work).unwrap_or(i64::MAX)
}

/// `pixels`, rows of `width` pixels, as an image of `new_width` by `new_height`.
pub fn resize(
    pixels: &[u8],
    width: i32,
    new_width: i32,
    new_height: i32,
    filter: Filter,
) -> Result<Vec<u8>, PasError> {
    let columns = Side::new(width, new_width)?;
    let row_bytes = columns.old.checked_mul(PIXEL).ok_or_else(invalid)?;
    if !pixels.len().is_multiple_of(row_bytes) {
        return Err(invalid());
    }
    let height = i32::try_from(pixels.len() / row_bytes).map_err(|_| invalid())?;
    let rows = Side::new(height, new_height)?;
    let size = columns.new.saturating_mul(rows.new).saturating_mul(PIXEL);
    let out = reserve(size)?;
    if filter == Filter::Nearest {
        pick(pixels, columns, rows, out)
    } else if width_first(columns, rows) {
        resize_width_first(pixels, columns, rows, filter, out)
    } else {
        resize_height_first(pixels, columns, rows, filter, out)
    }
}

/// Takes the nearest pixels as they are.
fn pick(
    pixels: &[u8],
    columns: Side,
    rows: Side,
    mut out: Vec<u8>,
) -> Result<Vec<u8>, PasError> {
    let mut picked = reserve(columns.new)?;
    picked.extend((0..columns.new).map(|x| columns.nearest(x)));
    let pixels = pixels.as_chunks::<PIXEL>().0;
    for y in 0..rows.new {
        let row = &pixels[rows.nearest(y) * columns.old..][..columns.old];
        out.extend(picked.iter().flat_map(|&x| row[x]));
    }
    Ok(out)
}

fn resize_width_first(
    pixels: &[u8],
    columns: Side,
    rows: Side,
    filter: Filter,
    mut out: Vec<u8>,
) -> Result<Vec<u8>, PasError> {
    let column_weights = Weights::new(columns, filter)?;
    let row_weights = Weights::new(rows, filter)?;
    // The rows with the new width, only as many as one new row is made of: the old row `y` is
    // at `y % kept`
    let kept = rows.longest_span(filter);
    let count = kept.saturating_mul(columns.new);
    let mut resized = filled(count, [0; PIXEL])?;
    let place = |y: usize| y % kept * columns.new..(y % kept + 1) * columns.new;
    let mut loaded = filled(columns.old, [0; PIXEL])?;
    let mut sums = filled(columns.new, [0; PIXEL])?;
    let mut finished = filled(columns.new, [0; PIXEL])?;

    let mut old_rows = pixels.chunks_exact(columns.old * PIXEL).enumerate();
    let mut ready = 0;
    for span in &row_weights.spans {
        let weights = row_weights.of(span);
        for (y, row) in old_rows.by_ref().take((span.start + weights.len()).saturating_sub(ready))
        {
            load(row, &mut loaded);
            resize_row(&loaded, &column_weights, &mut resized[place(y)]);
            ready = y + 1;
        }
        sums.fill([0; PIXEL]);
        for (y, &weight) in (span.start..).zip(weights) {
            add_row(&mut sums, &resized[place(y)], weight);
        }
        round_row(&sums, &mut finished);
        store(&finished, &mut out);
    }
    Ok(out)
}

fn resize_height_first(
    pixels: &[u8],
    columns: Side,
    rows: Side,
    filter: Filter,
    mut out: Vec<u8>,
) -> Result<Vec<u8>, PasError> {
    let column_weights = Weights::new(columns, filter)?;
    let row_weights = Weights::new(rows, filter)?;
    let mut loaded = filled(columns.old, [0; PIXEL])?;
    let mut sums = filled(columns.old, [0; PIXEL])?;
    let mut mixed = filled(columns.old, [0; PIXEL])?;
    let mut finished = filled(columns.new, [0; PIXEL])?;

    let row_bytes = columns.old * PIXEL;
    for span in &row_weights.spans {
        sums.fill([0; PIXEL]);
        let old_rows = pixels[span.start * row_bytes..].chunks_exact(row_bytes);
        for (row, &weight) in old_rows.zip(row_weights.of(span)) {
            load(row, &mut loaded);
            add_row(&mut sums, &loaded, weight);
        }
        round_row(&sums, &mut mixed);
        resize_row(&mixed, &column_weights, &mut finished);
        store(&finished, &mut out);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEIGHING: [Filter; 2] = [Filter::Linear, Filter::Lanczos3];

    // The weights add up to one, the spans stay within the image and the bound that the buffers
    // are sized by, and the sums cannot leave 32 bits, whatever the two sizes are.
    #[test]
    fn weights_stay_within_their_bounds() {
        let sizes = [1, 2, 3, 4, 5, 6, 7, 8, 10, 13, 64, 99, 100, 101, 1000, 1009, 40_000];
        for filter in WEIGHING {
            for old in sizes {
                for new in sizes {
                    let name = format!("{filter:?} {old} to {new}");
                    let side = Side { old, new };
                    let weights = Weights::new(side, filter).expect("weights");
                    let mut last_end = 0;
                    for span in &weights.spans {
                        let values = weights.of(span);
                        assert!(!values.is_empty(), "{name}");
                        assert!(values.len() <= side.longest_span(filter), "{name}");
                        let end = span.start + values.len();
                        assert!(last_end <= end && end <= old, "{name}");
                        last_end = end;
                        assert_eq!(values.iter().sum::<i32>(), 16_384, "{name}");
                        let positive: i32 = values.iter().filter(|&&value| value > 0).sum();
                        assert!(positive < 2 * 16_384, "{name}: {positive}");
                    }
                }
            }
        }
    }

    // Many more pixels than a weight has steps: every one still has its share.
    #[test]
    fn extreme_reduction_is_an_average() {
        let mut pixels = [0, 0, 0, 255].repeat(20_000);
        pixels.extend([200, 200, 200, 255].repeat(20_000));
        for filter in WEIGHING {
            let resized = resize(&pixels, 40_000, 1, 1, filter).expect("resize");
            assert_eq!(resized, [100, 100, 100, 255], "{filter:?}");
        }
    }

    // A long side becoming the other one: with the wrong order, or with all rows kept, there
    // would be gigabytes between the two steps.
    #[test]
    fn swapped_long_sides_need_little_memory() {
        let pixels = [9, 8, 7, 255].repeat(32_768);
        let (columns, rows) = (Side { old: 1, new: 32_768 }, Side { old: 32_768, new: 1 });
        for filter in WEIGHING {
            assert!(memory(columns, rows, filter) < 4_000_000, "{filter:?}");
            assert!(memory(rows, columns, filter) < 4_000_000, "{filter:?}");
            let wide = resize(&pixels, 1, 32_768, 1, filter).expect("wide");
            assert!(wide == pixels, "{filter:?}");
            let tall = resize(&pixels, 32_768, 1, 32_768, filter).expect("tall");
            assert!(tall == pixels, "{filter:?}");
        }
    }

    // Every buffer of each of the three ways counts: one that is left out may end the process
    // instead of raising `EOutOfMemory`. The sizes of a span and of a place are those of 64 bits.
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn memory_covers_every_buffer() {
        let same = Side { old: 800, new: 800 };
        let half = Side { old: 800, new: 400 };
        // The place of every column beside the pixels
        assert_eq!(memory(half, half, Filter::Nearest), 640_000 + 400 * 8);
        // For each side 400 spans of up to 6 weights and the 6 heights; then 6 rows with the
        // new width, the sums and a finished row, and an old row
        let weights = 400 * (24 + 6 * 4) + 6 * 8;
        let rows = 400 * (6 * 8 + 16 + 8) + 800 * 8;
        assert_eq!(memory(half, half, Filter::Linear), 640_000 + 2 * weights + rows);
        // 800 spans of up to 4 weights for the columns; then two old rows, the sums, and a
        // finished row
        let columns = 800 * (24 + 4 * 4) + 4 * 8;
        let rows = 800 * (2 * 8 + 16) + 800 * 8;
        assert_eq!(memory(same, half, Filter::Linear), 1_280_000 + columns + weights + rows);
    }

    // Pixels that do not match the width are refused, not indexed with.
    #[test]
    fn mismatched_pixels_are_refused() {
        for (length, width) in [(0, 1), (12, 2), (7, 1), (8, 0), (8, -1)] {
            let result = resize(&vec![0; length], width, 1, 1, Filter::Linear);
            assert!(result.is_err(), "{length} bytes, width {width}");
        }
    }
}
