//! The file system in memory of the browser (`docs/design/wasm.md` 5.2; `docs/spec/web.md` 6.1):
//! `puy_host::MemoryFs` with the wall clock, for an embedder to hand [`crate::host_set_with_fs`].
//! The output of `web` passes none by default.

pub use puy_host::MemoryFs;

/// An empty file system in memory (the root alone) whose times come from the wall clock: the
/// run's clock moved by hand (the glue's option `clock`), else the browser's `Date.now()`, the
/// system clock elsewhere (the native build of the unit tests).
pub fn memory_fs() -> MemoryFs {
    MemoryFs::with_clock(wall_nanos)
}

/// The current wall clock in nanoseconds since the UNIX epoch: the run's clock moved by hand, if
/// the glue's option `clock` gave one (`docs/spec/web.md` 4.11), else the browser's.
fn wall_nanos() -> i64 {
    if let Some(wall) = crate::clock::manual_wall() {
        return wall;
    }
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        use puy_host::Clock as _;
        crate::host::JsClock.wall_nanos().unwrap_or(0)
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The times of a new path are those of the wall clock when it was made.
    #[test]
    fn times_come_from_the_wall_clock() {
        let mem = memory_fs();
        let before = wall_nanos();
        mem.write_file("/f", b"x").unwrap();
        let after = wall_nanos();
        let mut fs: Box<dyn puy_host::Fs> = Box::new(mem);
        let mut f = fs.metadata("/f", true);
        let m = match f
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(m) => m.unwrap(),
            std::task::Poll::Pending => unreachable!("the memory file system completes at once"),
        };
        let modified = m.modified.unwrap();
        assert!(
            before <= modified && modified <= after,
            "{before} {modified} {after}"
        );
    }
}
