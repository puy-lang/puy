//! A clock the host moves on by hand (requirements §8.8; `docs/design/host-control.md` 3.2).
//!
//! One [`ManualClock`] is shared by every isolate of a run: each gets a [`ManualClockView`] of it,
//! whose wall and monotonic clocks are the shared ones and whose watch clock (the real time the
//! VM watches with) and local time zone come from the real clock it wraps. The clock does not
//! move by itself ([`Clock::advances_by_itself`]): the VM keeps its timers out of the times the
//! runtime waits for and gives them by `Isolate::next_program_timer`. Moving the clock on calls
//! every subscribed notifier, so that the runtimes run their isolates again.

use std::sync::{Arc, Mutex, MutexGuard};

use crate::{Clock, HostError, LocalZone};

/// A clock moved on by hand, shared by the isolates of a run. Clones share the same time.
#[derive(Clone)]
pub struct ManualClock {
    shared: Arc<Mutex<State>>,
}

struct State {
    /// The wall clock (UNIX nanoseconds)
    wall: i64,
    /// The monotonic clock (nanoseconds)
    mono: u64,
    /// The notifiers by the number of their subscription
    notifiers: Vec<(u64, Arc<dyn Fn() + Send + Sync>)>,
    next_subscription: u64,
}

/// A move of a [`ManualClock`] past the range of one of its clocks (or a negative one): the
/// clock does not move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockOutOfRange;

impl std::fmt::Display for ClockOutOfRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the move of the clock is negative or past its range")
    }
}

impl std::error::Error for ClockOutOfRange {}

impl ManualClock {
    /// A clock stopped at the wall time `wall` (UNIX nanoseconds), its monotonic clock at 0.
    pub fn new(wall: i64) -> Self {
        Self {
            shared: Arc::new(Mutex::new(State {
                wall,
                mono: 0,
                notifiers: Vec::new(),
                next_subscription: 0,
            })),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A notifier runs outside the lock, so a panic under it leaves the state whole
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The wall clock (UNIX nanoseconds) and the monotonic clock (nanoseconds) now.
    pub fn now(&self) -> (i64, u64) {
        let s = self.state();
        (s.wall, s.mono)
    }

    /// Moves both clocks `nanos` on and calls the notifiers. A negative move, or one past the
    /// range of either clock, moves nothing and calls none.
    pub fn advance(&self, nanos: i64) -> Result<(), ClockOutOfRange> {
        let step = u64::try_from(nanos).map_err(|_| ClockOutOfRange)?;
        Self::move_on(&mut self.state(), step)?;
        self.notify();
        Ok(())
    }

    /// Moves both clocks on until the monotonic one reads `mono`, as [`ManualClock::advance`]
    /// does. Nothing moves, and no notifier is called, if `mono` is not ahead.
    pub fn advance_to(&self, mono: u64) -> Result<(), ClockOutOfRange> {
        {
            // Read and moved under one lock, so that a move from another thread between them
            // cannot take the clock past `mono`
            let mut s = self.state();
            if mono <= s.mono {
                return Ok(());
            }
            let step = mono - s.mono;
            Self::move_on(&mut s, step)?;
        }
        self.notify();
        Ok(())
    }

    /// Moves both clocks of `s` `step` on, or neither if either would go past its range.
    fn move_on(s: &mut State, step: u64) -> Result<(), ClockOutOfRange> {
        let wall = i64::try_from(step)
            .ok()
            .and_then(|n| s.wall.checked_add(n))
            .ok_or(ClockOutOfRange)?;
        let mono = s.mono.checked_add(step).ok_or(ClockOutOfRange)?;
        (s.wall, s.mono) = (wall, mono);
        Ok(())
    }

    /// Sets the wall clock alone (it may go back); the monotonic clock stays, so no timer wakes
    /// and no notifier is called (`TTestClock.SetNow` alike).
    pub fn set_wall(&self, wall: i64) {
        self.state().wall = wall;
    }

    /// Calls `notify` every time the clock moves on, until the subscription is dropped. A
    /// runtime gives the function that runs its isolate again (`WakeQueue::set_notifier`'s).
    /// It may be called on any thread, after the clock has moved.
    pub fn subscribe(&self, notify: Box<dyn Fn() + Send + Sync>) -> ClockSubscription {
        let mut s = self.state();
        let number = s.next_subscription;
        s.next_subscription += 1;
        s.notifiers.push((number, Arc::from(notify)));
        ClockSubscription {
            shared: Arc::clone(&self.shared),
            number,
        }
    }

    /// Calls every notifier, outside the lock (a notifier may read the clock).
    fn notify(&self) {
        let notifiers: Vec<_> = self
            .state()
            .notifiers
            .iter()
            .map(|(_, f)| Arc::clone(f))
            .collect();
        for f in notifiers {
            f();
        }
    }

    /// The clock of an isolate: the times of this clock, the watch clock and the time zone of
    /// `real` (the runtime's clock of real time).
    pub fn view(&self, real: Box<dyn Clock>) -> ManualClockView {
        ManualClockView {
            clock: self.clone(),
            real,
        }
    }
}

/// The subscription of a notifier to a [`ManualClock`]; dropping it removes the notifier.
pub struct ClockSubscription {
    shared: Arc<Mutex<State>>,
    number: u64,
}

impl Drop for ClockSubscription {
    fn drop(&mut self) {
        let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        s.notifiers.retain(|(n, _)| *n != self.number);
    }
}

/// The [`Clock`] of an isolate on a [`ManualClock`] ([`ManualClock::view`]).
pub struct ManualClockView {
    clock: ManualClock,
    real: Box<dyn Clock>,
}

impl Clock for ManualClockView {
    fn wall_nanos(&mut self) -> Result<i64, HostError> {
        Ok(self.clock.now().0)
    }

    fn monotonic_nanos(&mut self) -> Result<u64, HostError> {
        Ok(self.clock.now().1)
    }

    fn watch_nanos(&mut self) -> Result<u64, HostError> {
        self.real.watch_nanos()
    }

    fn advances_by_itself(&self) -> bool {
        false
    }

    fn local_offset(&mut self, utc_nanos: i64) -> Result<Option<i32>, HostError> {
        self.real.local_offset(utc_nanos)
    }

    fn local_zone(&mut self) -> Result<LocalZone, HostError> {
        self.real.local_zone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    /// A real clock that reads what the test sets.
    struct Real(Arc<AtomicU64>);

    impl Clock for Real {
        fn wall_nanos(&mut self) -> Result<i64, HostError> {
            Ok(-1)
        }

        fn monotonic_nanos(&mut self) -> Result<u64, HostError> {
            Ok(self.0.load(Ordering::SeqCst))
        }
    }

    // Both clocks move on together and only by hand; the wall clock can be set alone.
    #[test]
    fn advance_moves_both_clocks_and_set_wall_one() {
        let clock = ManualClock::new(1_000);
        assert_eq!(clock.now(), (1_000, 0));
        clock.advance(5).unwrap();
        assert_eq!(clock.now(), (1_005, 5));
        clock.set_wall(-7);
        assert_eq!(clock.now(), (-7, 5));
        clock.advance_to(20).unwrap();
        assert_eq!(clock.now(), (8, 20));
        // A time not ahead moves nothing
        clock.advance_to(3).unwrap();
        assert_eq!(clock.now(), (8, 20));
    }

    // A negative move and one past a clock's range are refused and move neither clock.
    #[test]
    fn out_of_range_moves_nothing() {
        let clock = ManualClock::new(i64::MAX - 10);
        assert_eq!(clock.advance(-1), Err(ClockOutOfRange));
        assert_eq!(clock.advance(11), Err(ClockOutOfRange));
        assert_eq!(clock.now(), (i64::MAX - 10, 0));
        clock.advance(10).unwrap();
        assert_eq!(clock.now(), (i64::MAX, 10));
    }

    // Moving on calls every live subscription, on whichever clone moved it; a dropped
    // subscription and a move of the wall clock alone call none.
    #[test]
    fn advance_calls_live_subscriptions() {
        let clock = ManualClock::new(0);
        let calls = Arc::new(AtomicUsize::new(0));
        let count = |c: &Arc<AtomicUsize>| {
            let c = Arc::clone(c);
            Box::new(move || {
                c.fetch_add(1, Ordering::SeqCst);
            })
        };
        let a = clock.subscribe(count(&calls));
        let b = clock.clone().subscribe(count(&calls));
        clock.clone().advance(1).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        drop(a);
        clock.advance(1).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        clock.set_wall(9);
        clock.advance_to(1).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        drop(b);
    }

    // An isolate's view reads the shared times, watches with the real clock, and does not move
    // by itself.
    #[test]
    fn view_reads_shared_times_and_watches_real_time() {
        let clock = ManualClock::new(100);
        let real = Arc::new(AtomicU64::new(42));
        let mut view = clock.view(Box::new(Real(Arc::clone(&real))));
        clock.advance(3).unwrap();
        assert_eq!(view.wall_nanos().unwrap(), 103);
        assert_eq!(view.monotonic_nanos().unwrap(), 3);
        assert_eq!(view.watch_nanos().unwrap(), 42);
        real.store(50, Ordering::SeqCst);
        assert_eq!(view.watch_nanos().unwrap(), 50);
        assert_eq!(view.monotonic_nanos().unwrap(), 3);
        assert!(!view.advances_by_itself());
    }
}
