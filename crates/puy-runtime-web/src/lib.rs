//! Browser runtime (`wasm32-unknown-unknown` + `wasm-bindgen`; §14.1).
//!
//! For the Playground. Asynchronous host APIs are handled by suspending and resuming the stackless
//! VM.
//!
//! The `counting-allocator` feature supplies the global allocator for the standalone Wasm build.
//! Disable default features when linking this runtime into a Wasm application with its own
//! global allocator. The application can supply its own `HostSet::memory` in that case.

mod host;

pub use host::{BrowserOs, host_set};

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    feature = "counting-allocator"
))]
#[global_allocator]
static ALLOC: puy_host::alloc::CountingAlloc = puy_host::alloc::CountingAlloc;

/// After `run` returned `Waiting`, how many milliseconds the page waits with `setTimeout` before
/// running the isolate again (`docs/spec/tasks.md` 12.2): until the isolate's next timer, rounded
/// up so that the timer is due by then. `None`: no timer; the notifier registered on
/// `Isolate::wake_queue` schedules the next run when a task is woken.
pub fn next_run_delay(iso: &mut puy_core::vm::Isolate) -> Option<u32> {
    iso.until_next_timer().map(delay_millis)
}

/// Nanoseconds as the milliseconds of `setTimeout`, rounded up (at most `u32::MAX`).
fn delay_millis(nanos: u64) -> u32 {
    u32::try_from(nanos.div_ceil(1_000_000)).unwrap_or(u32::MAX)
}

/// The extensions of the runtime (`docs/design/extensions.md` 3.12): the standard library's, the
/// same as on the other targets.
pub fn extensions() -> puy_core::ext::ExtensionSet {
    puy_stdlib_ext::extensions()
}

#[cfg(test)]
mod tests {
    use super::*;

    // The delay of `setTimeout` is rounded up to whole milliseconds, so that the timer is due when
    // the isolate runs again; a delay past the range of the timeout is cut to its end.
    #[test]
    fn delay_rounds_up_to_milliseconds() {
        for (idx, (nanos, ms)) in [
            (0, 0),
            (1, 1),
            (999_999, 1),
            (1_000_000, 1),
            (1_000_001, 2),
            (u64::MAX, u32::MAX),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(delay_millis(nanos), ms, "{idx}");
        }
    }
}
