//! How the tasks end with the program (`docs/spec/tasks.md` chapter 8), and the report of what
//! each task does (9.3).
//!
//! When `<main>` ends (or `Halt` runs in a task other than the program task), every other task is
//! canceled (`cancel.rs`) and runs on until it finishes; the program finishes after the last one.
//! From then on, a grace period runs on the host's monotonic clock (real time, whatever the
//! program's clock): past it, the tasks still left are reported and the program ends without its
//! finishing stage. The time is one of the times the runtime wakes the isolate at
//! ([`Isolate::next_timer`]), and is looked at whenever `run` starts.

use super::report::{ShutdownReport, TaskReport};
use super::task::{TaskId, TaskState, TokenWait};
use super::{ExceptionReport, ExitKind, ExitStatus, Isolate, Phase, RunOutcome, exc};

impl Isolate {
    /// Whether the program's code runs (`<init>`, `<main>`): a task can be started only then
    /// (`docs/spec/tasks.md` 4).
    pub(super) fn runs_program(&self) -> bool {
        matches!(self.phase, Phase::Init(_) | Phase::Main)
    }

    /// Whether the program is ending (its tasks were canceled for it) and has not reached its
    /// finishing stage.
    fn ends_program(&self) -> bool {
        !matches!(
            self.phase,
            Phase::Done | Phase::Finishing | Phase::Fini(_) | Phase::Ended
        ) && (self.sched.main_end.is_some()
            || self.sched.halting
            || self.sched.interrupt.is_some()
            || self.link.draining.is_some())
    }

    /// Whether `report` is of `EInterrupted` (`System.SysUtils`'s).
    pub(super) fn is_interrupted_error(&self, report: &ExceptionReport) -> bool {
        self.stdlib_class(exc::INTERRUPTED)
            .is_ok_and(|c| report.class_types.first() == Some(&c))
    }

    /// Whether `report` is of `ECanceledError` (`System.SysUtils`'s, not a class of the same
    /// name).
    pub(super) fn is_canceled_error(&self, report: &ExceptionReport) -> bool {
        self.stdlib_class(exc::CANCELED)
            .is_ok_and(|c| report.class_types.first() == Some(&c))
    }

    /// The tasks were canceled to end the program: the grace period starts, unless it already
    /// did, it has no limit (`Duration::MAX`), or the host has no clock. A grace period of zero
    /// is over at once (the tasks are not waited for).
    pub(super) fn start_grace(&mut self) {
        if self.sched.grace_due.is_some() || self.sched.grace == std::time::Duration::MAX {
            return;
        }
        let Some(now) = self
            .host
            .clock
            .as_mut()
            .and_then(|c| c.monotonic_nanos().ok())
        else {
            return;
        };
        let grace = u64::try_from(self.sched.grace.as_nanos()).unwrap_or(u64::MAX);
        self.sched.grace_due = Some(now.saturating_add(grace));
    }

    /// Past the grace period: the program ends with the report of the tasks left
    /// (`docs/spec/tasks.md` 8.3).
    pub(super) fn check_grace(&mut self) -> Option<RunOutcome> {
        // A second signal ends it whether it runs or not (`docs/design/process.md` 7.1 step 4)
        let over = self.sched.grace_over && self.ends_program();
        if !over {
            let due = self.sched.grace_due?;
            let now = self.host.clock.as_mut()?.monotonic_nanos().ok()?;
            if now < due {
                return None;
            }
        }
        self.sched.grace_due = None;
        self.sched.grace_expired = true;
        let report = ShutdownReport {
            grace_ms: u64::try_from(self.sched.grace.as_millis()).unwrap_or(u64::MAX),
            tasks: self.task_reports(false),
            isolates: self.abandon_isolates(),
        };
        let kind = self
            .sched
            .main_end
            .take()
            .or_else(|| self.link.draining.take())
            .unwrap_or(ExitKind::Code(self.exit_code_byte()));
        let stdout_error = self.flush_stdout().err();
        self.phase = Phase::Done;
        let st = ExitStatus {
            kind,
            code: self.exit_code_byte(),
            stdout_error,
            leaks: Vec::new(),
            halt_exceptions: std::mem::take(&mut self.halt_exceptions),
            fini_exceptions: Vec::new(),
            halted: self.halted,
            unfinished: Some(report),
            signal: self.sched.interrupt,
        };
        self.finished = Some(st.clone());
        Some(RunOutcome::Finished(st))
    }

    /// The final `Finished` of a program that ended past the grace period: there is no
    /// finishing stage (the tasks left still hold what they hold).
    pub(super) fn end_after_grace(&mut self) -> RunOutcome {
        let mut st = self
            .finished
            .clone()
            .expect("the program ended before the finishing stage");
        st.code = st.exit_code();
        st.kind = ExitKind::Code(st.code);
        st.halt_exceptions = Vec::new();
        // An isolate the program started still gives its result to whoever waits for it
        if let Err(e) = self.place_child_result() {
            return RunOutcome::Fatal(super::VmError { message: e.message });
        }
        self.phase = Phase::Ended;
        self.finished = Some(st.clone());
        RunOutcome::Finished(st)
    }

    /// `TaskDump` (`I175`): the tasks of the isolate and what each does, as text
    /// (`docs/spec/tasks.md` 9.3). The frames of `Puy.Runtime` asking for it are left out.
    pub(super) fn task_dump(&mut self) -> String {
        self.task_reports(true)
            .iter()
            .map(|t| t.render(""))
            .collect()
    }

    /// Each live task (but the program task after `<main>`) in the order they started: what it
    /// does and where.
    pub(super) fn task_reports(&mut self, dumping: bool) -> Vec<TaskReport> {
        let ids = self.sched.tasks_where(|s| s != TaskState::Done);
        let mut order: Vec<(u64, TaskId)> =
            ids.into_iter().map(|id| (self.serial_of(id), id)).collect();
        order.sort_unstable();
        let mut out = Vec::with_capacity(order.len());
        for (serial, id) in order {
            let (state, operation) = self.state_of(id);
            let (mut stack, omitted, _) = self.task_stack(id);
            if dumping && id == self.sched.current {
                let skip = stack
                    .iter()
                    .take_while(|f| f.function.starts_with("Puy.Runtime."))
                    .count();
                stack.drain(..skip);
            }
            out.push(TaskReport {
                task: serial,
                state,
                operation,
                stack,
                omitted,
            });
        }
        out
    }

    /// What the live task `id` does, as the reports name it (`docs/spec/tasks.md` 9.3), and the
    /// host's operation it waits for.
    fn state_of(&mut self, id: TaskId) -> (&'static str, Option<String>) {
        match self.sched.state(id) {
            Some(TaskState::Timer { .. }) => ("Sleep", None),
            Some(TaskState::Host) => {
                let task = if id == self.sched.current {
                    &self.task
                } else {
                    &*self.sched.parked_mut(id)
                };
                let op = task.cold.host_wait.as_ref().map(|w| w.operation.clone());
                ("Host", op)
            }
            Some(TaskState::Token { wait, .. }) => match wait {
                // A bare token is what the channels wait on
                TokenWait::Plain => ("Channel", None),
                TokenWait::For(_) | TokenWait::Any => ("Future", None),
                TokenWait::Group => ("Group", None),
                TokenWait::Select => ("Select", None),
                TokenWait::Lock(_) => ("Lock", None),
            },
            _ => ("running", None),
        }
    }
}
