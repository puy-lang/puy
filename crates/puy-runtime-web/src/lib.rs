//! Browser runtime (`wasm32-unknown-unknown`; requirements §3, §14.1, `docs/design/wasm.md` 4,
//! `docs/spec/web.md`).
//!
//! The runtime talks to JavaScript through a small glue of its own (`js/puy.js`, an ES module;
//! not `wasm-bindgen`): the imports of the module `puy` ([`imports`]) and the exports of `entry`
//! (`puy_start`, `puy_run`, `puy_complete`, …). Only integers, floating-point numbers and bytes of
//! the linear memory cross; a value of JavaScript stays in the glue's table ([`value`]).
//! Asynchronous host calls wait for a `Promise` of the glue as an operation ([`wait`]), and the
//! glue drives the loop of the stackless VM, yielding to the page between budgets.
//!
//! The runtime and the glue are split into sections, one per feature (`fetch`, `websocket`,
//! `call`, `sqlite`, `serve`, `sockets`, `clock`, `stdin`, `signals`, `process`, `listeners`,
//! `pipes`, `canvas`; `docs/spec/web.md` 2), so that the items of the features each touch their own section.
//!
//! The `counting-allocator` feature supplies the global allocator for the standalone Wasm build,
//! with the process's memory limit the glue passes and the fatal error F0003 ([`alloc`]).
//! Disable default features when linking this runtime into a Wasm application with its own
//! global allocator. The application can supply its own `HostSet::memory` in that case.

pub mod alloc;
pub mod config;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod entry;
mod host;
pub mod imports;
pub mod memfs;
pub mod value;
pub mod wait;

// The sections of the features (`docs/spec/web.md` 2)
mod call;
mod canvas;
mod clock;
mod fetch;
mod listeners;
mod pipes;
mod process;
mod serve;
mod signals;
mod sockets;
mod sqlite;
mod stdin;
mod websocket;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub use entry::{set_panic_hook, use_host_set};
pub use host::{BrowserOs, host_set, host_set_with_fs, set_input};
pub use memfs::{MemoryFs, memory_fs};

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    feature = "counting-allocator"
))]
#[global_allocator]
static ALLOC: alloc::WebAlloc = alloc::WebAlloc;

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
/// same as on the other targets, those of the sections, and in a custom runtime those of the
/// application's extension crates after them ([`install_extensions`]; `docs/spec/build.md` 6.8).
pub fn extensions() -> puy_core::ext::ExtensionSet {
    match CUSTOM.get() {
        Some(Ok(custom)) => custom.set.clone(),
        _ => runtime_extensions(),
    }
}

/// The extensions of the runtime without those of the application.
fn runtime_extensions() -> puy_core::ext::ExtensionSet {
    let set = puy_stdlib_ext::extensions();
    let set = fetch::extend(set);
    let set = websocket::extend(set);
    let set = call::extend(set);
    let set = sqlite::extend(set);
    let set = serve::extend(set);
    let set = sockets::extend(set);
    let set = clock::extend(set);
    let set = stdin::extend(set);
    let set = signals::extend(set);
    let set = process::extend(set);
    let set = listeners::extend(set);
    let set = pipes::extend(set);
    canvas::extend(set)
}

pub use puy_core::ext::NativeCrate;

/// The extensions of the application's crates, with the crate of each unit.
struct Custom {
    set: puy_core::ext::ExtensionSet,
    crates: Vec<(&'static str, &'static str)>,
}

/// What [`install_extensions`] came to: the error stays for `puy_start` to report.
static CUSTOM: std::sync::OnceLock<Result<Custom, String>> = std::sync::OnceLock::new();

/// Adds the extensions of `crates` after the runtime's (`docs/spec/build.md` 6.3, 6.8): the export
/// `puy_init` of a custom runtime of `web` calls it, and the glue calls `puy_init` first
/// (`docs/spec/web.md` 3.1). A crate that registers no extensions, or a unit that the runtime or
/// another crate registers too, makes `puy_start` end with the error. Only the first call counts.
pub fn install_extensions(crates: Vec<NativeCrate>) {
    // A panic of a crate's `extensions()` is reported as the other panics are
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    entry::set_panic_hook();
    CUSTOM.get_or_init(|| {
        let mut set = runtime_extensions();
        let crates = set.add_crates(&crates)?;
        Ok(Custom { set, crates })
    });
}

/// The error of [`install_extensions`], if it failed.
#[cfg_attr(
    not(all(target_arch = "wasm32", target_os = "unknown")),
    allow(dead_code)
)]
fn install_error() -> Option<&'static str> {
    match CUSTOM.get() {
        Some(Err(message)) => Some(message),
        _ => None,
    }
}

/// The extension crate whose unit `unit` is (`None` for the runtime's).
#[cfg_attr(
    not(all(target_arch = "wasm32", target_os = "unknown")),
    allow(dead_code)
)]
fn extension_crate(unit: &str) -> Option<&'static str> {
    match CUSTOM.get() {
        Some(Ok(custom)) => custom
            .crates
            .iter()
            .find(|(u, _)| u.eq_ignore_ascii_case(unit))
            .map(|(_, c)| *c),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The glue says the version of the runtime it goes with (`docs/spec/web.md` 1): the one of
    // this crate, so that raising the version raises the glue's too.
    #[test]
    fn glue_has_the_version_of_the_runtime() {
        let glue = include_str!("../js/puy.js");
        let line = format!("export const VERSION = \"{}\";", env!("CARGO_PKG_VERSION"));
        assert!(glue.lines().any(|l| l == line), "{line}");
    }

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
