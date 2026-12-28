//! The records of the log extensions write (`docs/spec/extensions.md` 5.10; `CallCtx::log`).
//!
//! An extension's function cannot run Pascal where it writes a record, but the record goes the way
//! those of `Puy.Logging` do: to the handler of the isolate, with the fields of the task's scope.
//! So it is queued, and written once the function returned, before its result gets to Pascal:
//!
//! - When the program never set a handler or a scope, the VM formats and writes it itself.
//! - Otherwise a routine of `Puy.Logging` ([`ROUTINE`]) runs above the frame of the call, as if the
//!   routine that called the function had called it next. It reads the records with the operations
//!   of `LogEmit` (`docs/spec/bytecode.md` 2.28), and the handler may wait as any other does. The
//!   result of the call is held meanwhile ([`Held`]), and goes on once the routine is done
//!   ([`Isolate::logs_written`]). A call that waits is held too: its task does not wait for it
//!   until the handler is done.

use std::collections::VecDeque;
use std::rc::Rc;
use std::task::Waker;

use puy_ext::{
    LogFields, LogLevel as ExtLevel, LogValue as ExtValue, PasError, PasRef, RefKind, Value,
};

use super::ext::CALLBACK_FN;
use super::heap::{BadRef, JobOrigin};
use super::host::Deliver;
use super::task::{Frame, HostCall, HostWait, Pending, TASK_FN, TaskId};
use super::{Isolate, PollError, RefError, Slot, Step};
use crate::log::{LogField, LogLevel, LogRecord, LogValue};

/// The routine that gives the records of extensions to the handler.
const ROUTINE: &str = "Puy.Logging.WriteExtensionRecords";

/// A record, as it was when the extension wrote it.
struct Written {
    record: puy_ext::LogRecord,
    /// The program's clock in UNIX nanoseconds (`None`: the host has no clock).
    nanos: Option<i64>,
    task: u64,
    isolate: u64,
    /// The scope of the task that wrote it (`TLogScope`), whose fields the routine adds.
    scope: Option<PasRef>,
}

/// A record laid out for the routine to read piece by piece: the level, the time, the task, the
/// isolate and the number of fields, then the kind and the bits of each (a group's bits are the
/// number of the entries after it that are in it); and the logger, the message, then the key and
/// the text of each.
#[derive(Default)]
struct Laid {
    ints: Vec<i64>,
    texts: Vec<String>,
}

/// The kinds of the fields the routine reads.
const FIELD_NULL: i64 = 0;
const FIELD_BOOL: i64 = 1;
const FIELD_INT: i64 = 2;
const FIELD_UINT: i64 = 3;
const FIELD_DOUBLE: i64 = 4;
const FIELD_TEXT: i64 = 5;
const FIELD_GROUP: i64 = 6;

impl Laid {
    fn new(w: &Written) -> Laid {
        let mut laid = Laid {
            ints: vec![
                level_of(w.record.level) as i64,
                w.nanos.unwrap_or(0),
                w.task as i64,
                w.isolate as i64,
                w.record.fields.0.len() as i64,
            ],
            texts: vec![w.record.logger.clone(), w.record.message.clone()],
        };
        laid.fields(&w.record.fields);
        laid
    }

    fn fields(&mut self, fields: &LogFields) {
        for f in &fields.0 {
            let (kind, bits) = match &f.value {
                ExtValue::Null => (FIELD_NULL, 0),
                ExtValue::Bool(b) => (FIELD_BOOL, i64::from(*b)),
                ExtValue::Int(i) => (FIELD_INT, *i),
                ExtValue::UInt(n) => (FIELD_UINT, *n as i64),
                ExtValue::Float(x) => (FIELD_DOUBLE, x.to_bits() as i64),
                ExtValue::Str(_) => (FIELD_TEXT, 0),
                ExtValue::Group(g) => (FIELD_GROUP, g.0.len() as i64),
            };
            let text = match &f.value {
                ExtValue::Str(s) => s.clone(),
                _ => String::new(),
            };
            self.ints.extend([kind, bits]);
            self.texts.extend([f.key.clone(), text]);
            if let ExtValue::Group(g) = &f.value {
                self.fields(g);
            }
        }
    }
}

/// The records one run of the routine writes, and what goes on when it is done.
struct Held {
    task: TaskId,
    /// The number of frames below the routine's.
    depth: usize,
    records: VecDeque<Written>,
    /// The record the routine writes, until it goes on to the next one.
    current: Option<Written>,
    /// That record as the routine reads it.
    reading: Laid,
    then: Then,
}

/// What a run of the routine is between.
enum Then {
    /// Nothing: the frame below goes on.
    Nothing,
    /// The result of a call goes to `deliver`. `pc` is the instruction of the call.
    Done {
        result: Result<Value, PasError>,
        deliver: Deliver,
        pc: u32,
        resume_pc: u32,
    },
    /// The task waits for the call.
    Waits {
        pending: Pending,
        wait: Option<Box<HostWait>>,
        pc: u32,
    },
}

/// The records of the log the extensions of an isolate wrote.
#[derive(Default)]
pub(super) struct ExtLog {
    /// Those not written nor given to a run of the routine yet.
    records: VecDeque<Written>,
    /// The routine, once the program set a handler or a scope.
    routine: Option<u32>,
    held: Vec<Held>,
}

impl ExtLog {
    #[inline(always)]
    pub(super) fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

fn level_of(level: ExtLevel) -> LogLevel {
    match level {
        ExtLevel::Trace => LogLevel::Trace,
        ExtLevel::Debug => LogLevel::Debug,
        ExtLevel::Info => LogLevel::Info,
        ExtLevel::Warn => LogLevel::Warn,
        ExtLevel::Error => LogLevel::Error,
    }
}

pub(super) fn fields_of(fields: LogFields) -> Vec<LogField> {
    let value = |v| match v {
        ExtValue::Null => LogValue::Null,
        ExtValue::Bool(b) => LogValue::Bool(b),
        ExtValue::Int(i) => LogValue::Int(i),
        ExtValue::UInt(n) => LogValue::UInt(n),
        ExtValue::Float(x) => LogValue::Float(x),
        ExtValue::Str(s) => LogValue::Str(s),
        ExtValue::Group(g) => LogValue::Group(fields_of(g)),
    };
    fields
        .0
        .into_iter()
        .map(|f| LogField::new(f.key, value(f.value)))
        .collect()
}

impl Isolate {
    pub(super) fn ext_log_enabled(&self, level: ExtLevel, logger: &str) -> bool {
        self.sched.log.levels.enabled(level_of(level), logger)
    }

    /// Queues a record an extension wrote.
    pub(super) fn ext_log(&mut self, record: puy_ext::LogRecord) {
        let nanos = self.clock.now(&mut self.host).ok();
        let scope = self.log_scope().and_then(|s| {
            self.heap.add_ref(s).ok()?;
            let queue = Rc::clone(&self.ext.queue);
            Some(PasRef::from_raw(s, RefKind::Object, 0, queue))
        });
        self.ext.log.records.push_back(Written {
            record,
            nanos,
            task: self.task.cold.serial,
            isolate: self.link.number,
            scope,
        });
        self.ext.queue.set_logs(true);
    }

    fn take_logs(&mut self) -> VecDeque<Written> {
        self.ext.queue.set_logs(false);
        std::mem::take(&mut self.ext.log.records)
    }

    /// Writes the records queued without the handler: there is none, or no Pascal runs any more.
    pub(super) fn write_ext_logs(&mut self) {
        if !self.ext.log.is_empty() {
            let records = self.take_logs();
            self.write_records(records);
        }
    }

    fn write_records(&mut self, records: VecDeque<Written>) {
        for w in records {
            let record = LogRecord {
                time: w.nanos.and_then(|n| self.log_time_at(n)),
                level: level_of(w.record.level),
                logger: w.record.logger,
                message: w.record.message,
                task: w.task,
                isolate: w.isolate,
                fields: fields_of(w.record.fields),
                trailer: String::new(),
            };
            let text = record.render(self.sched.log.format);
            self.write_log(text.as_bytes());
        }
    }

    // ---- The operations of `LogEmit` the routine uses ----

    /// The program sets a handler or a scope: from now on the records go through the routine.
    pub(super) fn ext_log_hook(&mut self) {
        if self.ext.log.routine.is_none() {
            self.ext.log.routine = self
                .module
                .funcs
                .iter()
                .position(|f| f.name == ROUTINE)
                .map(|i| i as u32);
        }
    }

    /// The run of the routine that calls one of the operations below: the running task's last. (One
    /// that a handler of it is in calls none meanwhile.)
    fn ext_log_run(&mut self) -> Result<&mut Held, RefError> {
        let task = self.sched.current;
        let run = self.ext.log.held.iter_mut().rfind(|h| h.task == task);
        run.ok_or_else(|| {
            BadRef {
                message: "`LogEmit` of a record of an extension outside its routine".into(),
            }
            .into()
        })
    }

    /// Goes on to the next record: whether there is one.
    pub(super) fn ext_log_next(&mut self) -> Result<bool, RefError> {
        let run = self.ext_log_run()?;
        run.current = run.records.pop_front();
        run.reading = run.current.as_ref().map(Laid::new).unwrap_or_default();
        Ok(run.current.is_some())
    }

    /// The scope of the record (0: none), which the record keeps.
    pub(super) fn ext_log_scope(&mut self) -> Result<Slot, RefError> {
        let run = self.ext_log_run()?;
        let scope = run.current.as_ref().and_then(|w| w.scope.as_ref());
        Ok(scope.map_or(0, |s| s.raw().0))
    }

    /// The number at `i` of the record ([`Laid`]).
    pub(super) fn ext_log_int(&mut self, i: i64) -> Result<i64, RefError> {
        let run = self.ext_log_run()?;
        let found = usize::try_from(i)
            .ok()
            .and_then(|i| run.reading.ints.get(i));
        found.copied().ok_or_else(|| past_the_end(i))
    }

    /// The text at `i` of the record ([`Laid`]).
    pub(super) fn ext_log_text(&mut self, i: i64) -> Result<String, RefError> {
        let run = self.ext_log_run()?;
        let found = usize::try_from(i)
            .ok()
            .and_then(|i| run.reading.texts.get_mut(i));
        found.map(std::mem::take).ok_or_else(|| past_the_end(i))
    }

    // ---- Running the routine ----

    /// Enters the routine above the top frame, which goes on at `next`, to write the records
    /// queued; then `then`. Without the routine, or without room for it, the records are written
    /// here and `then` is given back.
    fn enter_log_routine(&mut self, next: u32, then: Then) -> Option<Then> {
        let Some(f) = self.ext.log.routine else {
            self.write_ext_logs();
            return Some(then);
        };
        let (task, depth) = (self.sched.current, self.task.frames.len());
        let base = self.frame_top();
        let mut budget = u32::MAX;
        match self.enter_call(f, base, base as u32, false, next as usize, &mut budget) {
            Step::Continue => {}
            // No room for the frame: the same as without a handler
            _ => {
                self.write_ext_logs();
                return Some(then);
            }
        }
        self.drop_held(|h| h.task == task && h.depth >= depth);
        if matches!(then, Then::Waits { .. }) {
            self.sched.call_held(task);
        }
        let records = self.take_logs();
        self.ext.log.held.push(Held {
            task,
            depth,
            records,
            current: None,
            reading: Laid::default(),
            then,
        });
        None
    }

    /// Forgets the runs of the routine that `Halt` or the end of a task cut short; the records
    /// left are written without the handler.
    fn drop_held(&mut self, gone: impl Fn(&Held) -> bool) {
        let mut i = 0;
        while i < self.ext.log.held.len() {
            if !gone(&self.ext.log.held[i]) {
                i += 1;
                continue;
            }
            let held = self.ext.log.held.remove(i);
            if matches!(held.then, Then::Waits { .. }) {
                self.sched.call_let_go(held.task);
            }
            self.write_records(held.records);
        }
    }

    /// [`Isolate::drop_held`] of those of the running task whose routine is not among its frames any
    /// more.
    pub(super) fn drop_dead_logs(&mut self) {
        if self.ext.log.held.is_empty() {
            return;
        }
        let (task, routine) = (self.sched.current, self.ext.log.routine);
        let frames: Vec<u32> = self.task.frames.iter().map(|f| f.func).collect();
        self.drop_held(|h| h.task == task && frames.get(h.depth).copied() != routine);
    }

    /// The task `id` finished.
    pub(super) fn drop_task_logs(&mut self, id: TaskId) {
        if !self.ext.log.held.is_empty() {
            self.drop_held(|h| h.task == id);
        }
    }

    /// No task goes on any more: forgets every run of the routine.
    pub(super) fn drop_all_held(&mut self) {
        self.drop_held(|_| true);
    }

    /// No Pascal runs any more: writes every record left.
    pub(super) fn drop_held_logs(&mut self) {
        self.drop_all_held();
        self.write_ext_logs();
    }

    /// The result `result` of a call that wrote records, which goes to `deliver` and on at
    /// `resume_pc`: held until they are written, or given back once they are (a fatal error, after
    /// which no Pascal runs, or a program without a handler).
    pub(super) fn hold_result(
        &mut self,
        result: Result<Value, PasError>,
        deliver: Deliver,
        resume_pc: u32,
    ) -> Option<Result<Value, PasError>> {
        if matches!(result, Err(PasError::Fatal { .. })) {
            self.write_ext_logs();
            return Some(result);
        }
        let then = Then::Done {
            result,
            deliver,
            pc: self.top_pc(),
            resume_pc,
        };
        match self.enter_log_routine(resume_pc, then)? {
            Then::Done { result, .. } => Some(result),
            _ => unreachable!("given back as it was"),
        }
    }

    /// The call the running task is to wait for wrote records: holds it until they are written
    /// (`false`: they are, and the task waits). What the poll let go of comes first: run by the
    /// routine, a destructor would keep the call waiting (`docs/spec/extensions.md` 5.4).
    pub(super) fn hold_pending(&mut self) -> Result<bool, BadRef> {
        self.let_go_waiting()?;
        let pending = self.task.pending.take().expect("a call is pending");
        let next = pending.resume_pc;
        let foreign = matches!(pending.call, HostCall::Foreign(_));
        let mut wait = self.task.cold.host_wait.take();
        // Polled with the task's own `Waker` until now, whose wakes are not told from others: it is
        // polled again once the records are written, a call that may write more with one of its own
        let shared = wait.as_mut().filter(|w| w.waker.is_none());
        let again = shared.is_some();
        if let Some(w) = shared.filter(|_| foreign) {
            w.waker = self.new_call_waker(&pending.call);
        }
        let then = Then::Waits {
            pending,
            wait,
            pc: self.top_pc(),
        };
        match self.enter_log_routine(next, then) {
            None => {
                if again {
                    self.sched.wake_held(self.sched.current);
                }
                Ok(true)
            }
            Some(Then::Waits { pending, wait, .. }) => {
                self.task.pending = Some(pending);
                self.task.cold.host_wait = wait;
                Ok(false)
            }
            Some(_) => unreachable!("given back as it was"),
        }
    }

    /// Writes the records of a function that is about to call back: the handler runs in a callback
    /// of its own, and cannot wait (`docs/spec/extensions.md` 5.2).
    pub(super) fn write_logs_in_call(&mut self) {
        if self.ext.log.routine.is_none() {
            return self.write_ext_logs();
        }
        let base = self.frame_top();
        if self.grow_regs(base + 1).is_err() {
            return self.write_ext_logs();
        }
        self.task.regs[base] = 0;
        let depth = self.task.frames.len();
        self.task.frames.push(Frame {
            func: CALLBACK_FN,
            base: base as u32,
            pc: 0,
            ret_reg: 1,
        });
        if self.enter_log_routine(0, Then::Nothing).is_some() {
            self.task.frames.truncate(depth);
            return;
        }
        self.run_nested_call(depth);
    }

    /// The records that no call wrote for its result: of the releases of instances and waits, and
    /// of calls polled after their task gave them up. Written where the running routine is about to
    /// go on; later, when it is not one (a boundary, a destruction). In a handler too, by a run of the
    /// routine of its own, which finds the task in the handler and writes them without it.
    pub(super) fn write_stray_logs(&mut self) {
        let Some(fr) = self.task.frames.last().copied() else {
            return;
        };
        self.drop_dead_logs();
        let task = self.sched.current;
        let frames = self.task.frames.len();
        if let Some(i) = self.ext.log.held.iter().rposition(|h| h.task == task)
            && self.ext.log.held[i].depth + 1 == frames
        {
            // The routine is about to go on itself: they follow its records
            let records = self.take_logs();
            self.ext.log.held[i].records.extend(records);
            return;
        }
        // Not in front of a release job of this frame: what it destroys may write more. (The jobs
        // below are of the frames below, as while a destructor runs.)
        let depth = frames as u32;
        let job = self.heap.top_job();
        let busy = job.is_some_and(|(o, d)| o == JobOrigin::Open || d >= depth);
        if self.ext.log.routine.is_some() && (fr.func >= TASK_FN || busy) {
            return;
        }
        let _nothing = self.enter_log_routine(fr.pc, Then::Nothing);
    }

    /// The routine wrote its records ([`Step::LogsWritten`]): its frames are taken off (that of the
    /// operation's caller may be on top), and what it was between goes on.
    pub(super) fn logs_written(&mut self) -> Step {
        let task = self.sched.current;
        let Some(i) = self.ext.log.held.iter().rposition(|h| h.task == task) else {
            return Step::Fatal("the end of the log's routine outside it".into());
        };
        let mut held = self.ext.log.held.remove(i);
        // It ended early (no memory to read a record): the rest without the handler
        if let Some(w) = held.current.take() {
            held.records.push_front(w);
        }
        self.write_records(std::mem::take(&mut held.records));
        while self.task.frames.len() > held.depth {
            let fr = *self.task.frames.last().expect("more frames than below");
            if let Err(e) = self.release_frame(&fr) {
                return Step::Fatal(e.message);
            }
            self.task.frames.pop();
        }
        match held.then {
            Then::Nothing => Step::Continue,
            Then::Done {
                result,
                deliver,
                pc,
                resume_pc,
            } => {
                self.set_pc(pc);
                self.host_done(result, deliver, resume_pc)
            }
            Then::Waits { pending, wait, pc } => {
                self.set_pc(pc);
                self.task.pending = Some(pending);
                self.task.cold.host_wait = wait;
                self.watch_again();
                if !self.sched.call_let_go(task) {
                    return Step::Waiting;
                }
                // Woken while it was held
                match self.poll_pending() {
                    Ok(true) => Step::Continue,
                    Ok(false) => Step::Waiting,
                    Err(e) => poll_step(e),
                }
            }
        }
    }

    /// The `Waker` of its own that `call`, a new call, is polled with, when a poll may write records
    /// that go through the routine: a wake of the call while it is held is then told from one of
    /// what the handler waits for. `None`: the task's.
    pub(super) fn new_call_waker(&self, call: &HostCall) -> Option<Waker> {
        self.ext.log.routine?;
        matches!(call, HostCall::Foreign(_)).then(|| self.sched.call_waker(self.sched.current))
    }

    /// The `Waker` the call the running task waits for is polled with.
    pub(super) fn waker_of_call(&self) -> Waker {
        let own = self.task.cold.host_wait.as_ref().map(|w| &w.waker);
        own.and_then(Option::as_ref)
            .unwrap_or(&self.task.cold.waker)
            .clone()
    }

    fn top_pc(&self) -> u32 {
        self.task.frames.last().map_or(0, |fr| fr.pc)
    }
}

/// A failure of polling a call as the step that raises it.
pub(super) fn poll_step(e: PollError) -> Step {
    match e {
        PollError::Rt(e) => Step::Error(e),
        PollError::Throw(x) => Step::Throw(x),
        PollError::Halt => Step::Halt(None),
        PollError::Fatal(e) => Step::Fatal(e.message),
    }
}

fn past_the_end(i: i64) -> RefError {
    BadRef {
        message: format!("`LogEmit` of piece {i} of a record of an extension"),
    }
    .into()
}
