//! The memory that `to_html` takes stays proportional to the input with a small constant on
//! inputs made of many small inlines (docs/design/apps.md 3.6): brackets and delimiters
//! that match nothing must not cost a node and an allocation each.
//!
//! A counting allocator records the peak of the bytes allocated by the thread that runs the
//! conversion, so tests running in parallel on other threads do not disturb it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use puy_markdown::{Options, to_html};

struct Counting;

thread_local! {
    static CURRENT: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

fn add(size: usize) {
    // `try_with` fails only while the thread is being torn down.
    let _ = CURRENT.try_with(|current| {
        let now = current.get() + size;
        current.set(now);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
    });
}

fn sub(size: usize) {
    let _ = CURRENT.try_with(|current| current.set(current.get().saturating_sub(size)));
}

// SAFETY: every call is passed to the system allocator unchanged; only sizes are counted.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        // SAFETY: the caller's contract is the same as `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        sub(layout.size());
        // SAFETY: the caller's contract is the same as `System`'s.
        unsafe { System.dealloc(ptr, layout) }
    }

    // Counted as a change of size in place, as a large block grows without a copy (the
    // pages of the old block are remapped).
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        sub(layout.size());
        add(new_size);
        // SAFETY: the caller's contract is the same as `System`'s.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The peak of the bytes allocated while `source` is converted, beyond what was allocated
/// before.
fn peak_bytes(source: &str) -> usize {
    let base = CURRENT.with(Cell::get);
    PEAK.with(|peak| peak.set(base));
    let html = to_html(source, &Options::default());
    let peak = PEAK.with(Cell::get) - base;
    drop(html);
    peak
}

// Shapes that took 70 to 240 allocated bytes a byte of input when every bracket and
// delimiter was a node of its own with its own text take a few tens (the capacity that a
// growing array has not used yet is counted too).
#[test]
fn pathological_inputs_take_memory_in_proportion() {
    let n = 100_000;
    let shapes = [
        (
            "nested brackets",
            format!("{}a{}", "[".repeat(n), "]".repeat(n)),
        ),
        ("alternating delimiters", "*a_".repeat(n)),
        ("unclosed emphasis", "*a ".repeat(n)),
        (
            "links in links",
            format!("{}a{}", "[".repeat(n), "](b)".repeat(n)),
        ),
        ("unclosed comments", format!("a{}", "<!--".repeat(n))),
        ("unclosed strikethrough", "~a ~~a ".repeat(n)),
        ("www without domains", "_www.".repeat(n)),
    ];
    for (name, source) in &shapes {
        let per_byte = peak_bytes(source) as f64 / source.len() as f64;
        assert!(
            per_byte < 96.0,
            "{name}: {per_byte:.1} bytes a byte of input"
        );
    }
}

// Emphasis nested far beyond the limit is written back as text before it becomes nodes:
// `*` × n, `a`, `*` × n took about 120 allocated bytes a byte of input when every level
// beyond the limit was a node with two text nodes around it, and takes about 13 now.
#[test]
fn emphasis_beyond_the_nesting_limit_takes_little_memory() {
    let n = 100_000;
    let shapes = [
        ("asterisks", format!("{}a{}", "*".repeat(n), "*".repeat(n))),
        (
            "underscores",
            format!("{}a{}", "_".repeat(n), "_".repeat(n)),
        ),
    ];
    for (name, source) in &shapes {
        let per_byte = peak_bytes(source) as f64 / source.len() as f64;
        assert!(
            per_byte < 24.0,
            "{name}: {per_byte:.1} bytes a byte of input"
        );
    }
}

// Images nested far beyond the limit are written back as text before they become nodes too:
// `![` × n, `a`, `](b)` × n took about 91 allocated bytes a byte of input, and takes about
// 50 now (each image still keeps its URL and markers from parsing).
#[test]
fn images_beyond_the_nesting_limit_take_less_memory() {
    let n = 100_000;
    let source = format!("{}a{}", "![".repeat(n), "](b)".repeat(n));
    let per_byte = peak_bytes(&source) as f64 / source.len() as f64;
    assert!(per_byte < 64.0, "{per_byte:.1} bytes a byte of input");
}
