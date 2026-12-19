//! The memory of the browser runtime (requirements §5.12, `docs/design/wasm.md` 4.10,
//! `docs/spec/web.md` 5): the process-wide accounting of `puy-host` ([`CountingAlloc`]) and the
//! limit the glue passes (`memoryLimit`), judged in two steps.
//!
//! - An allocation under the mark of `puy_host::alloc::fallible` (the buffers of Pascal values)
//!   is refused when the usage would pass the limit less the reserve: the VM raises
//!   `EOutOfMemory`.
//! - Any other allocation (inside Rust) is refused when the usage would pass the limit, and a
//!   refusal outside the mark, by the limit or by the linear memory that cannot grow, is the fatal
//!   error F0003: its text goes to the glue (`puy_fatal`) and the runtime traps.
//!
//! [`CountingAlloc`]: puy_host::alloc::CountingAlloc

use std::sync::atomic::{AtomicUsize, Ordering};

use puy_host::MemoryStats;

/// The limit of the process in bytes; `usize::MAX` for none (the default).
static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The reserve below the limit kept for the allocations inside Rust (requirements §5.12): an
/// eighth of the limit.
pub fn reserve_of(limit: usize) -> usize {
    limit / 8
}

/// Sets the limit of the process (`None`: no limit).
pub fn set_limit(limit: Option<usize>) {
    LIMIT.store(limit.unwrap_or(usize::MAX), Ordering::Relaxed);
}

fn limit() -> Option<usize> {
    match LIMIT.load(Ordering::Relaxed) {
        usize::MAX => None,
        n => Some(n),
    }
}

/// Whether `more` bytes may be allocated when the process uses `used`: up to the limit inside
/// Rust, up to the limit less the reserve under the mark (`fallible`).
pub fn fits(used: usize, more: usize, fallible: bool, limit: Option<usize>) -> bool {
    let Some(limit) = limit else {
        return true;
    };
    let room = if fallible {
        limit - reserve_of(limit)
    } else {
        limit
    };
    used.checked_add(more).is_some_and(|total| total <= room)
}

/// The process's memory as `TMemory` reads it: the usage of [`CountingAlloc`] and the limit of
/// the glue. The program cannot change the limit (`TMemory.SetLimit` is refused, as on the other
/// targets; `docs/spec/stdlib/Puy.Runtime/README.md` 1.1).
///
/// [`CountingAlloc`]: puy_host::alloc::CountingAlloc
pub struct WebMemory;

impl MemoryStats for WebMemory {
    fn current(&self) -> Option<usize> {
        puy_host::alloc::ProcessMemory.current()
    }

    fn peak(&self) -> Option<usize> {
        puy_host::alloc::ProcessMemory.peak()
    }

    fn limit(&self) -> Option<usize> {
        limit()
    }

    fn reserve(&self) -> Option<usize> {
        limit().map(reserve_of)
    }
}

/// The global allocator of the runtime's own build (the feature `counting-allocator`):
/// [`CountingAlloc`] with the limit and the failure path above.
///
/// [`CountingAlloc`]: puy_host::alloc::CountingAlloc
#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    feature = "counting-allocator"
))]
pub struct WebAlloc;

// SAFETY: delegates to `CountingAlloc`, which delegates to the system allocator; a refusal by the
// limit returns null like the system's, and leaves the usage as it was.
#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    feature = "counting-allocator"
))]
unsafe impl std::alloc::GlobalAlloc for WebAlloc {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let fallible = puy_host::alloc::in_fallible();
        let used = puy_host::alloc::ProcessMemory.current().unwrap_or(0);
        let p = if fits(used, layout.size(), fallible, limit()) {
            unsafe { puy_host::alloc::CountingAlloc.alloc(layout) }
        } else {
            std::ptr::null_mut()
        };
        if p.is_null() && !fallible {
            out_of_memory(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { puy_host::alloc::CountingAlloc.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        let fallible = puy_host::alloc::in_fallible();
        let used = puy_host::alloc::ProcessMemory.current().unwrap_or(0);
        let more = new_size.saturating_sub(layout.size());
        let p = if fits(used, more, fallible, limit()) {
            unsafe { puy_host::alloc::CountingAlloc.realloc(ptr, layout, new_size) }
        } else {
            std::ptr::null_mut()
        };
        if p.is_null() && !fallible {
            out_of_memory(new_size);
        }
        p
    }
}

/// F0003 for an allocation inside Rust that was refused: the text, made on the stack, goes to
/// the glue, then the runtime traps (`docs/design/wasm.md` 4.10). The browser runtime has no
/// compiler, so the message is always the one of a running program.
#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    feature = "counting-allocator"
))]
fn out_of_memory(size: usize) -> ! {
    let text = puy_core::diagnostics::fatal::out_of_memory(size, true, false);
    let bytes = text.as_bytes();
    // SAFETY: the glue reads `len` bytes at the pointer during the call
    unsafe { crate::imports::puy_fatal(bytes.as_ptr(), bytes.len()) };
    core::arch::wasm32::unreachable()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Without a limit everything fits; with one, the allocations inside Rust may reach the limit
    // and those of Pascal values the limit less the reserve (an eighth), not a byte more.
    #[test]
    fn two_steps_of_the_limit() {
        for (idx, (used, more, fallible, limit, fits_)) in [
            (0, usize::MAX, false, None, true),
            (900, 100, false, Some(1000), true),
            (900, 101, false, Some(1000), false),
            (800, 75, true, Some(1000), true),
            (800, 76, true, Some(1000), false),
            (usize::MAX, 1, false, Some(usize::MAX - 1), false),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(fits(used, more, fallible, limit), fits_, "{idx}");
        }
    }
}
