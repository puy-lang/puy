//! The Rust part of `Puy.Testing`: the unit `Puy.Testing.Native`, which the Pascal unit uses in
//! its `implementation` part (specification: `docs/spec/stdlib/Puy.Testing/README.md`).
//!
//! - `AssertSnapshot` hands the value to the test runner (`HostSet::test`), which alone reads and
//!   writes the snapshot files (`docs/spec/test.md` 12). Outside `puy test` there is no runner:
//!   `ENotSupportedException`.
//! - The position written in the snapshot is the call of `AssertSnapshot`: the frame of the
//!   routine that called it (`CallCtx::frames`).
//! - `TBenchmark` takes its `N` from the runner of `puy bench` and hands it the starts and stops
//!   of its timer, with the isolate's heap (`docs/spec/test.md` 15). Outside `puy bench` there is
//!   no benchmark: `ENotSupportedException`.
//! - `TTestClock.SetLocalZone` puts a [`native::ZonedClock`] in front of the isolate's clock, so
//!   that the offsets of the local time come from the bundled zone and the time from the clock
//!   it wraps. A second call replaces the zone of that clock (`Clock::as_any_mut`).

#[puy_ext::pascal_module(unit = "Puy.Testing.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use puy_ext::{BenchTimer, HostError, HostErrorKind};

    /// Compares `actual` with the snapshot of the running test, named `name` if `named`. Gives
    /// the message of the failure, or an empty string when the snapshot matches (or was
    /// written).
    #[pascal_function]
    pub fn snapshot(
        ctx: &mut CallCtx<'_>,
        actual: &str,
        name: &str,
        named: bool,
    ) -> Result<String, PasError> {
        if named {
            check_name(name)?;
        }
        // The innermost frame is the `AssertSnapshot` of `Puy.Testing` that called this (each
        // overload calls it directly); the next one made the call of `AssertSnapshot`
        let frames = ctx.frames();
        let caller = frames.get(1).or(frames.first());
        let (file, line) = caller.map_or(("", 0), |f| (f.file.as_str(), f.line));
        let Some(runner) = ctx.host().test.as_deref_mut() else {
            let e = HostError::new(HostErrorKind::Unsupported, "no test runner");
            return Err(PasError::host(
                &e,
                "AssertSnapshot is available only in a test that `puy test` runs",
            ));
        };
        let failure = runner
            .snapshot(named.then_some(name), actual, file, line)
            .map_err(|e| PasError::host(&e, e.message.clone()))?;
        Ok(failure.unwrap_or_default())
    }

    /// `TBenchmark.N`: the number of times the running benchmark runs the code it measures.
    #[pascal_function]
    pub fn bench_iterations(ctx: &mut CallCtx<'_>) -> Result<i64, PasError> {
        match ctx
            .host()
            .test
            .as_deref_mut()
            .and_then(|r| r.bench_iterations())
        {
            Some(n) => Ok(n),
            None => {
                let e = HostError::new(HostErrorKind::Unsupported, "no benchmark runner");
                Err(PasError::host(
                    &e,
                    "TBenchmark is available only in a benchmark that `puy bench` runs",
                ))
            }
        }
    }

    /// Starts (`Op` 0), stops (1) or resets (2) the timer of the running benchmark. A start of a
    /// stopped timer and a reset start the peak of the heap again, from which the runner takes
    /// the most the measured code held; a start of a running timer does nothing.
    #[pascal_function]
    pub fn bench_timer(ctx: &mut CallCtx<'_>, op: i64) {
        let op = match op {
            0 => BenchTimer::Start,
            1 => BenchTimer::Stop,
            _ => BenchTimer::Reset,
        };
        let running = ctx
            .host()
            .test
            .as_deref_mut()
            .is_some_and(|r| r.bench_timer_running());
        if op == BenchTimer::Start && running {
            return;
        }
        if op != BenchTimer::Stop {
            ctx.reset_isolate_peak();
        }
        let memory = ctx.isolate_memory();
        if let Some(runner) = ctx.host().test.as_deref_mut() {
            runner.bench_timer(op, memory.used, memory.peak);
        }
    }

    /// Makes the isolate's current time zone the zone `name` of the bundled data
    /// (`TTestClock.SetLocalZone`): `EArgumentException` for a name the data lacks,
    /// `ENotSupportedException` without a clock.
    #[pascal_function]
    pub fn set_local_zone(ctx: &mut CallCtx<'_>, name: &str) -> Result<(), PasError> {
        let Some(zone) = crate::tz::Zone::named(name) else {
            return Err(PasError::argument(format!(
                "TTestClock.SetLocalZone: no time zone is named '{name}'"
            )));
        };
        let host = ctx.host();
        // A zone set before is replaced, not wrapped again
        if let Some(zoned) = host
            .clock
            .as_mut()
            .and_then(|c| c.as_any_mut())
            .and_then(|c| c.downcast_mut::<ZonedClock>())
        {
            zoned.name = name.to_string();
            zoned.zone = zone;
            return Ok(());
        }
        let Some(inner) = host.clock.take() else {
            let e = host.absent.clock.error("the clock");
            return Err(PasError::host(&e, e.message.clone()));
        };
        host.clock = Some(Box::new(ZonedClock {
            inner,
            name: name.to_string(),
            zone,
        }));
        Ok(())
    }

    /// A clock whose current time zone is a zone of the bundled data; its time is the time of
    /// the clock it wraps.
    pub struct ZonedClock {
        inner: Box<dyn puy_ext::Clock>,
        name: String,
        zone: crate::tz::Zone,
    }

    impl puy_ext::Clock for ZonedClock {
        fn wall_nanos(&mut self) -> Result<i64, HostError> {
            self.inner.wall_nanos()
        }

        fn monotonic_nanos(&mut self) -> Result<u64, HostError> {
            self.inner.monotonic_nanos()
        }

        fn watch_nanos(&mut self) -> Result<u64, HostError> {
            self.inner.watch_nanos()
        }

        fn advances_by_itself(&self) -> bool {
            self.inner.advances_by_itself()
        }

        fn local_offset(&mut self, utc_nanos: i64) -> Result<Option<i32>, HostError> {
            let secs = utc_nanos.div_euclid(1_000_000_000);
            Ok(Some(self.zone.local_type_at(secs).utc_offset))
        }

        fn local_zone(&mut self) -> Result<puy_ext::LocalZone, HostError> {
            Ok(puy_ext::LocalZone::Name(self.name.clone()))
        }

        fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
            Some(self)
        }
    }

    /// The name of a snapshot becomes part of a file name (`docs/spec/stdlib/Puy.Testing/README.md`
    /// 5): `EArgumentException` for an empty one, one with a character that a file name on some
    /// system cannot hold, or one that begins or ends with a space or a dot.
    fn check_name(name: &str) -> Result<(), PasError> {
        let bad_char = name
            .chars()
            .find(|&c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'));
        let reason = if name.is_empty() {
            Some("is empty".to_string())
        } else if let Some(c) = bad_char {
            Some(format!("contains #{}", c as u32))
        } else if name.starts_with([' ', '.']) || name.ends_with([' ', '.']) {
            Some("begins or ends with a space or a dot".to_string())
        } else {
            None
        };
        match reason {
            Some(r) => Err(PasError::argument(format!(
                "the name of a snapshot {r}: '{name}'"
            ))),
            None => Ok(()),
        }
    }
}
