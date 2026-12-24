//! The isolate's clock layer (requirements §8.8; `docs/design/test-framework.md` 3.12,
//! `docs/spec/bytecode.md` 2.22) and the timers of the program's clock (`docs/spec/tasks.md`
//! 2.1, 12.2, 13; `docs/design/tasks.md` 3.2 B).
//!
//! Every time a program reads (`ClockNow`, `ClockMono`) and every wait on time (`ClockSleep`)
//! goes through here. The layer is real (the host's `Clock`) until a test freezes it
//! (`ClockControl`); then it is virtual and holds both clocks in the isolate, without calling the
//! host. The time the runtime watches with (the time limit of `puy test`, …) does not come here,
//! so it stays real.
//!
//! A wait on time is a timer of the isolate: the task waits until the program's monotonic clock
//! reaches it. On the real clock the runtime waits until then ([`Isolate::next_timer`]), unless
//! the host's clock does not move on by itself (`Clock::advances_by_itself`; a clock the host
//! moves on by hand): the host is then told the time ([`Isolate::next_program_timer`]) and runs
//! the isolate again when it moves the clock. On the virtual clock nothing waits: when no task
//! can run and none waits for the host, the clock moves on to the first timer.
//!
//! The VM's own watches (W0029, the grace period at the end, the report of a canceled isolate)
//! read the host's watch clock ([`watch_now`]; `Clock::watch_nanos`), real time whatever the
//! program's clock.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use puy_host::HostSet;

use super::host::{WAIT_IN_CALLBACK, host_rt_error};
use super::task::{TaskId, TaskState};
use super::{Isolate, RtError, Step, exc, rt};
use crate::bytecode::{
    CLOCK_ADVANCE, CLOCK_FREEZE, CLOCK_FREEZE_AT, CLOCK_NOT_FROZEN, CLOCK_OK, CLOCK_OUT_OF_RANGE,
    CLOCK_SET_NOW,
};

const MIN_TIMER_HEAP_LIMIT: usize = 64;

/// The timers of the program's clock: (the monotonic time to wake at, the serial number of the
/// wait it was set for, which also keeps the order timers of the same time were set in, the
/// task), the first to wake on top. A timer is live while its task is still in that wait (a
/// `Sleep`, or any wait a deadline watches; `cancel.rs`); the others are dropped at the head
/// or when the heap exceeds its limit.
pub(super) struct Timers {
    heap: BinaryHeap<Reverse<(u64, u64, TaskId)>>,
    next_seq: u64,
    limit: usize,
}

impl Default for Timers {
    fn default() -> Self {
        Self {
            heap: BinaryHeap::new(),
            next_seq: 0,
            limit: MIN_TIMER_HEAP_LIMIT,
        }
    }
}

impl Timers {
    /// A new serial number of a wait.
    pub(super) fn next_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        seq
    }

    /// Sets a timer at `at` for the wait `seq` of the task `id`. When the heap exceeds its
    /// limit, keeps only the timers `waits` reports as live. The new limit is twice the number
    /// of timers left, with a minimum of `MIN_TIMER_HEAP_LIMIT`, so the cleanup cost is
    /// amortized O(1) per push.
    pub(super) fn push(
        &mut self,
        at: u64,
        seq: u64,
        id: TaskId,
        waits: impl Fn(TaskId, u64) -> bool,
    ) {
        self.heap.push(Reverse((at, seq, id)));
        if self.heap.len() > self.limit {
            self.heap.retain(|&Reverse((_, seq, id))| waits(id, seq));
            self.limit = MIN_TIMER_HEAP_LIMIT.max(self.heap.len().saturating_mul(2));
        }
    }

    /// Whether no timer, live or not, is left.
    pub(super) fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }
}

/// Where the isolate's time comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ClockLayer {
    /// The host's `Clock`.
    #[default]
    Real,
    /// Stopped: the wall clock (UNIX nanoseconds) and the monotonic clock (nanoseconds) move only
    /// when the program moves them.
    Virtual { wall: i64, mono: u64 },
}

/// The host's wall clock in UNIX nanoseconds. Without a clock, `ENotSupportedException`.
fn host_wall(host: &mut HostSet) -> Result<i64, RtError> {
    let absent = host.absent.clock;
    match host.clock.as_mut() {
        Some(clock) => clock.wall_nanos().map_err(|e| host_rt_error(&e)),
        None => Err(host_rt_error(&absent.error("the clock"))),
    }
}

/// The host's monotonic clock in nanoseconds. Without a clock, `ENotSupportedException`.
fn host_mono(host: &mut HostSet) -> Result<u64, RtError> {
    let absent = host.absent.clock;
    match host.clock.as_mut() {
        Some(clock) => clock.monotonic_nanos().map_err(|e| host_rt_error(&e)),
        None => Err(host_rt_error(&absent.error("the clock"))),
    }
}

/// The host's watch clock now, in nanoseconds (`Clock::watch_nanos`): the real time the VM
/// watches with. `None` without a clock, or when it cannot be read.
pub(super) fn watch_now(host: &mut HostSet) -> Option<u64> {
    host.clock.as_mut()?.watch_nanos().ok()
}

/// Whether the host's monotonic clock moves on by itself (`Clock::advances_by_itself`). Without
/// a clock, it does: there are then no times to wait for.
fn host_advances(host: &HostSet) -> bool {
    host.clock.as_ref().is_none_or(|c| c.advances_by_itself())
}

/// The earlier of two times, either of which may be absent.
fn earlier(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

impl ClockLayer {
    /// The wall clock in UNIX nanoseconds (`ClockNow`, `I117`).
    pub(super) fn now(&self, host: &mut HostSet) -> Result<i64, RtError> {
        match *self {
            ClockLayer::Real => host_wall(host),
            ClockLayer::Virtual { wall, .. } => Ok(wall),
        }
    }

    /// The monotonic clock in nanoseconds (`ClockMono`, `I120`): the bits of the `u64` as a
    /// signed 64-bit value.
    pub(super) fn mono(&self, host: &mut HostSet) -> Result<i64, RtError> {
        match *self {
            ClockLayer::Real => host_mono(host).map(|n| n as i64),
            ClockLayer::Virtual { mono, .. } => Ok(mono as i64),
        }
    }

    /// Moves both virtual clocks `nanos` on (`Advance`, `Sleep`): `CLOCK_OUT_OF_RANGE` if either
    /// would go past its range (nothing moves then), `CLOCK_NOT_FROZEN` on the real clock.
    fn advance(&mut self, nanos: i64) -> i64 {
        let ClockLayer::Virtual { wall, mono } = self else {
            return CLOCK_NOT_FROZEN;
        };
        let moved = u64::try_from(nanos).ok().and_then(|n| {
            let w = wall.checked_add(i64::try_from(n).ok()?)?;
            let m = mono.checked_add(n)?;
            Some((w, m))
        });
        match moved {
            Some((w, m)) => {
                (*wall, *mono) = (w, m);
                CLOCK_OK
            }
            None => CLOCK_OUT_OF_RANGE,
        }
    }

    /// Whether moving the virtual clocks `nanos` on stays within their ranges.
    fn can_advance(&self, nanos: i64) -> bool {
        let mut c = *self;
        c.advance(nanos) == CLOCK_OK
    }

    /// Moves the virtual clocks on until the monotonic one reads `at` (the wall clock moves as
    /// far; it stops at the end of its range). Nothing happens if `at` is not ahead.
    fn advance_to(&mut self, at: u64) {
        if let ClockLayer::Virtual { wall, mono } = self
            && at > *mono
        {
            let step = i64::try_from(at - *mono).unwrap_or(i64::MAX);
            *wall = wall.saturating_add(step);
            *mono = at;
        }
    }

    /// `ClockControl` (`I151`): what `kind` does with `value`, and its status.
    pub(super) fn control(
        &mut self,
        host: &mut HostSet,
        kind: i64,
        value: i64,
    ) -> Result<i64, RtError> {
        match kind {
            CLOCK_FREEZE => {
                // Stops at the real time; a frozen clock stays where it is
                if *self == ClockLayer::Real {
                    let wall = host_wall(host)?;
                    let mono = host_mono(host)?;
                    *self = ClockLayer::Virtual { wall, mono };
                }
                Ok(CLOCK_OK)
            }
            CLOCK_FREEZE_AT => {
                match self {
                    ClockLayer::Virtual { wall, .. } => *wall = value,
                    ClockLayer::Real => {
                        // The monotonic clock goes on from the real one, so that a stopwatch
                        // started before stays right; from 0 on a host without a clock
                        let mono = if host.clock.is_some() {
                            host_mono(host)?
                        } else {
                            0
                        };
                        *self = ClockLayer::Virtual { wall: value, mono };
                    }
                }
                Ok(CLOCK_OK)
            }
            CLOCK_ADVANCE => Ok(self.advance(value)),
            CLOCK_SET_NOW => match self {
                ClockLayer::Virtual { wall, .. } => {
                    *wall = value;
                    Ok(CLOCK_OK)
                }
                ClockLayer::Real => Ok(CLOCK_NOT_FROZEN),
            },
            _ => Ok(CLOCK_OUT_OF_RANGE),
        }
    }
}

impl Isolate {
    #[cfg(test)]
    pub(super) fn timer_heap_len(&self) -> usize {
        self.sched.timers.heap.len()
    }

    /// `ClockControl` (`I151`): [`ClockLayer::control`]; moving the virtual clock on with
    /// `Advance` wakes the timers it reaches (`docs/spec/tasks.md` 13). The running task goes on.
    pub(super) fn clock_control(&mut self, kind: i64, value: i64) -> Result<i64, RtError> {
        let status = self.clock.control(&mut self.host, kind, value)?;
        if kind == CLOCK_ADVANCE && status == CLOCK_OK {
            self.fire_timers();
        }
        Ok(status)
    }

    /// `ClockSleep` (`I152`): the running task waits `nanos` nanoseconds on a timer of the
    /// program's clock, and goes on at `next` with `rA :=` the status (`docs/spec/tasks.md` 3).
    /// `Sleep(0)` waits as `TTask.Yield` does. On the real clock, standard output is written out
    /// first (if that waits, the instruction at `pc` runs again once it is written). On the
    /// virtual clock, a time past the clock's range does not wait (`CLOCK_OUT_OF_RANGE`), and in
    /// a callback from an extension, where no task can wait, the clock moves on at once.
    pub(super) fn clock_sleep(&mut self, ra: usize, nanos: i64, pc: u32, next: u32) -> Step {
        let Ok(wait) = u64::try_from(nanos) else {
            self.task.regs[ra] = CLOCK_OUT_OF_RANGE;
            self.set_pc(next);
            return Step::Continue;
        };
        let now = match self.clock {
            ClockLayer::Virtual { mono, .. } => {
                if !self.clock.can_advance(nanos) {
                    self.task.regs[ra] = CLOCK_OUT_OF_RANGE;
                    self.set_pc(next);
                    return Step::Continue;
                }
                self.task.regs[ra] = CLOCK_OK;
                if self.ext_depth() > 0 {
                    self.clock.advance(nanos);
                    self.fire_timers();
                    self.set_pc(next);
                    return Step::Continue;
                }
                mono
            }
            ClockLayer::Real => {
                if self.ext_depth() > 0 {
                    return Step::Error(rt(exc::INVALID_OPERATION, WAIT_IN_CALLBACK));
                }
                match self.flush_out(pc) {
                    Step::Continue => {}
                    step => return step,
                }
                let now = match host_mono(&mut self.host) {
                    Ok(n) => n,
                    Err(e) => return Step::Error(e),
                };
                self.task.regs[ra] = CLOCK_OK;
                now
            }
        };
        if wait == 0 {
            return self.yield_task(next);
        }
        let deadline = match self.wait_check() {
            Ok(d) => d,
            Err(e) => return Step::Error(e),
        };
        let at = now.saturating_add(wait);
        let id = self.sched.current;
        let seq = self.sched.next_wait(id);
        self.task.cold.resume_pc = Some(next);
        self.sched.set_state(id, TaskState::Timer { seq });
        self.sched.push_timer(at, seq, id);
        self.watch_deadline(seq, deadline.filter(|d| *d < at));
        Step::Waiting
    }

    /// The time of the first live timer, dropping the timers whose tasks no longer wait on them.
    fn first_timer(&mut self) -> Option<u64> {
        while let Some(&Reverse((at, seq, id))) = self.sched.timers.heap.peek() {
            if self.sched.waits(id, seq) {
                return Some(at);
            }
            self.sched.timers.heap.pop();
        }
        None
    }

    /// Whether a task waits on a timer.
    pub(super) fn has_timers(&mut self) -> bool {
        !self.sched.timers.is_empty() && self.first_timer().is_some()
    }

    /// The program's monotonic clock now (`None`: the host's cannot be read). The host's clock
    /// is read once into `read` and taken from there after, so that one choice of the next task
    /// reads it once whatever the scheduler does (a test clock moves at each read;
    /// `docs/design/testing.md` 3.2).
    pub(super) fn program_mono(&mut self, read: &mut Option<u64>) -> Option<u64> {
        match self.clock {
            ClockLayer::Virtual { mono, .. } => Some(mono),
            ClockLayer::Real => {
                if read.is_none() {
                    *read = host_mono(&mut self.host).ok();
                }
                *read
            }
        }
    }

    /// Makes the tasks whose timers the program's clock has reached runnable: at the end of the
    /// queue, in the order of their times (and of when they were set, for the same time).
    pub(super) fn fire_timers(&mut self) {
        self.fire_timers_read(&mut None);
    }

    /// [`Isolate::fire_timers`] with the host's clock read once into `read`
    /// ([`Isolate::program_mono`]).
    pub(super) fn fire_timers_read(&mut self, read: &mut Option<u64>) {
        if self.sched.timers.is_empty() {
            return;
        }
        let Some(now) = self.program_mono(read) else {
            return;
        };
        while let Some(at) = self.first_timer()
            && at <= now
        {
            let Some(Reverse((_, _, id))) = self.sched.timers.heap.pop() else {
                break;
            };
            self.sched.make_ready(id);
        }
    }

    /// No task can run and none waits for the host, but some wait on timers: on the virtual
    /// clock, the clock moves on to the first timer and wakes every timer of that time
    /// (`docs/spec/tasks.md` 13; returns `true`). On the real clock nothing moves (`false`): the
    /// run waits for the runtime.
    pub(super) fn advance_to_timer(&mut self) -> bool {
        if self.clock == ClockLayer::Real {
            return false;
        }
        let Some(at) = self.first_timer() else {
            return false;
        };
        self.clock.advance_to(at);
        self.fire_timers();
        true
    }

    /// The time the runtime has to run the isolate again at, in nanoseconds
    /// (`docs/spec/tasks.md` 12.2): the first timer of the program, unless the clock is virtual
    /// (its timers move on without waiting) or the host's clock does not move on by itself (the
    /// host moves it: [`Isolate::next_program_timer`]), or the time of a watch (the long call of
    /// the host, `warn.rs`; the grace period, `shutdown.rs`), whichever comes first. The times are
    /// on the host's watch clock (`Clock::watch_nanos`), which is its monotonic clock unless the
    /// clock is moved on by hand. `None`: no time; only a `Waker` wakes the isolate. A root that
    /// runs isolates in turns with itself also counts their times (`local.rs`).
    pub fn next_timer(&mut self) -> Option<u64> {
        let own = self.own_next_timer();
        earlier(own, self.turns_next_timer())
    }

    /// The first timer of the program, on the host's monotonic clock in nanoseconds
    /// (`Clock::monotonic_nanos`), of this isolate and of those it runs in turns with itself,
    /// whose clocks are real and do not move on by themselves (`docs/spec/tasks.md` 12.2): the
    /// time a host that moves its clock on by hand has to move it to, to wake a task. `None`: no
    /// such task waits on time (the timers of a virtual clock move on by themselves, and those
    /// of a clock that moves on by itself are in [`Isolate::next_timer`]).
    pub fn next_program_timer(&mut self) -> Option<u64> {
        let own = self.own_manual_timer();
        earlier(own, self.turns_next_program_timer())
    }

    /// [`Isolate::next_program_timer`] of this isolate alone.
    pub(super) fn own_manual_timer(&mut self) -> Option<u64> {
        if host_advances(&self.host) {
            return None;
        }
        self.own_program_timer()
    }

    /// [`Isolate::next_timer`] of this isolate alone.
    pub(super) fn own_next_timer(&mut self) -> Option<u64> {
        let watch = self.own_watch_due();
        if !host_advances(&self.host) {
            return watch;
        }
        earlier(self.own_program_timer(), watch)
    }

    /// The first timer of this isolate's program on the real clock.
    fn own_program_timer(&mut self) -> Option<u64> {
        if self.clock != ClockLayer::Real || self.sched.timers.is_empty() {
            return None;
        }
        self.first_timer()
    }

    /// The first time of this isolate's watches, on the host's watch clock.
    fn own_watch_due(&self) -> Option<u64> {
        let watch = self.sched.watch_due.filter(|_| self.sched.hosts > 0);
        // The grace period of the tasks canceled at the end (`shutdown.rs`)
        earlier(watch, self.sched.grace_due)
    }

    /// How long the runtime may wait before running the isolate again: the nanoseconds from the
    /// host's watch clock now until [`Isolate::next_timer`] (0 if it has passed). `None`: no
    /// time.
    pub fn until_next_timer(&mut self) -> Option<u64> {
        let at = self.next_timer()?;
        let now = watch_now(&mut self.host)?;
        Some(at.saturating_sub(now))
    }

    /// Whether one of this isolate's own times has come: a watch on the host's watch clock, a
    /// timer of the program on its monotonic clock. When the clock moves on by itself, both are
    /// one time line read once ([`Isolate::own_next_timer`]). Without a clock to tell, none has:
    /// only a wake brings the isolate back (its times are read on the clock, so one without a
    /// clock has none to wait for).
    pub(super) fn own_timer_due(&mut self) -> bool {
        if host_advances(&self.host) {
            let Some(at) = self.own_next_timer() else {
                return false;
            };
            return watch_now(&mut self.host).is_some_and(|now| at <= now);
        }
        let watch_due = self
            .own_watch_due()
            .is_some_and(|at| watch_now(&mut self.host).is_some_and(|now| at <= now));
        watch_due
            || self
                .own_program_timer()
                .is_some_and(|at| host_mono(&mut self.host).is_ok_and(|now| at <= now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A negative move is out of range and moves nothing. Pascal cannot reach it (`Advance`
    // checks the sign, `Sleep` takes a `Cardinal`), so only the VM's side is checked here.
    #[test]
    fn advance_negative_moves_nothing() {
        let mut c = ClockLayer::Virtual { wall: 5, mono: 7 };
        assert_eq!(c.advance(-1), CLOCK_OUT_OF_RANGE);
        assert_eq!(c, ClockLayer::Virtual { wall: 5, mono: 7 });
    }
}
