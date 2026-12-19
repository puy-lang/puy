//! Deadlines and cancellation (`docs/spec/tasks.md` chapter 5; `docs/design/tasks.md` 3.5).
//!
//! Each task has a chain of cancel scopes: its root scope (made when it starts; its parent is the
//! scope the starting task was in, unless the task was started detached) and the scopes
//! `TTask.WithTimeout` pushes on it. A scope holds a deadline on the program's monotonic clock,
//! the mark of a cancellation, and whether the operations of the host may be abandoned under it.
//! Scopes are shared: a child's root keeps its parent alive, so a deadline still applies to the
//! children after the scope that set it was left.
//!
//! Nothing is checked on the fast path. A task looks at its chain where it waits (`WaitTokenWait`,
//! `Sleep`, `TTask.Yield`, a host call that is not done) and in `TTask.CheckCanceled`: before it
//! waits and when it is woken. A scope that is canceled or past its deadline makes it raise at the
//! wait, the innermost scope first. A deadline is a timer of the program's clock that wakes the
//! task (`clock.rs`); a cancellation wakes the tasks under the marked scope.
//!
//! The exception raised for a scope is remembered: while a `finally` block holding it, an `except`
//! block that caught it, or a destructor run by its unwinding is being run (and the routines they
//! call), the same scope does not raise again, so that the clean-up can wait. Once the exception is
//! let go (an `except` block that swallowed it ends), the next wait raises again.

use std::cell::Cell;
use std::rc::Rc;

use super::task::{PROGRAM_TASK, TASK_FN, Task, TaskId, TaskState, TokenWait};
use super::{FINALLY_EXCEPTION, Isolate, RtError, Slot, exc, frame_pos, rt};
use crate::bytecode::{self, Module};

/// Why a scope makes its tasks raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cause {
    /// `ITask.Cancel` (`ECanceledError`).
    Canceled,
    /// The deadline passed (`ETimeoutError`).
    Timeout,
    /// A signal interrupts the program (`EInterrupted`; `docs/design/process.md` 7.1).
    Interrupted(puy_host::Signal),
}

/// A cancel scope (`docs/spec/tasks.md` 5.1).
pub(super) struct Scope {
    /// The number `ScopePush` gave it (0: a task's root).
    id: i64,
    /// The time on the program's monotonic clock the scope expires at.
    deadline: Option<u64>,
    /// The time limit it was given, in nanoseconds (for the message of `ETimeoutError`).
    limit: u64,
    /// `[AbandonBlocking]`: the host's operations that complete before raising are abandoned
    /// under it (5.4).
    pub(super) abandon: bool,
    /// The mark of a cancellation.
    mark: Cell<Option<Cause>>,
    parent: Option<Rc<Scope>>,
}

impl Scope {
    /// The root scope of a task: no deadline, under `parent` (none for a detached task and the
    /// program task).
    pub(super) fn root(parent: Option<Rc<Scope>>) -> Rc<Scope> {
        Rc::new(Scope {
            id: 0,
            deadline: None,
            limit: 0,
            abandon: false,
            mark: Cell::new(None),
            parent,
        })
    }

    /// Whether a scope of the chain from this one has a deadline (the clock is read only then).
    fn has_deadline(&self) -> bool {
        let mut s = Some(self);
        while let Some(sc) = s {
            if sc.deadline.is_some() {
                return true;
            }
            s = sc.parent.as_deref();
        }
        false
    }

    /// Whether `other` is this scope or one of its ancestors.
    fn is_under(self: &Rc<Scope>, other: &Rc<Scope>) -> bool {
        let mut s = Some(self);
        while let Some(sc) = s {
            if Rc::ptr_eq(sc, other) {
                return true;
            }
            s = sc.parent.as_ref();
        }
        false
    }
}

/// The exception a task raised for a scope, while it may still be unwinding: its handle (not
/// counted; a handle is never reused for another object), the scope and the cause.
pub(super) struct Raised {
    exc: Slot,
    scope: Rc<Scope>,
    cause: Cause,
}

/// What a look at a task's chain found.
pub(super) struct Found {
    /// The innermost scope that makes the task raise, and why.
    pub(super) cause: Option<(Rc<Scope>, Cause)>,
    /// Otherwise, the first deadline of the chain still ahead (a timer that wakes the task).
    pub(super) deadline: Option<u64>,
}

/// The message of the exception raised for `cause` (`docs/spec/stdlib/System.SysUtils/
/// WaitExceptions.md` 2).
fn cause_error(scope: &Scope, cause: Cause) -> RtError {
    match cause {
        Cause::Canceled => rt(exc::CANCELED, "the task was canceled"),
        Cause::Interrupted(signal) => rt(
            exc::INTERRUPTED,
            format!("the task was interrupted by signal {}", signal.name()),
        ),
        Cause::Timeout => rt(
            exc::TIMEOUT,
            format!(
                "the time limit of {} ms was exceeded",
                millis_text(scope.limit)
            ),
        ),
    }
}

/// `nanos` in milliseconds: whole, or with the fraction it has (`0.25`).
fn millis_text(nanos: u64) -> String {
    let (ms, frac) = (nanos / 1_000_000, nanos % 1_000_000);
    if frac == 0 {
        return ms.to_string();
    }
    let digits = format!("{frac:06}");
    format!("{ms}.{}", digits.trim_end_matches('0'))
}

/// Whether a `finally` or `except` block of `task` being run holds the exception `x`
/// (`docs/spec/exceptions.md` 6.3: a `finally` block in state 1 has it in `r(A+1)`, an `except`
/// block in its register). Every frame counts, so that the routines they call count too.
fn handler_holds(module: &Module, task: &Task, x: Slot) -> bool {
    let last = task.frames.len().saturating_sub(1);
    task.frames.iter().enumerate().any(|(i, fr)| {
        if fr.func >= TASK_FN {
            return false;
        }
        let pc = frame_pos(fr, i == last);
        let base = fr.base as usize;
        module.funcs[fr.func as usize].handlers.iter().any(|h| {
            let r = base + h.reg as usize;
            if !h.in_handler(pc) {
                return false;
            }
            if h.kind == bytecode::HANDLER_FINALLY {
                task.regs.get(r) == Some(&FINALLY_EXCEPTION) && task.regs.get(r + 1) == Some(&x)
            } else {
                task.regs.get(r) == Some(&x)
            }
        })
    })
}

/// Looks at the chain of `task` at the program's monotonic time `now` (`None`: not read; no
/// scope has a deadline): the innermost scope that makes it raise, skipping the scope of the
/// exception it is still unwinding (`held` tells whether a release job holds it).
fn find_cause(
    module: &Module,
    task: &Task,
    now: Option<u64>,
    held: impl Fn(Slot) -> bool,
) -> Found {
    let raised = task.cold.raised.as_ref();
    let mut deadline: Option<u64> = None;
    let mut s = Some(&task.cold.scope);
    while let Some(sc) = s {
        let cause = sc.mark.get().or_else(|| {
            let d = sc.deadline?;
            (now? >= d).then_some(Cause::Timeout)
        });
        match cause {
            Some(c) => {
                let shielded = raised.is_some_and(|r| {
                    Rc::ptr_eq(&r.scope, sc)
                        && r.cause == c
                        && (handler_holds(module, task, r.exc) || held(r.exc))
                });
                if !shielded {
                    return Found {
                        cause: Some((Rc::clone(sc), c)),
                        deadline: None,
                    };
                }
            }
            None => {
                if let Some(d) = sc.deadline {
                    deadline = Some(deadline.map_or(d, |m| m.min(d)));
                }
            }
        }
        s = sc.parent.as_ref();
    }
    Found {
        cause: None,
        deadline,
    }
}

/// Whether a task in the state `s` waits where a cancellation wakes it: the end of a task group
/// waits for its children whatever comes (`docs/spec/tasks.md` 6.1).
pub(super) fn waits_cancelably(s: TaskState) -> bool {
    match s {
        TaskState::Token { wait, .. } => wait != TokenWait::Group,
        TaskState::Host | TaskState::Timer { .. } => true,
        _ => false,
    }
}

impl Isolate {
    /// The program's monotonic clock now, if the chain from `scope` has a deadline.
    fn cancel_now(&mut self, scope: &Scope) -> Option<u64> {
        if !scope.has_deadline() {
            return None;
        }
        self.program_mono(&mut None)
    }

    /// Looks at the running task's chain ([`find_cause`]).
    pub(super) fn find_cause_current(&mut self) -> Found {
        let scope = Rc::clone(&self.task.cold.scope);
        let now = self.cancel_now(&scope);
        let heap = &self.heap;
        find_cause(&self.module, &self.task, now, |x| heap.jobs_hold(x))
    }

    /// Looks at the chain of the task `id`, which does not run.
    fn find_cause_parked(&mut self, id: TaskId) -> Found {
        let scope = Rc::clone(&self.sched.parked_mut(id).cold.scope);
        let now = self.cancel_now(&scope);
        let task = self.sched.parked_mut(id);
        find_cause(&self.module, task, now, |x| task.cold.jobs.holds(x))
    }

    /// The exception the running task raises for `scope` and `cause`: remembered once it is made
    /// ([`Isolate::record_raised`]).
    pub(super) fn cancel_error(&mut self, scope: Rc<Scope>, cause: Cause) -> RtError {
        if self.sched.inject_halt && self.sched.current == PROGRAM_TASK && self.ext_depth() == 0 {
            // Another isolate ran `Halt`: the program task runs it here instead
            // (`docs/spec/isolates.md` 13.3 step 4), and its clean-up may wait
            self.sched.inject_halt = false;
            self.task.cold.root.mark.set(None);
            return rt(super::HALT_INJECTED, String::new());
        }
        let e = cause_error(&scope, cause);
        self.sched.raising = Some((scope, cause));
        e
    }

    /// The exception object `x` was made for an error: if it is the one of a scope, the running
    /// task remembers it.
    pub(super) fn record_raised(&mut self, x: Slot) {
        if let Some((scope, cause)) = self.sched.raising.take() {
            self.task.cold.raised = Some(Box::new(Raised {
                exc: x,
                scope,
                cause,
            }));
        }
    }

    /// The running task is about to wait: the exception it raises instead if its chain says so
    /// (`docs/spec/tasks.md` 5.3), or the deadline that has to wake it.
    pub(super) fn wait_check(&mut self) -> Result<Option<u64>, RtError> {
        let found = self.find_cause_current();
        match found.cause {
            Some((scope, cause)) => Err(self.cancel_error(scope, cause)),
            None => Ok(found.deadline),
        }
    }

    /// The running task was woken from a wait: the exception it raises at the wait if its chain
    /// says so.
    pub(super) fn wake_check(&mut self) -> Option<RtError> {
        let (scope, cause) = self.find_cause_current().cause?;
        Some(self.cancel_error(scope, cause))
    }

    /// The running task waits from now on (its state is set): `deadline` wakes it if it still
    /// waits then.
    pub(super) fn watch_deadline(&mut self, seq: u64, deadline: Option<u64>) {
        if let Some(at) = deadline {
            let id = self.sched.current;
            self.sched.push_timer(at, seq, id);
        }
    }

    /// `ScopePush` (`I168`): the running task enters a scope whose deadline is `nanos`
    /// nanoseconds from now on the program's clock (none if negative), abandoning the blocking
    /// operations of the host under it if `abandon` (`docs/spec/tasks.md` 5.1). Returns the
    /// scope's number, which `ScopeCancel` takes until the scope is left.
    pub(super) fn scope_push(&mut self, nanos: i64, abandon: bool) -> Result<i64, RtError> {
        let (deadline, limit) = match u64::try_from(nanos) {
            Ok(n) => {
                let now = self.clock.mono(&mut self.host)? as u64;
                (Some(now.saturating_add(n)), n)
            }
            Err(_) => (None, 0),
        };
        let parent = Rc::clone(&self.task.cold.scope);
        self.sched.last_scope += 1;
        let id = self.sched.last_scope;
        let scope = Rc::new(Scope {
            id,
            deadline,
            limit,
            abandon,
            mark: Cell::new(None),
            parent: Some(parent),
        });
        self.sched.scopes.insert(id, Rc::clone(&scope));
        self.task.cold.scope = scope;
        self.scope_changed();
        Ok(id)
    }

    /// `TaskStat(2)` (`I172`): the nanoseconds from now to the first deadline of the running
    /// task's chain (0 once it passed), or -1 if the chain has none (`TTask.TryGetTimeRemaining`;
    /// `docs/spec/tasks.md` 5.1). Marks of a cancellation are not looked at.
    pub(super) fn scope_remaining(&mut self) -> Result<i64, RtError> {
        let mut first: Option<u64> = None;
        let mut s = Some(&self.task.cold.scope);
        while let Some(sc) = s {
            if let Some(d) = sc.deadline {
                first = Some(first.map_or(d, |m| m.min(d)));
            }
            s = sc.parent.as_ref();
        }
        let Some(at) = first else {
            return Ok(-1);
        };
        let now = self.clock.mono(&mut self.host)? as u64;
        Ok(i64::try_from(at.saturating_sub(now)).unwrap_or(i64::MAX))
    }

    /// The running task's innermost scope changed (or another task runs): a scope with a
    /// deadline keeps the host from doing its calls at once, so that the deadline can stop the
    /// wait even with no other task (`docs/spec/tasks.md` 3).
    pub(super) fn scope_changed(&mut self) {
        let mut scope = Some(&self.task.cold.scope);
        let mut timed = false;
        while let Some(s) = scope {
            if s.deadline.is_some() {
                timed = true;
                break;
            }
            scope = s.parent.as_ref();
        }
        self.sched.deadline_scope = timed;
        self.sched.update_inline();
    }

    /// `ScopePop` (`I169`): the running task leaves its innermost scope.
    pub(super) fn scope_pop(&mut self) -> Result<(), String> {
        if Rc::ptr_eq(&self.task.cold.scope, &self.task.cold.root) {
            return Err("`ScopePop` of the root scope".into());
        }
        self.sched.scopes.remove(&self.task.cold.scope.id);
        let parent = self.task.cold.scope.parent.clone();
        self.task.cold.scope = parent.expect("a scope above the root has a parent");
        self.scope_changed();
        Ok(())
    }

    /// The scope a task `TaskSpawn` starts (`I155`) starts under (`docs/spec/tasks.md` 5.1,
    /// 6.1), as `parent` says: 0, none (detached); -1, the running task's innermost scope; a
    /// scope's number (a task group's), the running task's innermost scope if it is under that
    /// one, otherwise that one.
    pub(super) fn spawn_scope(&self, parent: i64) -> Rc<Scope> {
        let current = &self.task.cold.scope;
        let under = match parent {
            0 => None,
            -1 => Some(Rc::clone(current)),
            n => match self.sched.scopes.get(&n) {
                Some(group) if !current.is_under(group) => Some(Rc::clone(group)),
                _ => Some(Rc::clone(current)),
            },
        };
        let root = Scope::root(under);
        if self.sched.main_end.is_some()
            || self.sched.halting
            || self.sched.isolate_canceled
            || self.sched.interrupt.is_some()
        {
            // Started once the tasks were canceled to end the program (or the isolate): canceled
            // too, detached or not (`docs/spec/tasks.md` 8.1, `docs/spec/isolates.md` 12.6)
            root.mark.set(Some(self.end_cause()));
        }
        root
    }

    /// `ScopeCancel` (`I173`): marks the scope numbered `id` canceled and wakes the tasks waiting
    /// under it (`docs/spec/tasks.md` 6.1). Returns whether the scope is still entered.
    pub(super) fn scope_cancel(&mut self, id: i64) -> bool {
        let Some(scope) = self.sched.scopes.get(&id).cloned() else {
            return false;
        };
        if scope.mark.get().is_none() {
            scope.mark.set(Some(Cause::Canceled));
        }
        self.wake_under(&scope);
        true
    }

    /// Why the tasks are canceled when the program (or the isolate) ends: for the signal that
    /// interrupts it, if any (`docs/spec/tasks.md` 8.1).
    fn end_cause(&self) -> Cause {
        self.sched
            .interrupt
            .map_or(Cause::Canceled, Cause::Interrupted)
    }

    /// Cancels every task but the program task after `<main>` (`docs/spec/tasks.md` 8.1, 8.2):
    /// marks their root scopes canceled and wakes those waiting.
    pub(super) fn cancel_all(&mut self) {
        let cause = self.end_cause();
        for id in self.sched.tasks_where(|s| s != TaskState::Done) {
            let root = if id == self.sched.current {
                Rc::clone(&self.task.cold.root)
            } else {
                Rc::clone(&self.sched.parked_mut(id).cold.root)
            };
            if root.mark.get().is_none() {
                root.mark.set(Some(cause));
            }
        }
        for id in self.sched.tasks_where(waits_cancelably) {
            if id != self.sched.current && self.find_cause_parked(id).cause.is_some() {
                self.sched.make_ready(id);
            }
        }
        // Canceled from outside while the isolate waits (`docs/spec/isolates.md` 12.6, 13.3):
        // the task that last ran waits too
        let current = self.sched.current;
        if self.sched.state(current).is_some_and(waits_cancelably)
            && self.find_cause_current().cause.is_some()
        {
            self.sched.make_ready(current);
        }
        debug_assert!(self.sched.state(PROGRAM_TASK).is_some());
    }

    /// `TaskCancel` (`I170`): marks the root scope of the task `id` canceled and wakes the tasks
    /// waiting under it (`docs/spec/tasks.md` 5.2). Returns whether the task was still running
    /// (a finished task is left as it is).
    pub(super) fn cancel_task(&mut self, id: TaskId) -> bool {
        let root = match self.sched.state(id) {
            None | Some(TaskState::Done) => return false,
            Some(_) if id == self.sched.current => Rc::clone(&self.task.cold.root),
            Some(_) => Rc::clone(&self.sched.parked_mut(id).cold.root),
        };
        if root.mark.get().is_none() {
            root.mark.set(Some(Cause::Canceled));
        }
        // Held only by the task's own `scope` and `root` (and this clone): no other scope, task
        // or remembered exception is under it, so only the task itself can be woken (canceling
        // many tasks one by one does not look at every task each time)
        if Rc::strong_count(&root) <= 3 {
            if id != self.sched.current
                && self.sched.state(id).is_some_and(waits_cancelably)
                && self.find_cause_parked(id).cause.is_some()
            {
                self.sched.make_ready(id);
            }
            return true;
        }
        self.wake_under(&root);
        true
    }

    /// Wakes the tasks waiting under `scope` that would raise when they look at their chain.
    fn wake_under(&mut self, scope: &Rc<Scope>) {
        let waiting = self.sched.tasks_where(waits_cancelably);
        for id in waiting {
            if id == self.sched.current {
                continue;
            }
            let under = self.sched.parked_mut(id).cold.scope.is_under(scope);
            if under && self.find_cause_parked(id).cause.is_some() {
                self.sched.make_ready(id);
            }
        }
    }

    /// `TaskCheckCanceled` (`I171`): the exception of the running task's chain, if any
    /// (`docs/spec/tasks.md` 5.3).
    pub(super) fn check_canceled(&mut self) -> Result<(), RtError> {
        self.wait_check().map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The time limit of `ETimeoutError`'s message: whole milliseconds as they are, a fraction
    // without trailing zeros (`docs/spec/stdlib/Puy.Tasks/README.md` 4).
    #[test]
    fn time_limit_in_milliseconds() {
        for (nanos, text) in [
            (5_000_000_000, "5000"),
            (0, "0"),
            (250_000, "0.25"),
            (1_500_000, "1.5"),
            (100, "0.0001"),
        ] {
            assert_eq!(millis_text(nanos), text, "{nanos}");
        }
    }
}
