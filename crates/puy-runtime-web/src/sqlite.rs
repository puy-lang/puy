//! The section `sqlite` (M6-59): SQLite in the browser, read whole and written back
//! (`docs/design/wasm.md` 4.9, `docs/spec/stdlib/Puy.Data.Sqlite/README.md` 1.2).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its imports are in the section `sqlite` of
//! `crate::imports` and of the glue, its capabilities go into the `HostSet` through [`install`]
//! and its extensions into the runtime's set through [`extend`].
//!
//! SQLite itself is the C library that `sqlite-wasm-rs` builds for `wasm32-unknown-unknown`,
//! which `rusqlite` links in the standard library's extension (`puy-stdlib-ext` with the feature
//! `sqlite`). Without `wasm-bindgen` it asks the program for four services by their C names
//! (sleep, the clock, random bytes and the offset of the local time), which this section
//! supplies from the capabilities of the core section: the glue's clock and
//! `crypto.getRandomValues`, and the offsets of the bundled time zone data. It needs no import of
//! its own.

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut puy_host::HostSet) {
    let _ = host;
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The services `sqlite-wasm-rs` links against (its `host` module; 0 is success). Only on the
/// browser's target, where that crate is in the build.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod services {
    /// The status of a service that failed.
    const FAILED: i32 = 1;

    /// Sleeping: the page has one thread, which cannot block, so it returns at once. SQLite
    /// sleeps only to wait for a lock, which a database in memory with one connection does not
    /// take (the busy handler of the extension does not sleep on this target either).
    #[unsafe(no_mangle)]
    extern "C" fn sqlite_wasm_sleep(_micros: u32) {}

    /// The wall clock in milliseconds. The VFS of the extension gives SQLite the program's clock
    /// itself (`docs/spec/stdlib/Puy.Data.Sqlite/README.md` 1.1), so this is SQLite's fallback.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn sqlite_wasm_now_ms(out: *mut i64) -> i32 {
        // SAFETY: an import without pointers
        let ms = unsafe { crate::imports::puy_clock_wall() };
        // SAFETY: SQLite passes a writable `i64`; `as` saturates
        unsafe { out.write(ms as i64) };
        0
    }

    /// Random bytes (`randomblob`, the seed of SQLite's generator): `crypto.getRandomValues`,
    /// or a failure.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn sqlite_wasm_random(buf: *mut u8, len: usize) -> i32 {
        // SAFETY: SQLite passes `len` writable bytes at `buf`; the glue writes them during the call
        match unsafe { crate::imports::puy_random_fill(buf, len) } {
            0 => 0,
            _ => FAILED,
        }
    }

    /// The offset in seconds east of UTC of SQLite's `localtime` modifier at `unix_seconds`: the
    /// one of the zone the clock of the runtime reads (`Intl`'s, in the bundled data; UTC without
    /// it).
    #[unsafe(no_mangle)]
    unsafe extern "C" fn sqlite_wasm_tz_offset(unix_seconds: i64, out: *mut i32) -> i32 {
        // SAFETY: SQLite passes a writable `i32`
        unsafe { out.write(crate::host::local_offset(unix_seconds)) };
        0
    }
}
