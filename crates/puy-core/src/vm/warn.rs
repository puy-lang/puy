//! Warnings the VM gives while the program runs (`docs/spec/tasks.md` chapter 10): written to
//! standard error at once (after standard output is written out), never changing the exit code.
//!
//! W0029 (`long-host-operation`, 5.5): a call of the host is watched from the time it is found
//! not done; past `IsolateConfig::long_host_operation` on the host's watch clock (real time,
//! whatever the program's clock; `clock::watch_now`), the VM warns of it once. The time to warn at
//! is one of the times the runtime wakes the isolate at ([`Isolate::next_timer`]).

use std::task::Context;
use std::time::Duration;

use puy_host::OutStream;

use super::clock::watch_now;
use super::heap::BadRef;
use super::report::{RuntimeWarning, StackFrame, WarningField};
use super::task::{PROGRAM_TASK, Start, TaskId, Watch, tasks_unit_function};
use super::{Isolate, Slot};
use crate::diagnostics::{Code, codes};
use crate::log::{LogLevel, LogTime, LogTimestamp, RUNTIME_LOGGER};

impl Isolate {
    /// W0033: a TLS stream to `server_name` does not verify certificates.
    pub(super) fn warn_tls_verification_disabled(&mut self, server_name: String) {
        if self.runtime_warning_on(Code::W(33)) {
            let (stack, omitted, serial) = self.task_stack(self.sched.current);
            self.write_warning(&tls_verification_disabled(
                server_name,
                stack,
                omitted,
                serial,
            ));
        }
    }

    /// Whether the runtime warning `code` is written: the setting `runtime-warnings` does not
    /// turn it off, and `puy.runtime` writes `Warn` (`docs/spec/tasks.md` 10.0).
    pub(super) fn runtime_warning_on(&self, code: Code) -> bool {
        self.sched.log.warnings.enabled_code(code)
            && self
                .sched
                .log
                .levels
                .enabled(LogLevel::Warn, RUNTIME_LOGGER)
    }

    /// W0043: the translation `place` (its name, with the line and column of a parse error) of
    /// the dependency package `package` cannot be used, for `why`
    /// (`docs/spec/packages.md` 10.4).
    pub(super) fn warn_package_translation(&mut self, package: &str, place: &str, why: &str) {
        let (stack, omitted, serial) = self.task_stack(self.sched.current);
        self.write_warning(&package_translation(
            package, place, why, stack, omitted, serial,
        ));
    }

    /// The time on the host's watch clock to warn of a call starting to wait now at (`None`: the
    /// warning is off, or the host has no clock).
    pub(super) fn watch_due(&mut self) -> Option<u64> {
        let limit = self.sched.long_host_operation;
        if limit.is_zero() || !self.runtime_warning_on(Code::W(29)) {
            return None;
        }
        let now = watch_now(&mut self.host)?;
        let due = now.saturating_add(u64::try_from(limit.as_nanos()).unwrap_or(u64::MAX));
        self.sched.watch_due = Some(self.sched.watch_due.map_or(due, |d| d.min(due)));
        Some(due)
    }

    /// The running task waits again for a call that was held (`ext_log.rs`): its time to warn at is
    /// one to wake at again.
    pub(super) fn watch_again(&mut self) {
        let watch = self
            .task
            .cold
            .host_wait
            .as_ref()
            .and_then(|w| w.watch.as_ref());
        if let Some(due) = watch.map(|w| w.due) {
            self.sched.watch_due = Some(self.sched.watch_due.map_or(due, |d| d.min(due)));
        }
    }

    /// Warns of the calls of the host waited for past their time (W0029), once each.
    pub(super) fn check_watches(&mut self) {
        let Some(first) = self.sched.watch_due else {
            return;
        };
        let Some(now) = watch_now(&mut self.host) else {
            return;
        };
        if now < first {
            return;
        }
        let mut next: Option<u64> = None;
        for id in self.sched.tasks_where(|_| true) {
            let task = if id == self.sched.current {
                &mut self.task
            } else {
                self.sched.parked_mut(id)
            };
            if task.pending.is_none() {
                continue;
            }
            let Some(watch) = task.cold.host_wait.as_mut().map(|w| &mut w.watch) else {
                continue;
            };
            let Some(due) = watch.as_ref().map(|w| w.due) else {
                continue;
            };
            if due > now {
                next = Some(next.map_or(due, |d| d.min(due)));
                continue;
            }
            let watch = watch.take().expect("the watch just read");
            self.warn_long_operation(id, &watch);
        }
        self.sched.watch_due = next;
    }

    /// W0029 for the call `watch` of the task `id` (`docs/spec/tasks.md` 10.1).
    fn warn_long_operation(&mut self, id: TaskId, watch: &Watch) {
        let limit = self.sched.long_host_operation;
        let ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
        let mut message = format!(
            "host operation `{}` has been running for {}",
            watch.operation,
            limit_text(limit)
        );
        if let Some(t) = &watch.target {
            message.push_str(": ");
            message.push_str(t);
        }
        let (stack, omitted, serial) = self.task_stack(id);
        let w = RuntimeWarning {
            code: "W0029",
            name: "long-host-operation",
            message,
            fields: vec![
                (
                    "operation",
                    WarningField::Str(Some(watch.operation.clone())),
                ),
                ("target", WarningField::Str(watch.target.clone())),
                ("elapsed_ms", WarningField::Int(ms)),
                ("task", WarningField::Int(serial)),
            ],
            stack,
            omitted,
            exception: None,
            started: Vec::new(),
            started_by: None,
        };
        self.write_warning(&w);
    }

    /// Where the running code starts a task numbered `serial` (W0030): its frames without those
    /// of `Puy.Tasks`, or, unless `full` (a release build), the function alone.
    pub(super) fn start_of(&mut self, serial: u64, full: bool) -> Box<Start> {
        if self.sched.tasks_funcs.is_empty() {
            self.sched.tasks_funcs = self
                .module
                .funcs
                .iter()
                .map(|f| tasks_unit_function(&f.name))
                .collect();
        }
        let frames = if full {
            let mut f = self.frame_positions();
            while f
                .last()
                .is_some_and(|&(func, _)| self.is_tasks_function(func))
            {
                f.pop();
            }
            f
        } else {
            // The innermost function that is not `Puy.Tasks`'s, without reading its line
            let found = self
                .task
                .frames
                .iter()
                .rev()
                .find(|f| f.func < super::task::TASK_FN && !self.is_tasks_function(f.func));
            found.map(|f| vec![(f.func, 0)]).unwrap_or_default()
        };
        Box::new(Start {
            serial,
            frames,
            full,
        })
    }

    /// Whether the function `f` is one of `Puy.Tasks` (after [`Isolate::start_of`] made the
    /// table).
    fn is_tasks_function(&self, f: u32) -> bool {
        self.sched
            .tasks_funcs
            .get(f as usize)
            .copied()
            .unwrap_or(false)
    }

    /// `TaskUnretrieved` (`I174`): the future of the finished task `task` is let go of. Unless
    /// `x` is `nil`, the exception the task ended with was never retrieved: W0030
    /// (`docs/spec/tasks.md` 10.2).
    pub(super) fn task_unretrieved(&mut self, task: TaskId, x: Slot) -> Result<(), BadRef> {
        let start = self.sched.starts.remove(&task).or_else(|| {
            // The future went with the task's own reference to it, before the task finished
            // (the function of a future nobody kept)
            match self.sched.state(task) {
                Some(_) if task == self.sched.current => self.task.cold.start.take(),
                Some(_) => self.sched.parked_mut(task).cold.start.take(),
                None => None,
            }
        });
        if x == 0 {
            return Ok(());
        }
        let mut report = self.build_report(x, 0)?;
        // The frames of the procedure `Puy.Tasks` ran the task's function in
        while report
            .stack
            .last()
            .is_some_and(|f| f.boundary.is_none() && tasks_unit_function(&f.function))
        {
            report.stack.pop();
        }
        let serial = start.as_ref().map_or(0, |s| s.serial);
        let started = start.map_or_else(Vec::new, |s| self.start_frames(&s));
        let w = RuntimeWarning {
            code: "W0030",
            name: "unretrieved-task-exception",
            message: format!(
                "exception in task {serial} was never retrieved: {}: {}",
                report.class, report.message
            ),
            fields: vec![("task", WarningField::Int(serial))],
            stack: Vec::new(),
            omitted: 0,
            exception: Some(Box::new(report)),
            started,
            started_by: Some("task"),
        };
        self.write_warning(&w);
        Ok(())
    }

    /// The frames of where a task was started, as W0030 shows them.
    fn start_frames(&self, s: &Start) -> Vec<StackFrame> {
        if !s.full {
            return s
                .frames
                .iter()
                .map(|&(func, _)| StackFrame {
                    function: self.module.funcs[func as usize].name.clone(),
                    file: String::new(),
                    line: 0,
                    boundary: None,
                    vars: None,
                })
                .collect();
        }
        let t = self.trace_of(self.visible_of(&s.frames));
        self.stack_frames(&t)
    }

    /// The stack trace of the task `id` where it is, and its number in the reports. The frames
    /// of `Puy.Tasks` that started a task's function are left out, as at a task boundary
    /// (`docs/spec/tasks.md` 4).
    pub(super) fn task_stack(
        &mut self,
        id: TaskId,
    ) -> (Vec<super::report::StackFrame>, usize, u64) {
        let (mut t, serial) = if id == self.sched.current {
            (self.current_trace(), self.task.cold.serial)
        } else {
            // Looked at in place of the running task: only its frames are read
            let mut other = self.sched.unpark(id);
            std::mem::swap(&mut self.task, &mut other);
            let found = (self.current_trace(), self.task.cold.serial);
            std::mem::swap(&mut self.task, &mut other);
            self.sched.park(other);
            found
        };
        if id != PROGRAM_TASK {
            while t
                .frames
                .last()
                .is_some_and(|&(f, _)| tasks_unit_function(&self.module.funcs[f as usize].name))
            {
                t.frames.pop();
            }
        }
        (self.stack_frames(&t), t.omitted, serial)
    }

    /// Writes a runtime warning as a record of the log (`docs/spec/tasks.md` 10), unless the
    /// levels of the log leave out `Warn` for `puy.runtime`.
    pub(super) fn write_warning(&mut self, w: &RuntimeWarning) {
        let code = codes::warning_by_name(w.name);
        debug_assert!(
            code.is_some_and(codes::is_runtime_warning),
            "`{}` is not the name of a runtime warning",
            w.name
        );
        if !code.is_none_or(|c| self.runtime_warning_on(c)) {
            return;
        }
        let time = self.log_time();
        let record = w.to_record(time, self.task.cold.serial, self.link.number);
        let rendered = record.render(self.sched.log.format);
        self.write_warning_log(rendered.as_bytes(), &|| record.to_json_object());
    }

    /// The time of a record now, as the settings of the log write it: the program's clock (the
    /// virtual one in a test), with the offset of local time for `local`. `None` for `none`, or
    /// without a clock.
    pub(super) fn log_time(&mut self) -> Option<LogTimestamp> {
        if self.sched.log.time == LogTime::None {
            return None;
        }
        let unix_nanos = self.clock.now(&mut self.host).ok()?;
        self.log_time_at(unix_nanos)
    }

    /// The time `unix_nanos` (nanoseconds since 1970 in UTC) of a record, as the settings of the
    /// log write it: with the offset of local time at that time for `local`; `None` for `none`.
    pub(super) fn log_time_at(&mut self, unix_nanos: i64) -> Option<LogTimestamp> {
        let local = match self.sched.log.time {
            LogTime::None => return None,
            LogTime::Utc => false,
            LogTime::Local => true,
        };
        let offset = if local {
            let clock = self.host.clock.as_mut()?;
            Some(clock.local_offset(unix_nanos).ok().flatten().unwrap_or(0))
        } else {
            None
        };
        Some(LogTimestamp { unix_nanos, offset })
    }

    /// Writes a record of the log (`docs/design/logging.md` 4.2) through `LogSink::write_record`.
    pub(super) fn write_log(&mut self, bytes: &[u8]) {
        self.write_log_with(bytes, None);
    }

    /// Writes a runtime warning through `LogSink::write_runtime_warning`, which can also take
    /// the `puy.log/1` JSON object of the record.
    fn write_warning_log(&mut self, bytes: &[u8], json: &dyn Fn() -> String) {
        self.write_log_with(bytes, Some(json));
    }

    /// Writes a record (a runtime warning when `json` is given): after writing out standard
    /// output, to the host's `LogSink`, or without one to the console's standard error (dropped
    /// without a console). The isolate waits there until it is written.
    fn write_log_with(&mut self, bytes: &[u8], json: Option<&dyn Fn() -> String>) {
        self.flush_stdout().ok();
        if let Some(sink) = self.host.log.as_mut() {
            match json {
                Some(json) => sink.write_runtime_warning(bytes, json).ok(),
                None => sink.write_record(bytes).ok(),
            };
            return;
        }
        // No task runs while it waits here (and the loop below would spin for a thread)
        let fut = self.inline_now(|iso| {
            let console = iso.host.console.as_mut()?;
            Some(console.write_in_place(OutStream::Stderr, bytes))
        });
        let Some(mut fut) = fut else {
            return;
        };
        let waker = super::noop_waker();
        let mut cx = Context::from_waker(&waker);
        while fut.as_mut().poll(&mut cx).is_pending() {}
    }
}

fn tls_verification_disabled(
    server_name: String,
    stack: Vec<StackFrame>,
    omitted: usize,
    task: u64,
) -> RuntimeWarning {
    RuntimeWarning {
        code: "W0033",
        name: "tls-verification-disabled",
        message: format!("TLS certificate verification is disabled for {server_name}"),
        fields: vec![
            ("server_name", WarningField::Str(Some(server_name))),
            ("task", WarningField::Int(task)),
        ],
        stack,
        omitted,
        exception: None,
        started: Vec::new(),
        started_by: None,
    }
}

fn package_translation(
    package: &str,
    place: &str,
    why: &str,
    stack: Vec<StackFrame>,
    omitted: usize,
    task: u64,
) -> RuntimeWarning {
    RuntimeWarning {
        code: "W0043",
        name: "invalid-package-translation",
        message: format!(
            "the translation `{place}` of `{package}` cannot be used: {why}; its strings are not translated"
        ),
        fields: vec![
            ("package", WarningField::Str(Some(package.to_string()))),
            ("task", WarningField::Int(task)),
        ],
        stack,
        omitted,
        exception: None,
        started: Vec::new(),
        started_by: None,
    }
}

/// The time of W0029's message: whole seconds, or milliseconds below a second
/// (`docs/spec/tasks.md` 10.1).
fn limit_text(limit: Duration) -> String {
    if limit.as_secs() >= 1 {
        format!("{} s", limit.as_secs())
    } else {
        format!("{} ms", limit.as_millis())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::report::StackFrame;

    // The time in W0029's message: seconds without a fraction, milliseconds below a second.
    #[test]
    fn long_operation_time_text() {
        for (ms, text) in [
            (10_000, "10 s"),
            (1_500, "1 s"),
            (1_000, "1 s"),
            (500, "500 ms"),
        ] {
            assert_eq!(limit_text(Duration::from_millis(ms)), text, "{ms}");
        }
    }

    // A runtime warning is a record of `puy.runtime` at `Warn`: its own fields after `code` and
    // `name` (a missing target is `null`), the stack as an exception's in JSON and in the lines
    // after the first in text; its `task` is the record's, not a field (docs/spec/tasks.md 10).
    #[test]
    fn runtime_warning_record() {
        let w = RuntimeWarning {
            code: "W0029",
            name: "long-host-operation",
            message: "host operation `File.Read` has been running for 10 s".into(),
            fields: vec![
                ("operation", WarningField::Str(Some("File.Read".into()))),
                ("target", WarningField::Str(None)),
                ("elapsed_ms", WarningField::Int(10_000)),
                ("task", WarningField::Int(0)),
            ],
            stack: vec![StackFrame {
                function: "Hello.<main>".into(),
                file: "src/Hello.pas".into(),
                line: 20,
                boundary: None,
                vars: None,
            }],
            omitted: 0,
            exception: None,
            started: Vec::new(),
            started_by: None,
        };
        let r = w.to_record(None, 5, 0);
        assert_eq!(
            r.to_json(),
            "{\"schema\":\"puy.log/1\",\"level\":\"warn\",\"logger\":\"puy.runtime\",\"msg\":\"host operation `File.Read` has been running for 10 s\",\"task\":0,\"isolate\":0,\"code\":\"W0029\",\"name\":\"long-host-operation\",\"operation\":\"File.Read\",\"target\":null,\"elapsed_ms\":10000,\"stack\":[{\"function\":\"Hello.<main>\",\"file\":\"src/Hello.pas\",\"line\":20}],\"omitted\":0}\n"
        );
        assert_eq!(
            r.to_text(),
            "WARN  puy.runtime: host operation `File.Read` has been running for 10 s code=W0029 name=long-host-operation operation=File.Read target=null elapsed_ms=10000\n  at Hello.<main> (src/Hello.pas:20)\n"
        );
        // With a time, it starts the line
        let time = crate::log::LogTimestamp {
            unix_nanos: 1_796_119_200_123_000_000,
            offset: None,
        };
        assert!(
            w.to_record(Some(time), 0, 0)
                .to_text()
                .starts_with("2026-12-01T10:00:00.123Z WARN  puy.runtime: host operation"),
        );
    }

    fn frame(function: &str, file: &str, line: u32) -> StackFrame {
        StackFrame {
            function: function.into(),
            file: file.into(),
            line,
            boundary: None,
            vars: None,
        }
    }

    // W0030 shows the exception in place of a stack, then where the task started; in JSON the
    // exception is `puy.exception/1` without its schema and a frame of a release build has no
    // file or line (docs/spec/tasks.md 10.2).
    #[test]
    fn unretrieved_exception_warning() {
        let e = crate::vm::ExceptionReport {
            class: "EConvertError".into(),
            class_types: Vec::new(),
            message: "bad".into(),
            stack: vec![frame("Hello.Parse", "src/Hello.pas", 9)],
            omitted: 0,
            properties: Vec::new(),
            suppressed: Vec::new(),
            inner: None,
            more_nested: false,
        };
        let w = RuntimeWarning {
            code: "W0030",
            name: "unretrieved-task-exception",
            message: "exception in task 2 was never retrieved: EConvertError: bad".into(),
            fields: vec![("task", WarningField::Int(2))],
            stack: Vec::new(),
            omitted: 0,
            exception: Some(Box::new(e)),
            started: vec![frame("Hello.<main>", "", 0)],
            started_by: Some("task"),
        };
        let r = w.to_record(None, 0, 0);
        assert_eq!(
            r.to_text(),
            "WARN  puy.runtime: exception in task 2 was never retrieved: EConvertError: bad code=W0030 name=unretrieved-task-exception task=2\n  at Hello.Parse (src/Hello.pas:9)\n  task started at:\n  at Hello.<main>\n"
        );
        assert_eq!(
            r.to_json(),
            "{\"schema\":\"puy.log/1\",\"level\":\"warn\",\"logger\":\"puy.runtime\",\"msg\":\"exception in task 2 was never retrieved: EConvertError: bad\",\"task\":2,\"isolate\":0,\"code\":\"W0030\",\"name\":\"unretrieved-task-exception\",\"exception\":{\"class\":\"EConvertError\",\"message\":\"bad\",\"stack\":[{\"function\":\"Hello.Parse\",\"file\":\"src/Hello.pas\",\"line\":9}],\"omitted\":0,\"properties\":{},\"suppressed\":[],\"inner\":null},\"started\":[{\"function\":\"Hello.<main>\",\"file\":null,\"line\":null}]}\n"
        );
    }

    // W0033 reports the server name and the caller's stack, of the task that made the stream.
    #[test]
    fn tls_verification_disabled_record() {
        let warning = tls_verification_disabled(
            "localhost".into(),
            vec![frame("Main.<main>", "Main.pas", 8)],
            0,
            2,
        );
        assert_eq!(
            warning.to_record(None, 0, 1).to_json(),
            "{\"schema\":\"puy.log/1\",\"level\":\"warn\",\"logger\":\"puy.runtime\",\"msg\":\"TLS certificate verification is disabled for localhost\",\"task\":2,\"isolate\":1,\"code\":\"W0033\",\"name\":\"tls-verification-disabled\",\"server_name\":\"localhost\",\"stack\":[{\"function\":\"Main.<main>\",\"file\":\"Main.pas\",\"line\":8}],\"omitted\":0}\n"
        );
    }

    // The report of the tasks left past the grace period: one line per task and its stack, a
    // host's operation named; JSON `puy.shutdown/1` (docs/spec/tasks.md 8.3).
    #[test]
    fn shutdown_report_text_and_json() {
        use crate::vm::{ShutdownReport, TaskReport};
        let r = ShutdownReport {
            grace_ms: 3000,
            tasks: vec![
                TaskReport {
                    task: 3,
                    state: "Sleep",
                    operation: None,
                    stack: vec![frame("Hello.Poll", "src/Hello.pas", 12)],
                    omitted: 0,
                },
                TaskReport {
                    task: 5,
                    state: "Host",
                    operation: Some("Console.Write".into()),
                    stack: Vec::new(),
                    omitted: 0,
                },
            ],
            isolates: Vec::new(),
        };
        assert_eq!(
            r.render(),
            "error: 2 tasks did not finish within the 3 s grace period\n  task 3 waiting in Sleep\n    at Hello.Poll (src/Hello.pas:12)\n  task 5 waiting in Host `Console.Write`\n"
        );
        assert_eq!(
            r.to_json(),
            r#"{"schema":"puy.shutdown/1","grace_ms":3000,"tasks":[{"task":3,"state":"Sleep","operation":null,"stack":[{"function":"Hello.Poll","file":"src/Hello.pas","line":12}],"omitted":0},{"task":5,"state":"Host","operation":"Console.Write","stack":[],"omitted":0}],"isolates":[]}"#
        );
    }

    // The isolates left past the grace period follow the tasks: where each started (the
    // innermost frame in text, all of them in JSON) and the tasks it last wrote, or a line saying
    // it wrote none (docs/spec/isolates.md 13.6).
    #[test]
    fn shutdown_report_with_isolates() {
        use crate::vm::{IsolateReport, ShutdownReport, TaskReport};
        let r = ShutdownReport {
            grace_ms: 3000,
            tasks: vec![TaskReport {
                task: 3,
                state: "Sleep",
                operation: None,
                stack: vec![frame("Hello.Poll", "src/Hello.pas", 12)],
                omitted: 0,
            }],
            isolates: vec![
                IsolateReport {
                    isolate: 2,
                    name: Some("worker".into()),
                    started: vec![
                        frame("Main.<main>", "src/Main.pas", 14),
                        frame("Main.Outer", "src/Main.pas", 30),
                    ],
                    tasks: Some(vec![TaskReport {
                        task: 0,
                        state: "running",
                        operation: None,
                        stack: vec![frame("Worker.Spin", "src/Worker.pas", 20)],
                        omitted: 0,
                    }]),
                },
                IsolateReport {
                    isolate: 4,
                    name: None,
                    started: vec![frame("Main.<main>", "", 0)],
                    tasks: None,
                },
            ],
        };
        assert_eq!(
            r.render(),
            "error: 1 task and 2 isolates did not finish within the 3 s grace period\n  task 3 waiting in Sleep\n    at Hello.Poll (src/Hello.pas:12)\n  isolate 2 (`worker`) started at Main.<main> (src/Main.pas:14)\n    task 0 running\n      at Worker.Spin (src/Worker.pas:20)\n  isolate 4 started at Main.<main>\n    (no state reported)\n"
        );
        assert_eq!(
            r.to_json(),
            r#"{"schema":"puy.shutdown/1","grace_ms":3000,"tasks":[{"task":3,"state":"Sleep","operation":null,"stack":[{"function":"Hello.Poll","file":"src/Hello.pas","line":12}],"omitted":0}],"isolates":[{"isolate":2,"name":"worker","started":[{"function":"Main.<main>","file":"src/Main.pas","line":14},{"function":"Main.Outer","file":"src/Main.pas","line":30}],"tasks":[{"task":0,"state":"running","operation":null,"stack":[{"function":"Worker.Spin","file":"src/Worker.pas","line":20}],"omitted":0}]},{"isolate":4,"name":null,"started":[{"function":"Main.<main>","file":null,"line":null}],"tasks":null}]}"#
        );
        let only = ShutdownReport {
            grace_ms: 500,
            tasks: Vec::new(),
            isolates: r.isolates[1..].to_vec(),
        };
        assert_eq!(
            only.render(),
            "error: 1 isolate did not finish within the 500 ms grace period\n  isolate 4 started at Main.<main>\n    (no state reported)\n"
        );
    }

    // W0031 shows where the isolate was started in place of a stack, and is a record of that
    // isolate's program task, whatever task writes it (docs/spec/isolates.md 13.4).
    #[test]
    fn isolate_warnings() {
        let w = RuntimeWarning {
            code: "W0031",
            name: "isolate-still-running",
            message: "isolate 2 was still running when the program ended".into(),
            fields: vec![
                ("isolate", WarningField::Int(2)),
                ("isolate_name", WarningField::Str(None)),
            ],
            stack: Vec::new(),
            omitted: 0,
            exception: None,
            started: vec![frame("Main.<main>", "src/Main.pas", 30)],
            started_by: Some("isolate"),
        };
        let r = w.to_record(None, 3, 0);
        assert_eq!(
            r.to_text(),
            "WARN  puy.runtime: isolate 2 was still running when the program ended code=W0031 name=isolate-still-running isolate_name=null isolate=2\n  isolate started at:\n  at Main.<main> (src/Main.pas:30)\n"
        );
        assert_eq!(
            r.to_json(),
            "{\"schema\":\"puy.log/1\",\"level\":\"warn\",\"logger\":\"puy.runtime\",\"msg\":\"isolate 2 was still running when the program ended\",\"task\":0,\"isolate\":2,\"code\":\"W0031\",\"name\":\"isolate-still-running\",\"isolate_name\":null,\"started\":[{\"function\":\"Main.<main>\",\"file\":\"src/Main.pas\",\"line\":30}]}\n"
        );
    }
}
