//! The section `clock` (M7-8): the clock of a run that the page's JavaScript moves on by hand
//! (`docs/spec/web.md` 4.11; `docs/design/host-control.md` 3).
//!
//! A section of the runtime (`docs/spec/web.md` 2): its capabilities go into the `HostSet`
//! through [`install`] and its extensions into the runtime's set through [`extend`]. It has no
//! imports; the glue calls its exports.
//!
//! With the glue's option `clock`, the glue calls [`puy_clock_manual`] before it makes the
//! `HostSet` (`puy_start`, or an embedder's export such as `puy_files`), as it calls
//! `puy_network`. Every isolate of the run then reads one [`ManualClock`]: the program's wall and
//! monotonic clocks stand still until the glue moves them ([`puy_clock_advance_to`],
//! [`puy_clock_set_wall`]), while the VM's watches (the grace period, W0029) and the time zone
//! stay those of the browser's clock (`crate::host::JsClock`). The moves are absolute times, so
//! that a move relayed twice comes to the same time (`docs/design/host-control.md` 5.4). The glue
//! runs the program again after a move; the clock calls no notifier of its own.

use std::cell::RefCell;

use puy_host::{HostSet, ManualClock};

thread_local! {
    // The clock of the run of this instance (`puy_clock_manual`), shared by every isolate
    static CLOCK: RefCell<Option<ManualClock>> = const { RefCell::new(None) };
}

// The results of the exports of the section (`docs/spec/web.md` 3.1)
/// The clock moved (or took the time).
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub const CLOCK_DONE: i32 = 0;
/// The time is not a number of milliseconds in the range of the clock: nothing moved.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub const CLOCK_OUT_OF_RANGE: i32 = 1;
/// The run has no clock moved by hand: nothing moved.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub const CLOCK_NOT_MANUAL: i32 = 2;

/// Adds the section's capabilities to the `HostSet` of an isolate: with a clock moved by hand,
/// a view of it over the browser's clock, which keeps the watches and the time zone.
pub(crate) fn install(host: &mut HostSet) {
    let Some(clock) = CLOCK.with_borrow(Clone::clone) else {
        return;
    };
    if let Some(real) = host.clock.take() {
        host.clock = Some(Box::new(clock.view(real)));
    }
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The wall clock of the run's clock moved by hand (UNIX nanoseconds), if it has one: what the
/// file system in memory records (`crate::memory_fs`), as the program reads it.
pub(crate) fn manual_wall() -> Option<i64> {
    CLOCK.with_borrow(|c| c.as_ref().map(|c| c.now().0))
}

/// Milliseconds of JavaScript as whole nanoseconds, exact for whole milliseconds (the whole part
/// and the fraction are turned apart, as a product of a `Number` loses digits past 2^53), the
/// fraction rounded to the nanosecond. `None` for a value that is not finite or is past the
/// range of an `i64`.
fn exact_nanos(ms: f64) -> Option<i64> {
    if !ms.is_finite() {
        return None;
    }
    let whole = ms.trunc();
    // 2^63 nanoseconds are under 9.3e12 milliseconds: `as` is exact below that
    if whole.abs() >= 9.3e12 {
        return None;
    }
    let fraction = ((ms - whole) * 1_000_000.0).round() as i64;
    (whole as i64).checked_mul(1_000_000)?.checked_add(fraction)
}

/// Sets the clock of the run to one moved by hand at the wall time `wall` (milliseconds since
/// the UNIX epoch), its monotonic clock at 0: the clock of the `HostSet` made after it.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn set_manual(wall: f64) -> i32 {
    let Some(wall) = exact_nanos(wall) else {
        return CLOCK_OUT_OF_RANGE;
    };
    CLOCK.set(Some(ManualClock::new(wall)));
    CLOCK_DONE
}

/// Moves the clock on until its monotonic clock reads `mono` milliseconds (the wall clock by as
/// much). A time not ahead moves nothing.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn advance_to(mono: f64) -> i32 {
    let Some(mono) = exact_nanos(mono).and_then(|n| u64::try_from(n).ok()) else {
        return CLOCK_OUT_OF_RANGE;
    };
    CLOCK.with_borrow(|c| match c {
        None => CLOCK_NOT_MANUAL,
        Some(c) => match c.advance_to(mono) {
            Ok(()) => CLOCK_DONE,
            Err(_) => CLOCK_OUT_OF_RANGE,
        },
    })
}

/// Sets the wall clock alone to `wall` milliseconds since the UNIX epoch.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn set_wall(wall: f64) -> i32 {
    let Some(wall) = exact_nanos(wall) else {
        return CLOCK_OUT_OF_RANGE;
    };
    CLOCK.with_borrow(|c| match c {
        None => CLOCK_NOT_MANUAL,
        Some(c) => {
            c.set_wall(wall);
            CLOCK_DONE
        }
    })
}

/// Nanoseconds as the milliseconds of JavaScript.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
fn millis(nanos: u64) -> f64 {
    // Whole milliseconds stay exact; the fraction is as near as a `Number` holds it
    (nanos / 1_000_000) as f64 + (nanos % 1_000_000) as f64 / 1_000_000.0
}

/// The export the glue calls for its option `clock` (`docs/spec/web.md` 3.1, 4.11), before it
/// makes the `HostSet`: the run's clock is moved by hand, from the wall time `wall` in
/// milliseconds since the UNIX epoch. [`CLOCK_DONE`], or [`CLOCK_OUT_OF_RANGE`] (no clock set).
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_clock_manual(wall: f64) -> i32 {
    set_manual(wall)
}

/// `run.clock.advance` / `advanceTo`: moves the run's clock on until its monotonic clock reads
/// `mono` milliseconds (`docs/spec/web.md` 4.11). The glue runs the program afterwards, which
/// wakes the timers due. [`CLOCK_DONE`], [`CLOCK_OUT_OF_RANGE`] or [`CLOCK_NOT_MANUAL`].
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_clock_advance_to(mono: f64) -> i32 {
    advance_to(mono)
}

/// `run.clock.setWall`: sets the run's wall clock alone to `wall` milliseconds since the UNIX
/// epoch; no timer wakes. [`CLOCK_DONE`], [`CLOCK_OUT_OF_RANGE`] or [`CLOCK_NOT_MANUAL`].
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_clock_set_wall(wall: f64) -> i32 {
    set_wall(wall)
}

/// `run.clock.nextTimer`: the first timer of the program on the run's monotonic clock in
/// milliseconds (`Isolate::next_program_timer`: of the root and the isolates it runs in turns,
/// without those of an isolate `TTestClock` froze), or -1 for none (or no program runs). The
/// glue asks after each run of the loop.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
pub extern "C" fn puy_clock_next_timer() -> f64 {
    crate::entry::next_program_timer().map_or(-1.0, millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Milliseconds become nanoseconds exactly for whole milliseconds, even past 2^53
    // nanoseconds (a wall time of today), the fraction rounded; a value that is not finite or
    // is out of range is refused.
    #[test]
    fn milliseconds_become_exact_nanoseconds() {
        for (idx, (ms, nanos)) in [
            (0.0, Some(0)),
            (999.0, Some(999_000_000)),
            (0.5, Some(500_000)),
            (0.0000004, Some(0)),
            (0.0000006, Some(1)),
            (1_767_225_600_001.0, Some(1_767_225_600_001_000_000)),
            (-1.5, Some(-1_500_000)),
            (9_223_372_036_854.0, Some(9_223_372_036_854_000_000)),
            (9_223_372_036_855.0, None),
            (-9_300_000_000_000.0, None),
            (f64::NAN, None),
            (f64::INFINITY, None),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(exact_nanos(ms), nanos, "{idx}");
        }
    }

    // The file system in memory records the wall clock of the clock moved by hand, which the
    // glue's option `clock` sets, not the system's.
    #[test]
    fn memory_fs_records_the_manual_wall_clock() {
        assert_eq!(set_manual(1_000.0), CLOCK_DONE);
        assert_eq!(advance_to(250.0), CLOCK_DONE);
        let mem = crate::memory_fs();
        mem.write_file("/f", b"x").unwrap();
        CLOCK.set(None);
        let mut fs: Box<dyn puy_host::Fs> = Box::new(mem);
        let mut f = fs.metadata("/f", true);
        let m = match f
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(m) => m.unwrap(),
            std::task::Poll::Pending => unreachable!("the memory file system completes at once"),
        };
        assert_eq!(m.modified, Some(1_250_000_000));
    }

    // Nanoseconds go back to milliseconds with whole milliseconds exact.
    #[test]
    fn nanoseconds_become_milliseconds() {
        for (idx, (nanos, ms)) in [
            (0, 0.0),
            (1_000_000_000, 1000.0),
            (1_500_000, 1.5),
            (2_000_000_250_000, 2_000_000.25),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(millis(nanos), ms, "{idx}");
        }
    }

    /// A real clock that reads fixed times, standing for the browser's.
    struct Real;

    impl puy_host::Clock for Real {
        fn wall_nanos(&mut self) -> Result<i64, puy_host::HostError> {
            Ok(-1)
        }

        fn monotonic_nanos(&mut self) -> Result<u64, puy_host::HostError> {
            Ok(42)
        }
    }

    // Without the clock moved by hand, the moves are refused and leave no clock behind.
    #[test]
    fn moves_need_the_manual_clock() {
        CLOCK.set(None);
        assert_eq!(advance_to(5.0), CLOCK_NOT_MANUAL);
        assert_eq!(set_wall(5.0), CLOCK_NOT_MANUAL);
        assert_eq!(manual_wall(), None);
        assert_eq!(set_manual(f64::NAN), CLOCK_OUT_OF_RANGE);
        assert_eq!(manual_wall(), None);
    }

    // A move goes to an absolute time: the same time again moves nothing (a move relayed twice
    // is one), and a time that is not one is refused.
    #[test]
    fn advance_to_is_absolute_and_idempotent() {
        assert_eq!(set_manual(1_000.0), CLOCK_DONE);
        assert_eq!(advance_to(999.0), CLOCK_DONE);
        assert_eq!(advance_to(999.0), CLOCK_DONE);
        assert_eq!(advance_to(-1.0), CLOCK_OUT_OF_RANGE);
        let clock = CLOCK.with_borrow(Clone::clone).unwrap();
        assert_eq!(clock.now(), (1_999_000_000, 999_000_000));
        CLOCK.set(None);
    }

    // Setting the wall clock leaves the monotonic clock, and a later advance moves the wall
    // clock set.
    #[test]
    fn set_wall_moves_the_wall_clock_alone() {
        assert_eq!(set_manual(1_000.0), CLOCK_DONE);
        assert_eq!(set_wall(10.0), CLOCK_DONE);
        let clock = CLOCK.with_borrow(Clone::clone).unwrap();
        assert_eq!(clock.now(), (10_000_000, 0));
        assert_eq!(advance_to(1_000.0), CLOCK_DONE);
        assert_eq!(clock.now(), (1_010_000_000, 1_000_000_000));
        CLOCK.set(None);
    }

    // `install` keeps the browser's clock without the clock moved by hand, and puts a view of
    // that clock over it with one: the times of the shared clock, the watches of the real one.
    #[test]
    fn install_puts_the_manual_clock_over_the_real_one() {
        CLOCK.set(None);
        let mut host = HostSet {
            clock: Some(Box::new(Real)),
            ..HostSet::empty()
        };
        install(&mut host);
        let real = host.clock.as_mut().unwrap();
        assert!(real.advances_by_itself());
        assert_eq!(real.monotonic_nanos().unwrap(), 42);

        assert_eq!(set_manual(1_000.0), CLOCK_DONE);
        install(&mut host);
        let view = host.clock.as_mut().unwrap();
        assert!(!view.advances_by_itself());
        assert_eq!(view.wall_nanos().unwrap(), 1_000_000_000);
        assert_eq!(view.monotonic_nanos().unwrap(), 0);
        assert_eq!(view.watch_nanos().unwrap(), 42);
        CLOCK.set(None);
    }
}
