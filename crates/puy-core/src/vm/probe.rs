//! The probe of an isolate: what the instrumented execution loop shows it
//! (`docs/design/instrumentation.md` 3.1, 3.9). `Isolate::run_loop` runs the loop compiled with
//! the calls below only in an isolate that has a probe; the other one is as if this module did
//! not exist.
//!
//! The probe is told no call and no return: it finds them from what changed since it last looked.
//! It looks at the frames whenever the loop reads the top one again (`frames`), and at the
//! position of every instruction (`instruction`). It counts the calls of each function; for the
//! coverage (`docs/spec/test.md` 16), the runs of each instruction of the measured ones; and, when
//! the runtime gives it a clock ([`ProbeTotals::profile`]), adds the time that passed since it
//! last looked to the functions it last saw (3.3), and, told when a task starts to wait and when it
//! goes on, the time between to where it waited (3.4). A probe that traces
//! ([`ProbeTotals::trace`]) writes the calls it finds and what it is told as they happen
//! (`trace.rs`; 3.5), and may follow the reference counts of some instances (`refs.rs`; 3.6).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::display::Memory;
use super::profile::{CallTree, Profile, ROOT, Waits};
use super::refs::RefWatch;
use super::task::{Frame, TASK_FN};
use super::trace::{TraceOptions, TraceRun, TraceSink, Tracing};
use super::vardump;
use super::{Slot, VerifiedModule};
use crate::bytecode::{Function, Module};

/// `Seen::inline`, and an entry of the tables of [`inline_positions`]: no inlined call.
const NO_INLINE: u32 = u32::MAX;

/// `Seen::path`: not looked up yet.
const NO_PATH: u32 = u32::MAX;

/// What the probes of the isolates of one program add up to, by the indexes of its module. Given
/// to the root isolate ([`super::IsolateConfig::probe`]); the isolates it starts share it.
#[derive(Debug)]
pub struct ProbeTotals {
    module: Arc<Module>,
    /// [`inline_positions`] of each function.
    inlines: Arc<[Box<[u32]>]>,
    /// By function: how many times each of its instructions ran is counted too.
    /// Empty: of none.
    measured: Arc<[bool]>,
    /// Milliseconds that the runtime moves forward, by which the functions are profiled.
    /// `None`: the functions are not profiled.
    clock: Option<Arc<AtomicU64>>,
    /// The program is traced.
    trace: Option<TraceRun>,
    counted: Mutex<Counted>,
    /// The probes that have not added their counts yet.
    running: AtomicUsize,
}

#[derive(Debug)]
struct Counted {
    counts: ProbeCounts,
    /// The milliseconds spent and waited in each call path.
    times: CallTree,
    waits: Waits,
}

/// What the probes counted.
#[derive(Debug, Clone, Default)]
pub struct ProbeCounts {
    /// How many times each function was called, by its index.
    pub calls: Vec<u64>,
    /// By function, how many times the instruction at each word position ran. Empty for a
    /// function that did not run or whose instructions are not counted.
    pub words: Vec<Vec<u64>>,
}

impl ProbeCounts {
    /// Adds the counts of another run of the same module.
    pub fn add(&mut self, other: &ProbeCounts) {
        self.add_parts(&other.calls, &other.words);
    }

    /// Adds the calls and the runs of the instructions, both by function.
    fn add_parts<T: Copy + Into<u64>>(&mut self, calls: &[u64], words: &[impl AsRef<[T]>]) {
        add_all(&mut self.calls, calls);
        if self.words.len() < words.len() {
            self.words.resize_with(words.len(), Vec::new);
        }
        for (sum, n) in self.words.iter_mut().zip(words) {
            add_all(sum, n.as_ref());
        }
    }
}

/// Adds each of `counts` to the one of `sums` in its place, `sums` made as long.
fn add_all<T: Copy + Into<u64>>(sums: &mut Vec<u64>, counts: &[T]) {
    if sums.len() < counts.len() {
        sums.resize(counts.len(), 0);
    }
    for (sum, &n) in sums.iter_mut().zip(counts) {
        *sum += n.into();
    }
}

impl ProbeTotals {
    /// Counts the calls only.
    pub fn new(module: &VerifiedModule) -> Arc<ProbeTotals> {
        Self::counting(module, Vec::new())
    }

    /// Counts the calls, and measures the time of the functions by `clock`: milliseconds that
    /// another thread moves forward while the program runs (this crate has no threads).
    pub fn profile(module: &VerifiedModule, clock: Arc<AtomicU64>) -> Arc<ProbeTotals> {
        Self::of_module(module, Vec::new(), Some(clock), None)
    }

    /// Counts the calls, and how many times each instruction of the functions marked in
    /// `measured` (by their index) runs.
    pub fn counting(module: &VerifiedModule, measured: Vec<bool>) -> Arc<ProbeTotals> {
        Self::of_module(module, measured, None, None)
    }

    /// Writes what `options` ask for to `sink` as it happens (`docs/spec/trace.md`).
    pub fn trace(
        module: &VerifiedModule,
        options: TraceOptions,
        sink: Arc<dyn TraceSink>,
    ) -> Arc<ProbeTotals> {
        let run = TraceRun::new(&module.0, options, sink);
        Self::of_module(module, Vec::new(), None, Some(run))
    }

    /// The names of the options of the trace that no function of the module is of.
    pub fn unmatched_trace_names(&self) -> &[String] {
        self.trace.as_ref().map_or(&[], TraceRun::unmatched)
    }

    /// The names of `--trace-refs` that no class of the module is of.
    pub fn unmatched_trace_classes(&self) -> &[String] {
        let trace = self.trace.as_ref();
        trace.map_or(&[], TraceRun::unmatched_classes)
    }

    /// The trace is to have the values of the arguments and the results, which the module was not
    /// compiled for.
    pub fn trace_lacks_values(&self) -> bool {
        self.trace.as_ref().is_some_and(TraceRun::lacks_values)
    }

    fn of_module(
        module: &VerifiedModule,
        measured: Vec<bool>,
        clock: Option<Arc<AtomicU64>>,
        trace: Option<TraceRun>,
    ) -> Arc<ProbeTotals> {
        let module = Arc::clone(&module.0);
        let inlines = module.funcs.iter().map(inline_positions).collect();
        Self::empty(module, inlines, measured.into(), clock, trace)
    }

    /// Totals of their own for another run of the module, counting the same: the tables made from
    /// the module are shared.
    pub fn for_another_run(&self) -> Arc<ProbeTotals> {
        self.another(self.trace.clone())
    }

    /// Those of a traced run of the test `name`, whose records say so, and that the worker
    /// `worker` runs it if given. `None`: nothing is traced.
    pub fn for_traced_test(&self, name: &str, worker: Option<usize>) -> Option<Arc<ProbeTotals>> {
        let trace = self.trace.as_ref()?;
        Some(self.another(Some(trace.for_test(name, worker))))
    }

    fn another(&self, trace: Option<TraceRun>) -> Arc<ProbeTotals> {
        Self::empty(
            Arc::clone(&self.module),
            Arc::clone(&self.inlines),
            Arc::clone(&self.measured),
            self.clock.clone(),
            trace,
        )
    }

    fn empty(
        module: Arc<Module>,
        inlines: Arc<[Box<[u32]>]>,
        measured: Arc<[bool]>,
        clock: Option<Arc<AtomicU64>>,
        trace: Option<TraceRun>,
    ) -> Arc<ProbeTotals> {
        Arc::new(ProbeTotals {
            inlines,
            measured,
            clock,
            trace,
            counted: Mutex::new(Counted {
                counts: ProbeCounts {
                    calls: vec![0; module.funcs.len()],
                    words: Vec::new(),
                },
                times: CallTree::default(),
                waits: Waits::default(),
            }),
            running: AtomicUsize::new(0),
            module,
        })
    }

    /// How many times each function was called, by its index, in the isolates that have ended
    /// (each adds its own at its end, before the isolate that waits for it goes on). An inlined
    /// call counts as one of the function inlined, unless no code of it is left, or a loop with
    /// nothing else in it goes from its end straight back to its start
    /// (`docs/design/instrumentation.md` 3.1).
    pub fn calls(&self) -> Vec<u64> {
        self.lock().counts.calls.clone()
    }

    /// How many isolates have not ended: what they count is not in the totals yet.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::Acquire)
    }

    /// Everything counted in the isolates that have ended.
    pub fn counts(&self) -> ProbeCounts {
        self.lock().counts.clone()
    }

    /// The calls and the times of the isolates that have ended, by the names of the functions.
    pub fn report(&self) -> Profile {
        let counted = self.lock();
        Profile::new(
            &self.module,
            &counted.counts.calls,
            &counted.times,
            &counted.waits,
        )
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Counted> {
        self.counted.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The innermost entry of the function's inline table at each word position (`NO_INLINE`
/// outside them all), empty for a function without inlined calls.
fn inline_positions(f: &Function) -> Box<[u32]> {
    if f.inlines.is_empty() {
        return Box::default();
    }
    let mut at = vec![NO_INLINE; f.code.len()];
    // An entry comes before the entries inside it (`docs/spec/bytecode.md` 3.2)
    for (k, e) in f.inlines.iter().enumerate() {
        at[e.start as usize..e.end as usize].fill(k as u32);
    }
    at.into()
}

/// A frame as the probe last saw it.
struct Seen {
    func: u32,
    /// The innermost entry of the function's inline table the frame was in, or `NO_INLINE`.
    inline: u32,
    /// The path in `Probe::times` of the calls down to where the frame is, or `NO_PATH`. Known
    /// for the outermost frames only, up to some frame.
    path: u32,
}

/// What the probe is shown.
#[derive(Clone, Copy)]
pub(super) struct Look<'a> {
    /// The frames of the running task.
    pub frames: &'a [Frame],
    /// Where the values of the variables are.
    pub memory: Memory<'a>,
}

/// A task that waits.
struct Waiting {
    /// The clock when it started to.
    since: u64,
    /// The node in `Probe::times` of the calls it waits in.
    node: u32,
    /// The function and the line shown.
    place: (u32, u32),
}

/// What is looked at of the code that runs. One value, so that the instrumented loop tests it once
/// for each instruction whatever is measured.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Watch {
    /// Nothing: a trace without the calls, or one that stopped.
    Nothing,
    /// The frames and the instructions.
    Code,
    /// The reference counts too ([`RefWatch`]), before every instruction.
    Refs,
}

/// The probe of one isolate. Dropping it adds what it counted to the totals.
pub(super) struct Probe {
    totals: Arc<ProbeTotals>,
    /// The one of the totals, or one at rest.
    clock: Arc<AtomicU64>,
    /// The clock when the probe last looked at it.
    now: u64,
    calls: Vec<u64>,
    /// By function, the runs of the instruction at each word position (up to the largest
    /// `u32`): made when a measured function is entered first. Empty without measured functions.
    words: Vec<Box<[u32]>>,
    /// The milliseconds spent and waited in each call path.
    times: CallTree,
    waits: Waits,
    /// The tasks that wait now, by their serial numbers.
    waiting: HashMap<u64, Waiting>,
    /// The serial number of the task `seen` is of.
    task: u64,
    /// The frames of the running task as last seen, outermost first.
    seen: Vec<Seen>,
    /// `seen` of the tasks that do not run.
    parked: HashMap<u64, Vec<Seen>>,
    code: Watch,
    /// The trace has the values of the arguments and the results.
    values: bool,
    trace: Option<Box<Tracing>>,
    /// The instances whose reference counts the trace has.
    refs: Option<Box<RefWatch>>,
}

impl Probe {
    /// The probe of an isolate that runs `module`, which the totals must be of.
    pub(super) fn new(totals: &Arc<ProbeTotals>, module: &Arc<Module>) -> Box<Probe> {
        assert!(
            Arc::ptr_eq(&totals.module, module),
            "the totals of a probe are of another module"
        );
        totals.running.fetch_add(1, Ordering::Relaxed);
        let clock = totals.clock.clone().unwrap_or_default();
        let trace = totals.trace.as_ref().map(|run| Box::new(Tracing::new(run)));
        Box::new(Probe {
            code: match &trace {
                Some(t) if !t.watches_code() => Watch::Nothing,
                Some(t) if t.watched_classes().is_some() => Watch::Refs,
                _ => Watch::Code,
            },
            values: trace.as_ref().is_some_and(|t| t.shows_values()),
            refs: trace
                .as_ref()
                .and_then(|t| Some(Box::new(RefWatch::new(t.watched_classes()?)))),
            trace,
            now: clock.load(Ordering::Relaxed),
            clock,
            calls: vec![0; module.funcs.len()],
            words: vec![Box::default(); totals.measured.len()],
            times: CallTree::default(),
            waits: Waits::default(),
            waiting: HashMap::new(),
            totals: Arc::clone(totals),
            task: 0,
            seen: Vec::new(),
            parked: HashMap::new(),
        })
    }

    /// The isolate runs again: the time it did not run is no function's.
    pub(super) fn resume(&mut self) {
        self.now = self.clock.load(Ordering::Relaxed);
    }

    /// Adds the time since the probe last looked to the functions it last saw: what ran since is
    /// their last instruction, however long the host or an extension took for it. Also called
    /// before something other than those functions runs (another task, or not this isolate).
    #[inline]
    pub(super) fn look_at_clock(&mut self) {
        let now = self.clock.load(Ordering::Relaxed);
        if now != self.now {
            self.time_passed(now);
        }
    }

    #[inline(never)]
    fn time_passed(&mut self, now: u64) {
        let passed = now - std::mem::replace(&mut self.now, now);
        let node = self.node();
        self.times.add(node, passed);
    }

    /// The node in `times` of the calls down to the function that runs, as last seen.
    fn node(&mut self) -> u32 {
        let module = &self.totals.module;
        let times = &mut self.times;
        let known = self.seen.iter().rposition(|s| s.path != NO_PATH);
        let mut path = known.map_or(ROOT, |k| self.seen[k].path);
        for s in &mut self.seen[known.map_or(0, |k| k + 1)..] {
            // The boundary frames are not shown, as in a stack trace
            if s.func < TASK_FN {
                path = times.called(path, s.func);
                let f = &module.funcs[s.func as usize];
                let around: Vec<usize> = f.inlines_around(s.inline as usize).collect();
                for &k in around.iter().rev() {
                    path = times.called(path, f.inlines[k].func);
                }
            }
            s.path = path;
        }
        let running = self.seen.iter().rfind(|s| s.func < TASK_FN).map(|s| {
            let f = &module.funcs[s.func as usize];
            f.inlines.get(s.inline as usize).map_or(s.func, |e| e.func)
        });
        times.running(path, running)
    }

    /// Whether the code has to run in the instrumented loop.
    pub(super) fn watches_code(&mut self) -> bool {
        if self.watches() && self.trace.as_ref().is_some_and(|t| !t.watches_code()) {
            // The trace reached its limit: the rest runs in the plain loop
            self.code = Watch::Nothing;
        }
        self.watches()
    }

    #[inline]
    fn watches(&self) -> bool {
        self.code != Watch::Nothing
    }

    /// Whether the waits are measured or traced.
    pub(super) fn watches_waits(&self) -> bool {
        self.totals.clock.is_some() || self.trace.as_ref().is_some_and(|t| t.watches_tasks())
    }

    /// The trace, for what is told to it alone.
    pub(super) fn trace(&mut self) -> Option<&mut Tracing> {
        self.trace.as_deref_mut()
    }

    /// The running task, whose frames the probe has just looked at, waits from now on, at the
    /// line `place.1` of the function `place.0`.
    pub(super) fn wait_began(&mut self, place: Option<(u32, u32)>) {
        if let Some(trace) = &mut self.trace {
            return trace.wait_began(place);
        }
        let Some(place) = place else { return };
        let waiting = Waiting {
            since: self.now,
            node: self.node(),
            place,
        };
        self.waiting.insert(self.task, waiting);
    }

    /// The running task goes on: the wait it was in, if any, is over.
    pub(super) fn wait_over(&mut self) {
        if let Some(trace) = &mut self.trace {
            return trace.wait_over();
        }
        if let Some(w) = self.waiting.remove(&self.task) {
            let now = self.clock.load(Ordering::Relaxed);
            self.add_wait(&w, now);
        }
    }

    fn add_wait(&mut self, w: &Waiting, now: u64) {
        let ms = now - w.since;
        self.times.add_wait(w.node, ms);
        self.waits.add(w.place, ms, 1);
    }

    /// Whether the reference counts of some instances are followed: [`Probe::refs_before`] is to
    /// be told of the instructions.
    #[inline]
    pub(super) fn watches_refs(&self) -> bool {
        self.code == Watch::Refs
    }

    /// Looks at the reference counts before the instruction at `pc` of the top frame runs.
    #[inline(never)]
    pub(super) fn refs_before(&mut self, look: Look<'_>, pc: usize) {
        self.look_at_refs(look);
        if let Some(refs) = self.refs.as_mut().filter(|_| self.code == Watch::Refs) {
            refs.runs(&self.totals.module, look, pc);
        }
    }

    fn look_at_refs(&mut self, look: Look<'_>) {
        if let (true, Some(refs), Some(trace)) = (self.watches(), &mut self.refs, &mut self.trace) {
            refs.look(&self.totals.module, look, trace);
        }
    }

    /// An exception or `Halt` reached the top frame, which is at `pc`: what it holds is let go of
    /// there.
    pub(super) fn leaving(&mut self, look: Look<'_>, pc: u32) {
        self.look_at_refs(look);
        if let Some(refs) = &mut self.refs {
            refs.leaves(look, pc);
        }
    }

    /// The VM made the instance `h` ([`RefWatch::made`]).
    pub(super) fn instance_made(&mut self, h: Slot) {
        if let Some(refs) = self.refs.as_mut().filter(|_| self.code == Watch::Refs) {
            refs.made(h);
        }
    }

    /// The VM works by itself from now on, in the finishing stage ([`RefWatch::ends`]).
    pub(super) fn refs_end(&mut self, look: Look<'_>, finished: bool) {
        self.look_at_refs(look);
        if let Some(refs) = &mut self.refs {
            refs.ends(finished);
        }
    }

    /// The isolate is over.
    pub(super) fn refs_over(&mut self, look: Look<'_>) {
        if let (true, Some(mut refs), Some(trace)) =
            (self.watches(), self.refs.take(), &mut self.trace)
        {
            refs.end(&self.totals.module, look, trace);
        }
    }

    /// Another task runs, the one numbered `serial`. `ended`: the one that ran, which `look` is
    /// of, is over.
    pub(super) fn switch(&mut self, look: Look<'_>, serial: u64, ended: bool) {
        self.look_at_clock();
        self.look_at_refs(look);
        if let Some(refs) = &mut self.refs {
            refs.switch(self.task, serial, ended);
        }
        let next = self.parked.remove(&serial).unwrap_or_default();
        let prev = std::mem::replace(&mut self.seen, next);
        if !ended {
            self.parked.insert(self.task, prev);
        }
        self.task = serial;
        if let Some(trace) = &mut self.trace {
            trace.switch(serial, ended);
        }
    }

    /// Looks at the frames of the running task. Called where a boundary frame (of the destruction
    /// procedure, a callback or a task) is on top too: two calls the VM makes from one with no
    /// instruction between them differ in nothing else.
    #[inline]
    pub(super) fn frames(&mut self, look: Look<'_>) {
        self.look_at_refs(look);
        if self.frames_changed(look.frames) {
            self.update(look.frames, Some(&look.memory));
        }
    }

    /// Whether the frames are others than the probe last saw: [`Probe::update`] is to look at them.
    /// Always while the reference counts are followed ([`Probe::refs_before`]).
    #[inline]
    pub(super) fn frames_changed(&mut self, frames: &[Frame]) -> bool {
        if self.code != Watch::Code {
            return self.code == Watch::Refs;
        }
        self.look_at_clock();
        self.seen.len() != frames.len()
            || self.seen.last().map(|s| s.func) != frames.last().map(|f| f.func)
    }

    /// Looks at the frames, which changed. `memory`: where the values of the variables are, for a
    /// probe that shows them.
    #[inline(never)]
    pub(super) fn update(&mut self, frames: &[Frame], memory: Option<&Memory<'_>>) {
        self.seen.truncate(frames.len());
        // Only the top of the stack changes from one look to the next, so the frames below the
        // first one that is the same are too (and a deep recursion is not walked every time)
        while let Some(s) = self.seen.last()
            && s.func != frames[self.seen.len() - 1].func
        {
            self.seen.pop();
        }
        if let Some(trace) = &mut self.trace {
            trace.left_frames(self.seen.len(), None);
        }
        for f in &frames[self.seen.len()..] {
            if f.func < TASK_FN {
                let func = f.func as usize;
                self.calls[func] += 1;
                if self.totals.measured.get(func) == Some(&true) && self.words[func].is_empty() {
                    let len = self.totals.module.funcs[func].code.len();
                    self.words[func] = vec![0; len].into();
                }
                if let Some(trace) = &mut self.trace {
                    let module = &self.totals.module;
                    let args = || {
                        let memory = memory.filter(|_| self.values)?;
                        Some(vardump::arguments(*memory, module, f))
                    };
                    trace.enter(self.seen.len(), None, f.func, args);
                }
            }
            self.seen.push(Seen {
                func: f.func,
                inline: NO_INLINE,
                path: NO_PATH,
            });
        }
    }

    /// The instruction at `pc` of the top frame, a function's, runs next. The probe has looked at
    /// the frames.
    #[inline]
    pub(super) fn instruction(&mut self, pc: usize) {
        if !self.watches() {
            // Stopped in a callback of the function that runs (`watches_code`)
            return;
        }
        let Some(top) = self.seen.last_mut() else {
            return;
        };
        if let Some(n) = self
            .words
            .get_mut(top.func as usize)
            .and_then(|w| w.get_mut(pc))
        {
            *n = n.saturating_add(1);
        }
        let at = &self.totals.inlines[top.func as usize];
        if !at.is_empty() && at[pc] != top.inline {
            self.inline_changed(at[pc], None);
        }
    }

    /// Whether the values are read: the memory is to be shown, and [`Probe::returning`] told of
    /// the returns.
    #[inline]
    pub(super) fn shows_values(&self) -> bool {
        self.values
    }

    /// The top frame returns the register `result` (its index in the memory), by the instruction at
    /// `pc`, which runs next.
    pub(super) fn returning(&mut self, look: Look<'_>, result: usize, pc: usize) {
        if self.watches()
            && self.values
            && let (Some(trace), Some(top)) = (&mut self.trace, look.frames.last())
        {
            let module = &self.totals.module;
            let value = || vardump::returned(look.memory, module, top, result, pc);
            trace.returning(look.frames.len() - 1, value);
        }
    }

    /// An exception of the class `raised` is about to take the top frame off.
    pub(super) fn unwinding(&mut self, look: Look<'_>, raised: &str) {
        if self.watches() && self.trace.is_some() {
            self.frames(look);
            self.seen.pop();
            if let Some(trace) = &mut self.trace {
                trace.left_frames(self.seen.len(), Some(raised));
            }
        }
    }

    /// An exception of the class `raised` goes on at `pc` of the top frame, its handler.
    pub(super) fn caught(&mut self, look: Look<'_>, pc: usize, raised: &str) {
        if self.watches() && self.trace.is_some() {
            self.frames(look);
            if let Some(top) = self.seen.last() {
                let at = self.totals.inlines[top.func as usize].get(pc);
                if let Some(&to) = at.filter(|&&to| to != top.inline) {
                    self.inline_changed(to, Some(raised));
                }
            }
        }
    }

    /// The code of the top frame goes on in the inlined call `to`: enters the calls around it that
    /// are not around the one the code was in, which an exception of the class `raised` left if
    /// given.
    #[inline(never)]
    fn inline_changed(&mut self, to: u32, raised: Option<&str>) {
        let frame = self.seen.len() - 1;
        let top = &mut self.seen[frame];
        let from = std::mem::replace(&mut top.inline, to);
        top.path = NO_PATH;
        let f = &self.totals.module.funcs[top.func as usize];
        let entered = || {
            // `NO_INLINE` is no entry of the table
            f.inlines_around(to as usize)
                .take_while(|&k| !f.inlines_around(from as usize).any(|j| j == k))
        };
        for k in entered() {
            self.calls[f.inlines[k].func as usize] += 1;
        }
        if let Some(trace) = &mut self.trace {
            let around: Vec<usize> = f.inlines_around(to as usize).collect();
            trace.left_inlined(frame, &around, raised);
            let entered: Vec<usize> = entered().collect();
            for &k in entered.iter().rev() {
                trace.enter(frame, Some(k as u32), f.inlines[k].func, || None);
            }
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        // The tasks that still wait do so to the end
        let now = self.clock.load(Ordering::Relaxed);
        for w in std::mem::take(&mut self.waiting).into_values() {
            self.add_wait(&w, now);
        }
        let mut totals = self.totals.lock();
        totals.counts.add_parts::<u32>(&self.calls, &self.words);
        totals.times.merge(&self.times);
        totals.waits.merge(&self.waits);
        drop(totals);
        self.totals.running.fetch_sub(1, Ordering::Release);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use puy_ext::{
        CallCtx, CancelMode, Class as ExtClass, ExtFuture, Extension, Function as ExtFunction,
        PasError, Value, fingerprint,
    };

    use std::task::Poll;

    use super::super::tests::{compiled, run_module};
    use super::super::{ExitKind, HashSeed, Isolate, IsolateConfig, RunOutcome};
    use super::*;
    use crate::driver::{CompileOptions, test_options};
    use puy_host::HostSet;

    const AGAIN_SOURCE: &str = "unit Again;
interface
type
  TProc = reference to procedure;
  TSlow = class sealed(TRefObject)
  public
    constructor Create; native;
  end;
procedure Twice(P: TProc); native;
procedure Spend(Ms: Integer); native;
procedure SpendAround(P: TProc); native;
procedure Hold(Polls: Integer); native;
implementation
end.
";

    /// Calls its argument twice in a row, whether the first call raises or not.
    fn twice(ctx: &mut CallCtx<'_>) -> Result<Value, PasError> {
        let f = ctx.func(0)?.ok_or_else(PasError::nil_access)?;
        let first = ctx.call(&f, vec![]).is_ok();
        let second = ctx.call(&f, vec![]).is_ok();
        assert_eq!(first, second);
        Ok(Value::Nothing)
    }

    thread_local! {
        /// The clock of the profile of the test on this thread (which runs its isolates too).
        static CLOCK: Arc<AtomicU64> = Arc::default();
    }

    fn pass(ms: u64) {
        CLOCK.with(|c| c.fetch_add(ms, Ordering::Relaxed));
    }

    /// Takes as many milliseconds as its argument.
    fn spend(ctx: &mut CallCtx<'_>) -> Result<Value, PasError> {
        pass(ctx.int(0)? as u64);
        Ok(Value::Nothing)
    }

    /// Takes 1 millisecond, calls its argument, and takes 2.
    fn spend_around(ctx: &mut CallCtx<'_>) -> Result<Value, PasError> {
        let f = ctx.func(0)?.ok_or_else(PasError::nil_access)?;
        pass(1);
        ctx.call(&f, vec![])?;
        pass(2);
        Ok(Value::Nothing)
    }

    /// Waits until it is polled as many times as its argument after the call, always woken at once;
    /// if negative, for ever and never woken.
    fn hold(ctx: &mut CallCtx<'_>) -> Result<ExtFuture, PasError> {
        let mut polls = ctx.int(0)?;
        Ok(Box::pin(std::future::poll_fn(move |cx| {
            if polls == 0 {
                return Poll::Ready(Ok(Value::Nothing));
            }
            if polls > 0 {
                polls -= 1;
                cx.waker().wake_by_ref();
            }
            Poll::Pending
        })))
    }

    /// Takes 7 milliseconds to be released.
    struct Slow;

    impl Drop for Slow {
        fn drop(&mut self) {
            pass(7);
        }
    }

    fn slow(_: &mut CallCtx<'_>) -> Result<Value, PasError> {
        Ok(Value::object(Slow))
    }

    pub(in crate::vm) static AGAIN: Extension = Extension {
        unit: "Again",
        source: AGAIN_SOURCE,
        fingerprint: fingerprint(AGAIN_SOURCE),
        functions: &[
            ExtFunction::sync("Twice", twice),
            ExtFunction::sync("Spend", spend),
            ExtFunction::sync("SpendAround", spend_around),
            ExtFunction::suspendable("Hold", hold, CancelMode::Drop),
            ExtFunction::sync("TSlow.Create", slow),
        ],
        classes: &[ExtClass::of::<Slow>("TSlow")],
        capabilities: &[],
    };

    /// Runs the program `T` with a probe and returns its output and the calls of its own routines
    /// (`T.*` but `T.<main>`), as `Name=count` in the order of their names. `whole` compiles
    /// without inlining (and without optimizing).
    fn calls_of(src: &str, whole: bool) -> (String, String) {
        let (stdout, module, totals) = probed(src, whole);
        let mut calls: Vec<String> = std::iter::zip(&module.funcs, totals.calls())
            .filter_map(|(f, n)| Some((f.name.strip_prefix("T.")?, n)))
            .filter(|&(name, n)| n > 0 && name != "<main>")
            .map(|(name, n)| format!("{name}={n}"))
            .collect();
        calls.sort();
        (stdout, calls.join(" "))
    }

    /// The output of `src`, its module, and what its probes counted.
    fn probed(src: &str, whole: bool) -> (String, Arc<Module>, Arc<ProbeTotals>) {
        let options = CompileOptions {
            extensions: test_options().extensions.with(&AGAIN),
            variable_dump: whole,
            ..test_options()
        };
        let module = VerifiedModule::new(compiled(src, &options, &[])).expect("verified");
        let totals = ProbeTotals::profile(&module, CLOCK.with(Arc::clone));
        let r = run_module(
            Arc::clone(&module.0),
            "",
            &[],
            IsolateConfig {
                hash_seed: HashSeed::Fixed(0),
                extensions: options.extensions,
                probe: Some(Arc::clone(&totals)),
                ..Default::default()
            },
        );
        assert_eq!(r.status.kind, ExitKind::Code(0), "{:?}", r.status);
        (r.stdout, module.0, totals)
    }

    /// The profile of the program `src`, which prints nothing: the times of the call paths are the
    /// same inlined or not.
    fn profile(src: &str) -> Profile {
        let [inlined, whole] = [false, true].map(|whole| {
            let (stdout, _, totals) = probed(src, whole);
            assert_eq!(stdout, "");
            totals.report()
        });
        assert_eq!(inlined.folded(), whole.folded(), "inlined, and not");
        inlined
    }

    /// `name self/total calls` of the functions with time, in the order of the report.
    fn times(p: &Profile) -> Vec<String> {
        p.functions
            .iter()
            .filter(|f| f.total_ms > 0)
            .map(|f| {
                let calls = f.calls.map_or("-".to_string(), |n| n.to_string());
                format!("{} {}/{} {calls}", f.name, f.self_ms, f.total_ms)
            })
            .collect()
    }

    /// The calls of the program `src`, the same inlined or not, which prints `out`.
    fn calls(src: &str, out: &str) -> String {
        let (inlined, whole) = (calls_of(src, false), calls_of(src, true));
        assert_eq!(inlined.0, out);
        assert_eq!(inlined, whole, "inlined, and not");
        inlined.1
    }

    // Each level of a recursion is a call, and so is each call from the same place once the one
    // before returned.
    #[test]
    fn recursion_counts_every_level() {
        let src = "program T;
function Fib(N: Integer): Integer;
begin
  if N < 2 then Result := N else Result := Fib(N - 1) + Fib(N - 2);
end;
begin
  WriteLn(Fib(10));
  WriteLn(Fib(10));
end.";
        // 177 calls for each `Fib(10)`
        assert_eq!(calls(src, "55\n55\n"), "Fib=354");
    }

    // An exception that leaves several frames at once ends their calls: the next ones from the
    // handler, to the same depth, are new. With the call in the body of the `try` inlined too
    // (`Check`), whose code the exception leaves without passing its end.
    #[test]
    fn unwinding_ends_the_calls_it_leaves() {
        let src = "program T;
uses System.SysUtils;
var N: Integer;
procedure Inner;
begin
  Inc(N);
  raise Exception.Create('');
end;
procedure Outer;
begin
  Inner;
end;
procedure Check(X: Integer);
begin
  N := N + 100 div X;
end;
begin
  for var I := 1 to 3 do
    try
      Outer;
    except
      try
        Outer;
      except
      end;
    end;
  WriteLn(N);
  for var I := 1 to 3 do
    try
      Check(0);
    except
      Inc(N);
    end;
  WriteLn(N);
end.";
        assert_eq!(calls(src, "6\n9\n"), "Check=3 Inner=6 Outer=6");
    }

    // An extension function calls back twice with no instruction of its caller between: two calls,
    // also when the first one left by an exception (the loop does not see the boundary then).
    #[test]
    fn callbacks_in_a_row_are_calls_of_their_own() {
        let src = "program T;
uses System.SysUtils, Again;
var N: Integer;
procedure Work;
begin
  Inc(N);
end;
procedure Fail;
begin
  Inc(N);
  raise Exception.Create('');
end;
begin
  Twice(Work);
  WriteLn(N);
  Twice(Fail);
  WriteLn(N);
end.";
        assert_eq!(calls(src, "2\n4\n"), "Fail=2 Work=2");
    }

    // The destructors of the elements of an array run one after another from the instruction that
    // let go of it, at the same depth: a call each, also when each raises.
    #[test]
    fn destructors_in_a_row_are_calls_of_their_own() {
        let src = "program T;
uses System.SysUtils;
type
  TNode = class(TRefObject)
    destructor Destroy; override;
  end;
  TBad = class(TRefObject)
    destructor Destroy; override;
  end;
var N: Integer;
destructor TNode.Destroy;
begin
  Inc(N);
end;
destructor TBad.Destroy;
begin
  Inc(N);
  raise Exception.Create('');
end;
procedure Run;
var A: TArray<TNode>;
begin
  SetLength(A, 100);
  for var I := 0 to High(A) do
    A[I] := TNode.Create;
  A := nil;
end;
procedure RunBad;
var A: TArray<TBad>;
begin
  SetLength(A, 10);
  for var I := 0 to High(A) do
    A[I] := TBad.Create;
  A := nil;
end;
begin
  Run;
  WriteLn(N);
  try
    RunBad;
  except
  end;
  WriteLn(N);
end.";
        assert_eq!(
            calls(src, "100\n110\n"),
            "Run=1 RunBad=1 TBad.Destroy=10 TNode.Destroy=100"
        );
    }

    // Tasks that take turns in the middle of a routine are still in it when they go on, and tasks
    // of the same routine one after another are calls of their own.
    #[test]
    fn switching_tasks_enters_nothing() {
        let src = "program T;
uses Puy.Tasks;
var N: Integer;
procedure Work;
begin
  for var I := 1 to 50 do
  begin
    Inc(N);
    TTask.Yield;
  end;
end;
procedure Short;
begin
  Inc(N);
end;
begin
  var A := TTask.Future(Work);
  var B := TTask.Future(Work);
  Work;
  A.Wait;
  B.Wait;
  WriteLn(N);
  for var I := 1 to 5 do
    TTask.Future(Short).Wait;
  WriteLn(N);
end.";
        assert_eq!(calls(src, "150\n155\n"), "Short=5 Work=3");
    }

    // The calls inlined into a loop, into one another, and one after another count as they do when
    // they are not inlined.
    #[test]
    fn inlined_calls_count_as_calls() {
        let src = "program T;
var N: Integer;
procedure Add(X: Integer);
begin
  N := N + X;
end;
procedure Both(X: Integer);
begin
  Add(X);
  Add(1);
end;
begin
  for var I := 1 to 10 do
  begin
    Add(I);
    Add(I);
    Both(I);
  end;
  WriteLn(N);
end.";
        // Inlined: the program calls nothing
        let module = compiled(src, &test_options(), &[]);
        let main = module.funcs.iter().find(|f| f.name == "T.<main>");
        assert_eq!(main.expect("the program").inlines.len(), 5);
        assert_eq!(calls(src, "175\n"), "Add=40 Both=10");
    }

    // The isolates a program starts are probed too, and their calls are added to the same totals.
    #[test]
    fn isolates_add_up() {
        let src = "program T;
uses Puy.Tasks, Puy.Isolates;
var N: Integer;
procedure Work;
begin
  Inc(N);
end;
procedure Entry;
begin
  Work;
  Work;
end;
begin
  Work;
  TIsolate.Run(Entry).Wait;
  TIsolate.Run(Entry).Wait;
  WriteLn('done');
end.";
        assert_eq!(calls(src, "done\n"), "Entry=2 Work=5");
    }

    // The time an instruction takes (here a call of an extension) is its function's own, and its
    // callers' in total, once for a function that is there twice (`Rec`).
    #[test]
    fn times_go_to_the_functions_running() {
        let p = profile(
            "program T;
uses Again;
procedure Small;
begin
  Spend(3);
end;
procedure Rec(N: Integer);
begin
  Spend(10);
  if N > 0 then Rec(N - 1);
end;
procedure Spin;
begin
  Small;
  Spend(4);
  Small;
end;
begin
  Spin;
  Rec(1);
  Small;
  Spend(1);
end.",
        );
        assert_eq!(
            p.folded(),
            "T.<main> 1\nT.<main>;T.Rec 10\nT.<main>;T.Rec;T.Rec 10\nT.<main>;T.Small 3\n\
             T.<main>;T.Spin 4\nT.<main>;T.Spin;T.Small 6\n"
        );
        assert_eq!(
            times(&p),
            [
                "T.Rec 20/20 2",
                "T.Small 9/9 3",
                "T.Spin 4/10 1",
                "T.<main> 1/34 1"
            ]
        );
        assert_eq!(p.running_ms, 34);
    }

    // The time an extension takes before and after it calls back is that of the function that
    // called it, not of the one it called back.
    #[test]
    fn time_around_a_callback_is_the_callers() {
        let p = profile(
            "program T;
uses Again;
procedure Work;
begin
  Spend(10);
end;
procedure Run;
begin
  SpendAround(Work);
end;
begin
  Run;
end.",
        );
        assert_eq!(p.folded(), "T.<main>;T.Run 3\nT.<main>;T.Run;T.Work 10\n");
    }

    // A task that goes on after others ran has the time of its own instructions only, and is still
    // in the calls it was in.
    #[test]
    fn times_follow_the_running_task() {
        let p = profile(
            "program T;
uses Puy.Tasks, Again;
procedure Pause(Ms: Integer);
begin
  Spend(Ms);
  TTask.Yield;
  Spend(1);
end;
procedure Work;
begin
  Pause(20);
end;
begin
  var A := TTask.Future(Work);
  Pause(5);
  A.Wait;
end.",
        );
        let task = "Puy.Tasks.TTaskCore.Start.<anon1>;Puy.Tasks.TTaskCore.Run;\
                    Puy.Tasks.TProcTask.Execute";
        assert_eq!(
            p.folded(),
            format!("{task};T.Work;T.Pause 21\nT.<main>;T.Pause 6\n")
        );
    }

    // The release of the global variables at the end is the runtime's own time, not of the function
    // that ran last (here in an isolate, which has its finishing stage in these tests).
    #[test]
    fn release_of_the_globals_is_the_runtimes() {
        let p = profile(
            "program T;
uses Puy.Tasks, Puy.Isolates, Again;
var G: TSlow;
procedure Fill;
begin
  G := TSlow.Create;
  Spend(2);
end;
begin
  TIsolate.Run(Fill).Wait;
end.",
        );
        assert_eq!(p.folded(), "<runtime> 7\nT.Fill 2\n");
    }

    // The times of the isolates a program starts are added to its own.
    #[test]
    fn times_of_isolates_add_up() {
        let p = profile(
            "program T;
uses Puy.Tasks, Puy.Isolates, Again;
procedure Work;
begin
  Spend(2);
end;
begin
  Work;
  TIsolate.Run(Work).Wait;
  TIsolate.Run(Work).Wait;
end.",
        );
        assert_eq!(p.folded(), "T.<main>;T.Work 2\nT.Work 4\n");
    }

    // A path is kept whole 128 calls deep. Deeper, each function is in it once more at the most,
    // so that a deep recursion does not make a path for each level; the total times are right all
    // the same (`Deep`, which is only there past that depth).
    #[test]
    fn deep_recursion_is_cut_short() {
        let p = profile(
            "program T;
uses Again;
procedure Even(N: Integer); forward;
procedure Leaf;
begin
  Spend(1);
end;
procedure Odd(N: Integer);
begin
  if N > 700 then Spend(1);
  Even(N - 1);
end;
procedure Even(N: Integer);
begin
  if N = 0 then Leaf else Odd(N - 1);
end;
procedure Deep(N: Integer);
begin
  Even(N);
end;
procedure Down(N: Integer);
begin
  if N = 0 then Deep(1000) else Down(N - 1);
end;
begin
  Down(200);
end.",
        );
        let kept = format!("T.<main>{}", ";T.Down".repeat(127));
        let deep = format!("{kept};T.Down;T.Deep;T.Even;T.Odd");
        // `Odd` from 999 to 701
        assert_eq!(p.folded(), format!("{deep} 150\n{deep};T.Leaf 1\n"));
        assert_eq!(
            times(&p),
            [
                "T.Odd 150/151 500",
                "T.Leaf 1/1 1",
                "T.Even 0/151 501",
                "T.Down 0/151 201",
                "T.<main> 0/151 1",
                "T.Deep 0/151 1"
            ]
        );
    }

    /// The waits of the program whose main block is `body`, as `place:line ms/count`, the same
    /// inlined or not. `Work` runs for 10 milliseconds. The body starts at line 13.
    fn waits_of(body: &str) -> Vec<String> {
        let src = format!(
            "program T;
uses System.SysUtils, Puy.Tasks, Puy.Isolates, Puy.Testing, Puy.Time, Again;
procedure Work;
begin
  Spend(10);
end;
procedure Fail;
begin
  Spend(10);
  raise Exception.Create('');
end;
begin
{body}
end."
        );
        let [inlined, whole] = [false, true].map(|whole| {
            let (stdout, _, totals) = probed(&src, whole);
            assert_eq!(stdout, "");
            waits(&totals.report())
        });
        assert_eq!(inlined, whole, "inlined, and not");
        inlined
    }

    fn waits(p: &Profile) -> Vec<String> {
        p.waits
            .iter()
            .map(|w| format!("{}:{} {}/{}", w.function, w.line, w.ms, w.count))
            .collect()
    }

    // Each way a task can wait is one wait at the line of the program that waits, from when it
    // starts to until the task goes on: here for as long as another task runs.
    #[test]
    fn every_kind_of_wait_is_measured() {
        for (kind, body, expected) in [
            ("task", "TTask.Future(Work).Wait;", "T.<main>:13 10/1"),
            (
                "any task",
                "TTask.WaitForAny([TTask.Future(Work)]);",
                "T.<main>:13 10/1",
            ),
            (
                "task group",
                "TTask.Group(procedure(G: TTaskGroup) begin G.Future(Work) end);",
                "T.<main>:13 10/1",
            ),
            (
                "select",
                "TTask.Select([TTask.Future(Work)]);",
                "T.<main>:13 10/1",
            ),
            (
                "channel",
                "var C := TChannel<Integer>.Create;
var F := TTask.Future(procedure begin Work; C.Send(1) end);
C.Receive;
F.Wait;",
                "T.<main>:15 10/1",
            ),
            (
                "lock",
                "var M := TMutex.Create;
M.Acquire;
var F := TTask.Future(procedure begin M.Acquire end);
TTask.Yield;
Work;
M.Release;
F.Wait;",
                "T.<main>.<anon1>:15 10/1",
            ),
            (
                "timer",
                "TTestClock.Freeze(TInstant.FromUnixSeconds(0));
var F := TTask.Future(Work);
Sleep(1);",
                "T.<main>:15 10/1",
            ),
            (
                "yield",
                "var F := TTask.Future(Work);
TTask.Yield;",
                "T.<main>:14 10/1",
            ),
            (
                "host",
                "var F := TTask.Future(Work);
Hold(1);",
                "T.<main>:14 10/1",
            ),
            // Polled again and again, it is one wait all the same
            (
                "host, woken early",
                "var F := TTask.Future(Work);
Hold(5);",
                "T.<main>:14 10/1",
            ),
        ] {
            let found = waits_of(body);
            assert_eq!(
                found.first().map(String::as_str),
                Some(expected),
                "{kind}: {found:?}"
            );
        }
    }

    // A wait that a timeout ends is over where the exception is raised, a wait for a host call too:
    // what the task does after it is no wait.
    #[test]
    fn waits_end_with_the_exception_that_ends_them() {
        for (kind, wait) in [("host", "Hold(1000)"), ("timer", "Sleep(1000)")] {
            let found = waits_of(&format!(
                "TTestClock.Freeze(TInstant.FromUnixSeconds(0));
var F := TTask.Future(procedure begin Work; TTestClock.Advance(5) end);
try
  TTask.WithTimeout(5, procedure begin {wait} end);
except
  on ETimeoutError do Spend(40);
end;
F.Wait;"
            ));
            assert_eq!(found, ["T.<main>.<anon2>:16 10/1"], "{kind}");
        }
    }

    // The place of a wait is in the innermost function of the program, past the standard library's
    // and at the line of an inlined call; its path has them all. A task that only the standard
    // library is in is shown by the function it runs, past those of `Puy.Tasks`.
    #[test]
    fn waits_are_shown_where_the_program_waits() {
        let p = profile(
            "program T;
uses Puy.Tasks, Puy.Isolates, Again;
procedure Work;
begin
  Spend(10);
end;
procedure Pause(const F: ITask);
begin
  F.Wait;
end;
procedure Outer(const F: ITask);
begin
  Pause(F);
end;
begin
  Outer(TTask.Future(Work));
  TIsolate.Run(Work).Wait;
end.",
        );
        let waits = waits(&p);
        assert_eq!(waits[2], "T.Pause:9 10/1", "{waits:?}");
        assert_eq!(waits[1], "T.<main>:17 10/1", "{waits:?}");
        assert!(
            waits[0].starts_with("Puy.Isolates.TIsolateTask.Execute:"),
            "{waits:?}"
        );
        let task = "Puy.Tasks.TTaskCore.Start.<anon1>;Puy.Tasks.TTaskCore.Run";
        let wait = "Puy.Tasks.TTaskCore.Wait;Puy.Tasks.TTaskCore.WaitForValue;\
                    Puy.Tasks.TTaskCore.WaitDone";
        assert_eq!(
            p.folded_waits(),
            format!(
                "{task};Puy.Isolates.TIsolateTask.Execute 10\nT.<main>;{wait} 10\n\
                 T.<main>;T.Outer;T.Pause;{wait} 10\n"
            )
        );
        // The time running is as without the waits
        assert_eq!(p.running_ms, 20);
    }

    // A task that still waits when its isolate goes away waited until then.
    #[test]
    fn waits_last_to_the_end_of_the_isolate() {
        let src = "program T;
uses Again;
begin
  Hold(-1);
end.";
        let options = CompileOptions {
            extensions: test_options().extensions.with(&AGAIN),
            ..test_options()
        };
        let module = VerifiedModule::new(compiled(src, &options, &[])).expect("verified");
        let totals = ProbeTotals::profile(&module, CLOCK.with(Arc::clone));
        let config = IsolateConfig {
            hash_seed: HashSeed::Fixed(0),
            extensions: options.extensions,
            probe: Some(Arc::clone(&totals)),
            ..Default::default()
        };
        let mut iso = Isolate::new(Arc::clone(&module.0), HostSet::empty(), config)
            .expect("the isolate starts");
        iso.start_main(vec!["t.pas".into()]).expect("started");
        let outcome = iso.run(1000);
        assert!(matches!(outcome, RunOutcome::Waiting), "{outcome:?}");
        assert_eq!(waits(&totals.report()), [""; 0]);
        pass(30);
        drop(iso);
        let p = totals.report();
        assert_eq!(waits(&p), ["T.<main>:4 30/1"]);
        assert_eq!(p.folded_waits(), "T.<main> 30\n");
        assert_eq!(p.running_ms, 0);
    }

    // Without a clock (the coverage, the calls alone) the waits are not looked at.
    #[test]
    fn waits_need_a_clock() {
        let src = "program T;
uses Puy.Tasks;
begin
  TTask.Yield;
end.";
        let module = VerifiedModule::new(compiled(src, &test_options(), &[])).expect("verified");
        let totals = ProbeTotals::new(&module);
        let config = IsolateConfig {
            hash_seed: HashSeed::Fixed(0),
            probe: Some(Arc::clone(&totals)),
            ..Default::default()
        };
        run_module(module.0, "", &[], config);
        assert_eq!(waits(&totals.report()), [""; 0]);
    }
}
