//! Isolates the program starts (`docs/spec/isolates.md` chapter 12, 14.2;
//! `docs/design/isolates.md` 3.1).
//!
//! `TIsolate.Run` (`IsolateSpawn`, `I197`) copies the entry into a packet and hands the host an
//! [`IsolateStart`] (`IsolateHost::spawn`); the runtime makes the new isolate on the thread it
//! runs on ([`Isolate::from_start`]), which runs every unit's `<init>`, the entry in place of
//! `<main>`, and the finishing stage, then places its result in the [`IsolateBody`] it shares
//! with the isolate that started it. There, a task of `Puy.Isolates` waits for the result
//! outside the isolate (`IsolateAwait`, `I198`) and makes it again (`IsolateGetResult`, `I182`),
//! and the future raises an exception with the trace of the isolate boundary
//! (`IsolateRethrowTrace`, `I181`).

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use puy_ext::{CancelMode, Value};
use puy_host::{IsolateHost, Signal};

use super::clock::watch_now;
use super::heap::{OutOfMemory, PStr, Trace};
use super::host::{Deliver, WAIT_IN_CALLBACK};
use super::pool::{Job, Member, PoolLink};
use super::random::SeedError;
use super::report::{IsolateReport, RuntimeWarning, StackFrame, TaskReport, WarningField};
use super::task::{HostCall, HostWait, OUTSIDE, Pending, WakeQueue, tasks_unit_function};
use super::transfer::{self, ISOLATE_BOUNDARY, PackError, Packet};
use super::{
    ExitKind, Isolate, IsolateConfig, IsolateError, Phase, RtError, Slot, Step, VerifiedModule,
    clock, rt,
};
use crate::bytecode::{SLOT_PLAIN, exc};

/// How an isolate ended, as its body holds it (`docs/spec/isolates.md` 12.3).
#[derive(Debug)]
pub(super) enum Outcome {
    /// The entry returned and the finishing stage raised nothing: the value of a function.
    Done(Option<Packet>),
    /// An uncaught exception.
    Failed(Packet),
    /// `<init>` failed in the unit named (`EIsolateInitError`), with its exception and those of
    /// the finishing stage; or the isolate could not be made (no unit, the message).
    InitFailed {
        unit: String,
        message: String,
        inner: Option<Packet>,
        suppressed: Vec<Packet>,
    },
    /// The isolate called `Halt`.
    Halted,
}

#[derive(Debug, Default)]
struct BodyState {
    /// The result, once placed (taken by the one future that reads it).
    outcome: Option<Outcome>,
    placed: bool,
    /// The tasks waiting for the result.
    wakers: Vec<Waker>,
    /// Wakes the isolate itself (set on its thread once it is made).
    own: Option<Waker>,
    /// The queue of its wakes, which tells whether it waits (set with `own`).
    wakes: Option<Arc<WakeQueue>>,
    /// Its tasks as it last wrote them after it was canceled (`docs/spec/isolates.md` 13.6).
    report: Option<Vec<TaskReport>>,
}

/// What an isolate shares with the isolate that started it and with the [`Program`]
/// (`docs/spec/isolates.md` 12.6, 13, 14.2): where its result is placed and who waits for it,
/// the cancellation and the abandonment sent to it, and what the reports say of it.
#[derive(Debug)]
pub struct IsolateBody {
    state: Mutex<BodyState>,
    /// Its number (`docs/spec/isolates.md` 12.7).
    number: u64,
    /// Its name (`TIsolateOptions.Name`; 12.7).
    name: Option<String>,
    /// Where it was started, innermost first (a frame without a file: a release build).
    started: Vec<StackFrame>,
    /// A cancellation was sent to it (12.6, 13.2).
    canceled: AtomicBool,
    /// The signal that ends the program, if the cancellation came for it (13.2): its index in
    /// [`Signal::ALL`] plus 1, 0 for none.
    interrupted: AtomicU8,
    /// It was abandoned past the grace period: it stops without its finishing stage (13.6).
    aborted: AtomicBool,
    /// Its entry ended (returned, raised, or `Halt`): W0031 no longer warns of it (13.4).
    entry_done: AtomicBool,
}

impl IsolateBody {
    fn new(number: u64, name: Option<String>, started: Vec<StackFrame>) -> IsolateBody {
        IsolateBody {
            state: Mutex::default(),
            number,
            name,
            started,
            canceled: AtomicBool::new(false),
            interrupted: AtomicU8::new(0),
            aborted: AtomicBool::new(false),
            entry_done: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BodyState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sends the isolate a cancellation, waking it. Returns whether it had not placed its
    /// result yet.
    pub(super) fn cancel(&self) -> bool {
        self.cancel_for(None)
    }

    /// Sends the isolate a cancellation, for the signal that ends the program if `signal`
    /// (`docs/spec/isolates.md` 13.2: its tasks raise `EInterrupted`).
    fn cancel_for(&self, signal: Option<Signal>) -> bool {
        let own = {
            let st = self.lock();
            if st.placed {
                return false;
            }
            st.own.clone()
        };
        if let Some(s) = signal {
            // Before the cancellation, which the isolate reads it after
            let _ = self.interrupted.compare_exchange(
                0,
                s.index() as u8 + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
        self.canceled.store(true, Ordering::Release);
        if let Some(w) = own {
            w.wake();
        }
        true
    }

    /// Wakes the isolate itself, which looks at what came from outside (`outside_checks`).
    pub(super) fn wake_own(&self) {
        let own = self.lock().own.clone();
        if let Some(w) = own {
            w.wake();
        }
    }

    /// Whether its entry ended for W0031 (13.4): an isolate of a pool waiting for a chunk is
    /// not warned of (17.4).
    pub(super) fn set_entry_done(&self, done: bool) {
        self.entry_done.store(done, Ordering::Release);
    }

    /// Abandons the isolate (`docs/spec/isolates.md` 13.6): it stops the next time it runs.
    fn abort(&self) {
        self.aborted.store(true, Ordering::Release);
        let own = self.lock().own.clone();
        if let Some(w) = own {
            w.wake();
        }
    }

    /// Whether the isolate runs (`docs/spec/isolates.md` 13.6): it is not made yet, or it has
    /// a task it can run (it did not wait since it was last woken).
    fn runs(&self) -> bool {
        self.lock().wakes.as_ref().is_none_or(|w| !w.is_stopped())
    }

    /// Places the result and wakes those waiting for it.
    pub(super) fn place(&self, outcome: Outcome) {
        let wakers = {
            let mut st = self.lock();
            st.outcome = Some(outcome);
            st.placed = true;
            std::mem::take(&mut st.wakers)
        };
        for w in wakers {
            w.wake();
        }
    }

    /// The result, taken out (`None` before it is placed, and once taken).
    fn take(&self) -> Option<Outcome> {
        self.lock().outcome.take()
    }

    /// Puts back a result taken out (a value that did not fit the heap).
    fn put_back(&self, outcome: Outcome) {
        self.lock().outcome = Some(outcome);
    }
}

/// The wait of `IsolateAwait`: until the result is placed.
struct AwaitBody(Arc<IsolateBody>);

impl Future for AwaitBody {
    type Output = Result<Value, puy_ext::PasError>;

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut st = self.0.lock();
        if st.placed {
            return Poll::Ready(Ok(Value::Nothing));
        }
        if !st.wakers.iter().any(|w| w.will_wake(cx.waker())) {
            st.wakers.push(cx.waker().clone());
        }
        Poll::Pending
    }
}

#[derive(Debug, Default)]
struct ProgramState {
    /// The isolates started from the root that have not placed their result, in the order they
    /// were started.
    live: Vec<Arc<IsolateBody>>,
    /// The program is ending: no isolate starts any more (`docs/spec/isolates.md` 12.4, 13.1).
    ending: bool,
    /// The exit code of the first `Halt` of an isolate other than the root, while the root has
    /// not taken it (13.3).
    halt: Option<u8>,
    /// Wakes the root isolate.
    root: Option<Waker>,
    /// The signal that ends the program (the first one sent; `docs/design/process.md` 7.1).
    signal: Option<Signal>,
    /// The root has not taken the first signal yet.
    signal_pending: bool,
    /// A signal came after the first one, which the root has not taken yet: the grace period
    /// is over.
    again_pending: bool,
}

/// What the isolates of a root share (`docs/spec/isolates.md` 13): the isolates alive, whether
/// the program is ending, and the `Halt` an isolate other than the root sends it.
#[derive(Debug, Default)]
pub(super) struct Program {
    state: Mutex<ProgramState>,
    /// The grace period of the end of the program in nanoseconds (`u64::MAX`: no limit), as the
    /// root has it (`IsolateConfig::shutdown_grace`, `TSignals.ShutdownGrace`).
    grace: AtomicU64,
}

/// What another thread does to the program of a root isolate (`docs/design/host-interface.md`
/// 3.5): `Send + Sync`, and alive after the isolate is gone.
#[derive(Debug, Clone)]
pub struct IsolateHandle(Arc<Program>);

impl IsolateHandle {
    /// Abandons the live children without reports and prevents any more from starting.
    pub fn abort(&self) {
        self.0.abort_live();
    }

    /// The program is interrupted by `signal` (`docs/design/process.md` 7.1): the first one
    /// ends it, its tasks and its isolates raising `EInterrupted` where they wait, and makes it
    /// end by that signal ([`super::ExitStatus::signal`]); a later one ends it at once, past
    /// the grace period. The root takes it the next time it runs, which this wakes it for.
    /// Returns whether it was the first.
    pub fn interrupt(&self, signal: Signal) -> bool {
        self.0.interrupt(signal)
    }

    /// The signal the program was interrupted by, if any.
    pub fn signal(&self) -> Option<Signal> {
        self.0.signal()
    }

    /// The grace period of the end of the program, as the root has it now
    /// (`IsolateConfig::shutdown_grace`; `TSignals.ShutdownGrace` changes it). `Duration::MAX`:
    /// no limit.
    pub fn shutdown_grace(&self) -> std::time::Duration {
        self.0.grace()
    }
}

impl Program {
    fn lock(&self) -> std::sync::MutexGuard<'_, ProgramState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn set_grace(&self, grace: std::time::Duration) {
        let nanos = if grace == std::time::Duration::MAX {
            u64::MAX
        } else {
            u64::try_from(grace.as_nanos()).unwrap_or(u64::MAX - 1)
        };
        self.grace.store(nanos, Ordering::Release);
    }

    fn grace(&self) -> std::time::Duration {
        match self.grace.load(Ordering::Acquire) {
            u64::MAX => std::time::Duration::MAX,
            n => std::time::Duration::from_nanos(n),
        }
    }

    /// [`IsolateHandle::interrupt`].
    fn interrupt(&self, signal: Signal) -> bool {
        let (first, root) = {
            let mut st = self.lock();
            let first = st.signal.is_none();
            if first {
                st.signal = Some(signal);
                st.signal_pending = true;
            } else {
                st.again_pending = true;
            }
            (first, st.root.clone())
        };
        if let Some(w) = root {
            w.wake();
        }
        first
    }

    pub(super) fn signal(&self) -> Option<Signal> {
        self.lock().signal
    }

    /// The signals the root has not taken: the first one, and whether another came.
    fn take_signals(&self) -> (Option<Signal>, bool) {
        let mut st = self.lock();
        let first = std::mem::take(&mut st.signal_pending)
            .then_some(st.signal)
            .flatten();
        (first, std::mem::take(&mut st.again_pending))
    }

    /// The root wakes with `waker` when the table changes or a `Halt` comes.
    pub(super) fn set_root(&self, waker: Waker) {
        self.lock().root = Some(waker);
    }

    /// Adds a new isolate to the table; `false` once the program is ending.
    fn add(&self, body: &Arc<IsolateBody>) -> bool {
        let mut st = self.lock();
        if st.ending {
            return false;
        }
        st.live.push(Arc::clone(body));
        true
    }

    /// Takes an isolate that placed its result out of the table, waking the root while the
    /// program is ending.
    fn remove(&self, body: &IsolateBody) {
        let root = {
            let mut st = self.lock();
            st.live.retain(|b| !std::ptr::eq(&**b, body));
            if st.ending { st.root.clone() } else { None }
        };
        if let Some(w) = root {
            w.wake();
        }
    }

    fn ending(&self) -> bool {
        self.lock().ending
    }

    /// The program starts ending (`docs/spec/isolates.md` 13.1): the isolates alive.
    fn begin_end(&self) -> Vec<Arc<IsolateBody>> {
        let mut st = self.lock();
        st.ending = true;
        st.live.clone()
    }

    fn abort_live(&self) -> Vec<Arc<IsolateBody>> {
        let live = self.begin_end();
        for body in &live {
            body.abort();
        }
        live
    }

    fn is_empty(&self) -> bool {
        self.lock().live.is_empty()
    }

    /// The isolates started from the root that are alive.
    pub(super) fn live_count(&self) -> usize {
        self.lock().live.len()
    }

    /// Whether an isolate alive other than `except` runs ([`IsolateBody::runs`]).
    fn runs_other(&self, except: Option<&IsolateBody>) -> bool {
        let live = self.lock().live.clone();
        live.iter()
            .filter(|b| except.is_none_or(|e| !std::ptr::eq(&***b, e)))
            .any(|b| b.runs())
    }

    /// The program is ending (`docs/spec/isolates.md` 13.1): whether isolates are still alive.
    /// Under the lock an isolate takes to leave the table, so one alive now wakes the root when
    /// it leaves ([`Program::remove`]). Sets the program ending itself, though the root has
    /// done so already through [`Program::begin_end`], so as not to rely on that order.
    fn end_with_live(&self) -> bool {
        let mut st = self.lock();
        st.ending = true;
        !st.live.is_empty()
    }

    /// An isolate ran `Halt` with the exit code `code` (`docs/spec/isolates.md` 13.3): the first
    /// one while the program is not ending ends it, waking the root, unless it is the root's.
    fn halt(&self, code: u8, root: bool) {
        let waker = {
            let mut st = self.lock();
            if st.ending {
                return;
            }
            st.ending = true;
            if root {
                return;
            }
            st.halt = Some(code);
            st.root.clone()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    /// The exit code of a `Halt` the root has to take.
    fn take_halt(&self) -> Option<u8> {
        self.lock().halt.take()
    }
}

/// Places the result of the isolate of `body` and takes it out of the table.
fn conclude(program: &Program, body: &IsolateBody, outcome: Outcome) {
    body.place(outcome);
    program.remove(body);
}

/// What a new isolate starts from (`docs/design/isolates.md` 3.1), given to the host wrapped in
/// a `puy_host::IsolateStart`.
struct Start {
    module: VerifiedModule,
    config: IsolateConfig,
    /// The entry (`transfer::pack_entry`).
    entry: Packet,
    /// The kind of the entry's result, for a function.
    result_kind: Option<u8>,
    body: Arc<IsolateBody>,
    program: Arc<Program>,
    counter: Arc<AtomicU64>,
    number: u64,
    host: Arc<dyn IsolateHost>,
    clock: clock::ClockLayer,
    args: Vec<String>,
    /// The parent's table of the environment variables it set, as it was at the start
    /// (`docs/spec/isolates.md` 15).
    env: puy_ext::EnvTable,
    /// The parent's translations and default language
    /// (`docs/spec/stdlib/Puy.Translations/README.md`).
    translations: super::resstr::TranslationSeed,
    name: Option<String>,
    /// An isolate of a pool (`docs/spec/isolates.md` 17.4): what it shares with the isolate
    /// whose pool it is.
    pool: Option<Arc<Member>>,
}

/// Places the result of an isolate that could not run: in an isolate of a pool, the chunk it
/// had ends with it (17.4).
fn conclude_start(program: &Program, body: &IsolateBody, pool: Option<&Member>, outcome: Outcome) {
    let outcome = match pool {
        Some(m) => m.ended(outcome).unwrap_or(Outcome::Done(None)),
        None => outcome,
    };
    conclude(program, body, outcome);
}

/// What the isolate knows of isolates: how to start one, and what it is itself.
pub(super) struct IsolateLink {
    /// The settings a new isolate takes after this one's (`docs/spec/isolates.md` 12.5).
    template: Option<IsolateConfig>,
    module: Option<VerifiedModule>,
    /// The numbers given to the isolates started from the root (`docs/spec/isolates.md` 12.7).
    counter: Arc<AtomicU64>,
    /// This isolate's number (0: the root).
    pub(super) number: u64,
    /// This isolate's name (`TIsolateOptions.Name`; none in the root).
    name: Option<String>,
    /// The memory limit it was started with (`docs/spec/isolates.md` 15.4): `TMemory.SetIsolateLimit`
    /// cannot raise the limit above it.
    start_limit: Option<usize>,
    /// Its random seed `q` (`docs/spec/isolates.md` 15.3), once fixed or taken from the host.
    random_seed: Option<u64>,
    /// The isolates it started with `TIsolate.Run` / `TIsolate.Detached` (15.3): those the host
    /// started, not the calls that failed.
    spawned: u64,
    /// The isolates of its pool of `TParallel` it started (15.3), counted apart from `spawned`.
    pool_spawned: u64,
    /// The sequence of `Random` (`random.rs`), once used or seeded.
    pub(super) system_random: Option<super::random::SystemRandom>,
    /// Set in an isolate the program started.
    pub(super) child: Option<Child>,
    /// The isolates of the root (`docs/spec/isolates.md` 13).
    program: Arc<Program>,
    /// The cancellation sent to this isolate was seen: its tasks were canceled.
    canceled: bool,
    /// When the isolate last wrote its tasks for the report past the grace period, on the
    /// host's monotonic clock.
    reported_at: Option<u64>,
    /// The root began to end the program (W0031 and the cancellations were sent).
    end_begun: bool,
    /// The root waits for the isolates to end before its finishing stage: how its program
    /// ended.
    pub(super) draining: Option<ExitKind>,
    /// The pool of `TParallel` (`docs/spec/isolates.md` 17.4).
    pub(super) pool: PoolLink,
}

impl IsolateLink {
    pub(super) fn root(module: &VerifiedModule, config: &IsolateConfig, seed: u64) -> IsolateLink {
        let mut template = config.clone();
        template.hash_seed = super::HashSeed::Fixed(seed);
        template.leak_check = false;
        IsolateLink {
            template: Some(template),
            module: Some(module.clone()),
            counter: Arc::new(AtomicU64::new(0)),
            number: 0,
            name: None,
            start_limit: config.memory_limit,
            random_seed: config.random_seed,
            spawned: 0,
            pool_spawned: 0,
            system_random: None,
            child: None,
            program: Arc::default(),
            canceled: false,
            reported_at: None,
            end_begun: false,
            draining: None,
            pool: PoolLink::default(),
        }
        .with_grace(config.shutdown_grace)
    }

    fn with_grace(self, grace: std::time::Duration) -> IsolateLink {
        self.program.set_grace(grace);
        self
    }

    /// The table of the root, which wakes it with `waker`.
    pub(super) fn set_root_waker(&self, waker: Waker) {
        self.program.set_root(waker);
    }
}

/// The state of an isolate the program started.
pub(super) struct Child {
    body: Arc<IsolateBody>,
    result_kind: Option<u8>,
    /// The entry (an anonymous method, routine or class method), held until the isolate ends.
    pub(super) entry: Slot,
    /// What the entry returned.
    pub(super) value: Slot,
    /// The uncaught exception of the entry, held.
    main_exception: Slot,
    /// The unit whose `<init>` failed, and its exception, held.
    init_failure: Option<(usize, Slot)>,
    /// The uncaught exceptions of the finishing stage, held.
    fini_exceptions: Vec<Slot>,
}

/// An isolate asked for: the block of its body (0 for an isolate of a pool), and what an
/// isolate of a pool shares with the isolate whose pool it is.
pub(super) struct Started {
    pub(super) block: Slot,
    pub(super) member: Option<Arc<Member>>,
}

/// The message of a start refused in a stage (`docs/spec/isolates.md` 12.4).
const START_IN_INIT: &str = "cannot start an isolate during initialization";
const START_IN_FINI: &str = "cannot start an isolate during finalization";
const START_ENDING: &str = "cannot start an isolate while the program is ending";
const NOT_AVAILABLE: &str = "isolates are not available on this host";

/// How often, in nanoseconds of the host's monotonic clock, a canceled isolate writes its tasks
/// for the report past the grace period (`docs/spec/isolates.md` 13.6).
const REPORT_INTERVAL: u64 = 100_000_000;

/// What `IsolateInfo` (`I199`) answers.
const INFO_IS_MAIN: i64 = 0;
const INFO_NUMBER: i64 = 1;
const INFO_PARALLEL_TEST: i64 = 2;

impl Isolate {
    /// A handle to the isolate's program for other threads: to abandon its children if the
    /// host stops running it, and to interrupt it by a signal.
    pub fn handle(&self) -> IsolateHandle {
        IsolateHandle(Arc::clone(&self.link.program))
    }

    /// Makes the isolate a new isolate starts from, on the thread it runs on
    /// (`docs/spec/isolates.md` 12.2): its capabilities from the host, every unit's `<init>`
    /// then its entry. When it cannot be made, its result is placed (`EIsolateInitError`) and
    /// the error is returned.
    pub fn from_start(start: puy_host::IsolateStart) -> Result<Isolate, IsolateError> {
        Self::from_start_with_host(start, |isolates| Ok(isolates.host_set()))
    }

    /// Like [`Self::from_start`], with a host built by the runtime on this isolate's thread
    /// (for example, using the same reactor as its wait loop).
    pub fn from_start_with_host(
        start: puy_host::IsolateStart,
        make_host: impl FnOnce(&dyn puy_host::IsolateHost) -> Result<puy_host::HostSet, IsolateError>,
    ) -> Result<Isolate, IsolateError> {
        let Some(start) = start.into_inner::<Start>() else {
            return Err(IsolateError::Extension(
                "not the start of an isolate of this VM".into(),
            ));
        };
        let Start {
            module,
            config,
            entry,
            result_kind,
            body,
            program,
            counter,
            number,
            host: isolates,
            clock,
            args,
            env,
            translations,
            name,
            pool,
        } = *start;
        let fail = |message: String| {
            let outcome = Outcome::InitFailed {
                unit: String::new(),
                message: format!("cannot start a new isolate: {message}"),
                inner: None,
                suppressed: Vec::new(),
            };
            conclude_start(&program, &body, pool.as_deref(), outcome);
        };
        let mut host = match make_host(isolates.as_ref()) {
            Ok(host) => host,
            Err(e) => {
                fail(e.to_string());
                return Err(e);
            }
        };
        host.isolates = Some(isolates);
        let mut iso = match Isolate::from_verified(&module, host, config) {
            Ok(iso) => iso,
            Err(e) => {
                fail(e.to_string());
                return Err(e);
            }
        };
        iso.clock = clock;
        iso.env = env;
        iso.res_strs = super::resstr::ResStrs::from_seed(translations);
        iso.link.counter = counter;
        iso.link.number = number;
        iso.link.name = name;
        #[cfg(any(test, feature = "instrument"))]
        if let Some(trace) = iso.probe.as_deref_mut().and_then(|p| p.trace()) {
            trace.isolate_started(number, iso.link.name.as_deref());
        }
        iso.link.program = Arc::clone(&program);
        iso.link.pool.member = pool.clone();
        {
            let mut st = body.lock();
            st.own = Some(iso.sched.waker(OUTSIDE));
            st.wakes = Some(iso.wake_queue());
        }
        let entry = match transfer::unpack(&mut iso.heap, entry) {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => {
                fail("out of memory".into());
                return Err(IsolateError::Extension("out of memory".into()));
            }
            Err(b) => {
                fail(b.message.clone());
                return Err(IsolateError::Extension(b.message));
            }
        };
        iso.link.child = Some(Child {
            body,
            result_kind,
            entry,
            value: 0,
            main_exception: 0,
            init_failure: None,
            fini_exceptions: Vec::new(),
        });
        iso.start_main(args)?;
        Ok(iso)
    }

    /// Pushes the entry of an isolate the program started in place of `<main>`: the function of
    /// the anonymous method (the block its first argument), the routine, or the class method
    /// (the class its first argument). `false` in the root.
    pub(super) fn push_child_entry(&mut self) -> bool {
        let Some(entry) = self.link.child.as_ref().map(|c| c.entry) else {
            return false;
        };
        let c = self
            .heap
            .callable(entry)
            .expect("the entry was made as a procedural value");
        self.push_frame(c.func, 0, 0);
        match c.kind {
            super::heap::CallableKind::Closure => self.task.regs[0] = entry,
            super::heap::CallableKind::ClassMethod => self.task.regs[0] = c.target,
            _ => {}
        }
        true
    }

    /// The program's outermost frame returned `v`: in an isolate the program started, the
    /// entry's value, held until the result is placed.
    pub(super) fn keep_entry_value(&mut self, v: Slot) -> Result<(), super::heap::BadRef> {
        match self.link.child.as_mut() {
            // The entry is the program task's outermost frame; another task's ends with no value
            Some(c)
                if matches!(self.phase, Phase::Main)
                    && self.sched.current == super::task::PROGRAM_TASK =>
            {
                let old = std::mem::replace(&mut c.value, v);
                if c.result_kind.is_some_and(|k| k != SLOT_PLAIN) {
                    self.heap.release(old)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The program's exception `x` was not caught: an isolate the program started keeps it for
    /// its result (`docs/spec/isolates.md` 12.3).
    pub(super) fn keep_uncaught(&mut self, x: Slot) -> Result<(), super::heap::BadRef> {
        let phase = match self.phase {
            Phase::Init(u) => Some(u),
            _ => None,
        };
        let in_fini = matches!(self.phase, Phase::Fini(_));
        let Some(c) = self.link.child.as_mut() else {
            return Ok(());
        };
        if let Some(u) = phase {
            if c.init_failure.is_none() {
                c.init_failure = Some((u, x));
                return self.heap.add_ref(x);
            }
            return Ok(());
        }
        if in_fini {
            c.fini_exceptions.push(x);
            return self.heap.add_ref(x);
        }
        if c.main_exception == 0 {
            c.main_exception = x;
            return self.heap.add_ref(x);
        }
        Ok(())
    }

    /// The finishing stage of an isolate the program started is over: its result is placed
    /// (`docs/spec/isolates.md` 12.2 steps 7 and 8). Standard output was written out before.
    /// What its probe counted is added to the totals first, for whoever waits for the result, but
    /// after the isolate let go of all it holds, for the reference counts the trace follows.
    pub(super) fn place_child_result(&mut self) -> Result<(), super::heap::BadRef> {
        let Some(c) = self.link.child.take() else {
            #[cfg(any(test, feature = "instrument"))]
            self.end_probe();
            return Ok(());
        };
        let outcome = self.child_ended(&c);
        #[cfg(any(test, feature = "instrument"))]
        self.end_probe();
        let pool = self.link.pool.member.clone();
        conclude_start(&self.link.program, &c.body, pool.as_deref(), outcome?);
        Ok(())
    }

    /// The outcome of the isolate, which then lets go of what it holds for it.
    fn child_ended(&mut self, c: &Child) -> Result<Outcome, super::heap::BadRef> {
        // Also of one that ended past the grace period, without the finishing stage
        #[cfg(any(test, feature = "instrument"))]
        self.trace_refs_end(false);
        let outcome = self.child_outcome(c)?;
        for v in [c.entry, c.main_exception]
            .into_iter()
            .chain(c.init_failure.map(|(_, x)| x))
            .chain(c.fini_exceptions.iter().copied())
        {
            self.heap.release(v)?;
        }
        if c.result_kind.is_some_and(|k| k != SLOT_PLAIN) {
            self.heap.release(c.value)?;
        }
        Ok(outcome)
    }

    fn child_outcome(&mut self, c: &Child) -> Result<Outcome, super::heap::BadRef> {
        if let Some((unit, x)) = c.init_failure {
            let class = self.class_name_of(x)?;
            let message = self.message_of(x)?;
            let inner = Some(self.pack_exception(x)?);
            let mut suppressed = Vec::new();
            for &f in &c.fini_exceptions {
                suppressed.push(self.pack_exception(f)?);
            }
            return Ok(Outcome::InitFailed {
                unit: self.module.units[unit].name.clone(),
                message: format!(
                    "unit `{}` failed to initialize in a new isolate: {class}: {message}",
                    self.module.units[unit].name
                ),
                inner,
                suppressed,
            });
        }
        let failed = if c.main_exception != 0 {
            Some((c.main_exception, &c.fini_exceptions[..]))
        } else {
            c.fini_exceptions.split_first().map(|(f, rest)| (*f, rest))
        };
        if let Some((x, rest)) = failed {
            for &f in rest {
                self.heap.add_ref(f)?;
                self.attach_suppressed(x, f)?;
            }
            return Ok(Outcome::Failed(self.pack_exception(x)?));
        }
        if self.halted {
            return Ok(Outcome::Halted);
        }
        let Some(kind) = c.result_kind else {
            return Ok(Outcome::Done(None));
        };
        let room = self.process_room();
        // The caller lets go of the value next, so its contents may move (3.2)
        match transfer::pack(&mut self.heap, c.value, kind, true, room) {
            Ok(p) => Ok(Outcome::Done(Some(p))),
            Err(PackError::OutOfMemory) => Ok(Outcome::Failed(self.out_of_memory_packet()?)),
            Err(PackError::Bad(b)) => Err(b),
        }
    }

    /// The exception `x` copied out (`EOutOfMemory` when it does not fit).
    pub(super) fn pack_exception(&mut self, x: Slot) -> Result<Packet, super::heap::BadRef> {
        let room = self.process_room();
        match transfer::pack(&mut self.heap, x, crate::bytecode::SLOT_REF, false, room) {
            Ok(p) => Ok(p),
            Err(PackError::OutOfMemory) => self.out_of_memory_packet(),
            Err(PackError::Bad(b)) => Err(b),
        }
    }

    fn out_of_memory_packet(&mut self) -> Result<Packet, super::heap::BadRef> {
        let x = self.exception_of(rt(exc::OUT_OF_MEMORY, "out of memory"))?;
        let p = transfer::pack(
            &mut self.heap,
            x,
            crate::bytecode::SLOT_REF,
            false,
            usize::MAX,
        )
        .map_err(|e| match e {
            PackError::Bad(b) => b,
            PackError::OutOfMemory => super::heap::BadRef {
                message: "no room for `EOutOfMemory`".into(),
            },
        });
        self.heap.release(x)?;
        p
    }

    pub(super) fn class_name_of(&self, x: Slot) -> Result<String, super::heap::BadRef> {
        let ty = self.heap.obj_class(x).map_err(|e| super::heap::BadRef {
            message: format!("{e:?}"),
        })?;
        Ok(super::class_decl_name(self.heap.type_name(ty)).to_string())
    }

    fn message_of(&self, x: Slot) -> Result<String, super::heap::BadRef> {
        let m = self
            .heap
            .any_slots(x)?
            .1
            .get(crate::bytecode::EXC_SLOT_MESSAGE as usize)
            .copied()
            .unwrap_or(0);
        if m == 0 {
            return Ok(String::new());
        }
        Ok(self.heap.get(m)?.to_utf8().unwrap_or_default())
    }

    /// `IsolateSpawn(Entry, Limit, Full, Name, Kind)` (`I197`; `docs/spec/isolates.md` 12.2
    /// steps 1 to 3): copies the entry `r(B)` and asks the host to start an isolate from it, its
    /// memory limit `r(B+1)` bytes (0: none), keeping every frame of where it was started if
    /// `r(B+2)` (a debug build) or the function alone, its name the string `r(B+3)` (empty:
    /// none), the kind of its result `r(B+4)` (-1: a procedure). `rA` is the body of the new
    /// isolate.
    pub(super) fn op_isolate_spawn(&mut self, ra: usize, rb: usize) -> Step {
        let (entry, limit, full, name, kind) = (
            self.task.regs[rb],
            self.task.regs[rb + 1],
            self.task.regs[rb + 2] != 0,
            self.task.regs[rb + 3],
            self.task.regs[rb + 4],
        );
        if let Err(s) = self.check_start() {
            return s;
        }
        let name = if name == 0 {
            None
        } else {
            match self.heap.get(name).map(|n| n.to_utf8()) {
                Ok(Ok(n)) => Some(n),
                Ok(Err(OutOfMemory)) => {
                    return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory"));
                }
                Err(b) => return Step::Fatal(b.message),
            }
        };
        let room = self.process_room();
        let packet = match transfer::pack_entry(&mut self.heap, entry, room) {
            Ok(p) => p,
            Err(PackError::OutOfMemory) => {
                return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory"));
            }
            Err(PackError::Bad(b)) => return Step::Fatal(b.message),
        };
        match self.start_isolate(packet, limit, full, name, kind, None) {
            Ok(Started { block, .. }) => match self.put(ra, block) {
                Ok(()) => Step::Continue,
                Err(b) => Step::Fatal(b.message),
            },
            Err(s) => s,
        }
    }

    /// Whether the isolate may start an isolate now (`docs/spec/isolates.md` 12.4): the stage,
    /// the end of the program, and a host that starts isolates.
    fn check_start(&self) -> Result<(), Step> {
        match self.phase {
            Phase::Init(_) => return Err(Step::Error(rt(exc::INVALID_OPERATION, START_IN_INIT))),
            Phase::Main
                if self.sched.main_end.is_none()
                    && !self.sched.halting
                    && !self.link.program.ending() => {}
            Phase::Main => return Err(Step::Error(rt(exc::INVALID_OPERATION, START_ENDING))),
            _ => return Err(Step::Error(rt(exc::INVALID_OPERATION, START_IN_FINI))),
        }
        if self.host.isolates.is_none() {
            return Err(Step::Error(rt(exc::NOT_SUPPORTED, NOT_AVAILABLE)));
        }
        Ok(())
    }

    /// Asks the host to start an isolate from the entry `packet` (`docs/spec/isolates.md` 12.2
    /// steps 1 to 3), its memory limit `limit` bytes (0: none), keeping every frame of where it
    /// was started if `full`, named `name`, the kind of its result `kind` (-1: a procedure). With
    /// `job`, it is an isolate of the pool that runs that chunk first (17.4); otherwise the block
    /// of its body is made for `TIsolate.Run`.
    pub(super) fn start_isolate(
        &mut self,
        packet: Packet,
        limit: i64,
        full: bool,
        name: Option<String>,
        kind: i64,
        job: Option<Job>,
    ) -> Result<Started, Step> {
        self.check_start()?;
        let Some(host) = self.host.isolates.clone() else {
            return Err(Step::Error(rt(exc::NOT_SUPPORTED, NOT_AVAILABLE)));
        };
        let (Some(template), Some(module)) = (&self.link.template, &self.link.module) else {
            return Err(Step::Fatal(
                "an isolate without the settings of a new isolate".into(),
            ));
        };
        let mut config = template.clone();
        config.memory_limit = usize::try_from(limit).ok().filter(|&n| n > 0);
        let module = module.clone();
        // The order among the children started, or among the isolates of the pool (15.3):
        // counted once the host started it
        let (k, p) = (self.link.spawned + 1, self.link.pool_spawned + 1);
        let pool = job.is_some();
        // Without a seed (no source, or it failed), the child takes its own from its source
        config.random_seed = self.random_seed().ok().map(|q| {
            if pool {
                pool_random_seed(q, p)
            } else {
                child_random_seed(q, k)
            }
        });
        let number = self.link.counter.fetch_add(1, Ordering::Relaxed) + 1;
        let started = self.isolate_start(full);
        let body = Arc::new(IsolateBody::new(number, name.clone(), started));
        // The block first: once the host started the isolate, nothing here may fail (12.2)
        let block = if job.is_none() {
            match self.heap.alloc_isolate(Arc::clone(&body)) {
                Ok(r) => r,
                Err(OutOfMemory) => {
                    return Err(Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory")));
                }
            }
        } else {
            0
        };
        if !self.link.program.add(&body) {
            // Another isolate began to end the program meanwhile
            if block != 0
                && let Err(b) = self.heap.release(block)
            {
                return Err(Step::Fatal(b.message));
            }
            return Err(Step::Error(rt(exc::INVALID_OPERATION, START_ENDING)));
        }
        let member = job.map(|j| Arc::new(Member::new(Arc::clone(&body), j)));
        let start = Start {
            module,
            config,
            entry: packet,
            result_kind: u8::try_from(kind).ok(),
            body: Arc::clone(&body),
            program: Arc::clone(&self.link.program),
            counter: Arc::clone(&self.link.counter),
            number,
            host: Arc::clone(&host),
            clock: self.clock,
            args: self.args.clone(),
            env: self.env.clone(),
            translations: self.res_strs.seed(),
            name,
            pool: member.clone(),
        };
        if let Err(e) = host.spawn(puy_host::IsolateStart::new(number, start)) {
            let outcome = Outcome::InitFailed {
                unit: String::new(),
                message: format!("cannot start a new isolate: {}", e.message),
                inner: None,
                suppressed: Vec::new(),
            };
            conclude_start(&self.link.program, &body, member.as_deref(), outcome);
        } else if pool {
            self.link.pool_spawned = p;
        } else {
            self.link.spawned = k;
        }
        Ok(Started { block, member })
    }

    /// Where the running code starts an isolate (`docs/spec/isolates.md` 12.7): its frames
    /// without those of `Puy.Isolates` and `Puy.Tasks`, or, unless `full` (a release build), the
    /// innermost function alone.
    fn isolate_start(&self, full: bool) -> Vec<StackFrame> {
        let ours = |func: u32| {
            let name = &self.module.funcs[func as usize].name;
            name.starts_with("Puy.Isolates.") || tasks_unit_function(name)
        };
        let mut frames = self.frame_positions();
        while frames.last().is_some_and(|&(f, _)| ours(f)) {
            frames.pop();
        }
        if !full {
            return frames
                .last()
                .map(|&(f, _)| StackFrame {
                    function: self.module.funcs[f as usize].name.clone(),
                    file: String::new(),
                    line: 0,
                    boundary: None,
                    vars: None,
                })
                .into_iter()
                .collect();
        }
        let t = self.trace_of(self.visible_of(&frames));
        self.stack_frames(&t)
    }

    /// `IsolateAwait(Body)` (`I198`; `docs/spec/isolates.md` 14.2): waits outside the isolate
    /// until the isolate of the body `r(B)` placed its result, then raises the exception it
    /// failed with, made again here (its trace ends with the isolate boundary). `rA` is 0.
    pub(super) fn op_isolate_await(&mut self, ra: usize, rb: usize, pc: u32, next: u32) -> Step {
        let body = match self.heap.isolate_body(self.task.regs[rb]) {
            Ok(b) => Arc::clone(b),
            Err(b) => return Step::Fatal(b.message),
        };
        self.task.regs[ra] = 0;
        // Polled once now, to leave the task's `Waker` with the body
        let mut fut = AwaitBody(Arc::clone(&body));
        let waker = self.task.cold.waker.clone();
        let pending = std::pin::Pin::new(&mut fut)
            .poll(&mut Context::from_waker(&waker))
            .is_pending();
        if pending {
            if self.ext_depth() > 0 {
                return Step::Error(rt(exc::INVALID_OPERATION, WAIT_IN_CALLBACK));
            }
            // Woken when the result is placed, the instruction runs again
            self.task.cold.host_wait = Some(Box::new(HostWait {
                mode: CancelMode::Drop,
                abandon: None,
                operation: "TIsolate.Run".to_string(),
                watch: None,
                isolate: Some(Arc::clone(&body)),
                spawned: Vec::new(),
                waker: None,
                awaits: Vec::new(),
            }));
            self.task.pending = Some(Pending {
                call: HostCall::Future(Box::pin(fut)),
                deliver: Deliver::Drop,
                resume_pc: pc,
            });
            return Step::Waiting;
        }
        let outcome = match body.take() {
            Some(o) => o,
            None => return Step::Fatal("the result of an isolate read twice".into()),
        };
        let raised = match outcome {
            Outcome::Done(v) => {
                body.put_back(Outcome::Done(v));
                self.set_pc(next);
                return Step::Continue;
            }
            Outcome::Failed(p) => match transfer::unpack(&mut self.heap, p) {
                Ok(Ok(x)) => Ok(x),
                Ok(Err((p, _))) => {
                    body.put_back(Outcome::Failed(p));
                    return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory"));
                }
                Err(b) => return Step::Fatal(b.message),
            },
            o => match self.outcome_exception(o) {
                Ok(Ok(x)) => Ok(x),
                Ok(Err(e)) => return Step::Error(e),
                Err(b) => Err(b),
            },
        };
        match raised {
            Ok(x) => Step::Throw(x),
            Err(b) => Step::Fatal(b.message),
        }
    }

    /// The exception an isolate that did not return ended with, made here
    /// (`docs/spec/isolates.md` 12.3): its own (`Err` when it does not fit the heap),
    /// `EIsolateInitError`, or the `ECanceledError` of a `Halt`.
    pub(super) fn outcome_exception(
        &mut self,
        outcome: Outcome,
    ) -> Result<Result<Slot, RtError>, super::heap::BadRef> {
        let x = match outcome {
            Outcome::Done(_) => {
                return Err(super::heap::BadRef {
                    message: "an isolate that returned has no exception".into(),
                });
            }
            Outcome::Failed(p) => match transfer::unpack(&mut self.heap, p)? {
                Ok(x) => x,
                Err(_) => return Ok(Err(rt(exc::OUT_OF_MEMORY, "out of memory"))),
            },
            Outcome::Halted => {
                // The isolate told the root of its `Halt` before placing this: a root that has
                // not looked yet (it looks when `run` starts) takes it now, so that the program
                // halts rather than fail with this exception (`docs/spec/isolates.md` 13.3)
                if self.link.child.is_none()
                    && let Some(code) = self.link.program.take_halt()
                {
                    self.take_halt(code);
                }
                let x = self.exception_of(rt(exc::CANCELED, "the isolate was halted"))?;
                self.boundary_trace(x)?;
                x
            }
            Outcome::InitFailed {
                unit,
                message,
                inner,
                suppressed,
            } => self.init_error(unit, message, inner, suppressed)?,
        };
        Ok(Ok(x))
    }

    /// The trace of an exception made here for an isolate: the isolate boundary alone.
    fn boundary_trace(&mut self, x: Slot) -> Result<(), super::heap::BadRef> {
        self.heap.set_exc_trace(
            x,
            Trace {
                frames: vec![(ISOLATE_BOUNDARY, 0)],
                omitted: 0,
                vars: None,
            },
        )
    }

    /// `EIsolateInitError` (`docs/spec/isolates.md` 12.3): its message, `FailedUnit` (its last
    /// slot), the original exception as `InnerException` and the finishing stage's in
    /// `Suppressed`.
    fn init_error(
        &mut self,
        unit: String,
        message: String,
        inner: Option<Packet>,
        suppressed: Vec<Packet>,
    ) -> Result<Slot, super::heap::BadRef> {
        let class = self.stdlib_class(exc::ISOLATE_INIT_ERROR)?;
        let x = self.exception_of(RtError {
            class: exc::ISOLATE_INIT_ERROR,
            message,
            extra: super::Extra::None,
        })?;
        if self.heap.obj_class(x).ok() != Some(class) {
            // No room for it: the `EOutOfMemory` made in its place
            return Ok(x);
        }
        let n = self.heap.any_slots(x)?.1.len();
        let name = self
            .heap
            .alloc_str(PStr::from_text(&unit).unwrap_or(PStr::Ascii(Vec::new())))
            .map_err(|_| super::heap::BadRef {
                message: "no room for the name of a unit".into(),
            })?;
        if let Some(old) = self.heap.exc_replace(x, (n - 1) as u32, name)? {
            self.heap.release(old)?;
        }
        if let Some(p) = inner
            && let Ok(y) = transfer::unpack(&mut self.heap, p)?
            && let Some(old) = self
                .heap
                .exc_replace(x, crate::bytecode::EXC_SLOT_INNER, y)?
        {
            self.heap.release(old)?;
        }
        for p in suppressed {
            if let Ok(y) = transfer::unpack(&mut self.heap, p)? {
                self.attach_suppressed(x, y)?;
            }
        }
        self.boundary_trace(x)?;
        Ok(x)
    }

    /// `IsolateGetResult(Body, Kind)` (`I182`): the value the isolate of the body `r(B)`
    /// returned, made again here into `rA` (of the slot kind `r(B+1)`). Read once, after
    /// `IsolateAwait`.
    pub(super) fn op_isolate_get_result(&mut self, ra: usize, rb: usize) -> Step {
        let body = match self.heap.isolate_body(self.task.regs[rb]) {
            Ok(b) => Arc::clone(b),
            Err(b) => return Step::Fatal(b.message),
        };
        let kind = self.task.regs[rb + 1];
        let v = match body.take() {
            Some(Outcome::Done(Some(p))) => match transfer::unpack(&mut self.heap, p) {
                Ok(Ok(v)) => v,
                Ok(Err((p, _))) => {
                    body.put_back(Outcome::Done(Some(p)));
                    return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory"));
                }
                Err(b) => return Step::Fatal(b.message),
            },
            _ => return Step::Fatal("no value of an isolate to read".into()),
        };
        if kind == i64::from(SLOT_PLAIN) {
            self.task.regs[ra] = v;
            return Step::Continue;
        }
        match self.put(ra, v) {
            Ok(()) => Step::Continue,
            Err(b) => Step::Fatal(b.message),
        }
    }

    /// `IsolateCancel(Body)` (`I200`; `docs/spec/isolates.md` 12.6): sends the isolate of the
    /// body `r(B)` a cancellation. `rA` is whether it had not placed its result yet (1) or had
    /// (0; nothing is sent).
    pub(super) fn op_isolate_cancel(&mut self, ra: usize, rb: usize) -> Step {
        let body = match self.heap.isolate_body(self.task.regs[rb]) {
            Ok(b) => Arc::clone(b),
            Err(b) => return Step::Fatal(b.message),
        };
        self.task.regs[ra] = i64::from(body.cancel());
        Step::Continue
    }

    /// `IsolateUnretrieved(Body, E)` (`I201`; `docs/spec/isolates.md` 13.5): the future of the
    /// isolate of the body `r(B)` is let go of, and the exception `r(B+1)` it failed with was
    /// never retrieved: W0032. `rA` is 0.
    pub(super) fn op_isolate_unretrieved(&mut self, ra: usize, rb: usize) -> Step {
        let body = match self.heap.isolate_body(self.task.regs[rb]) {
            Ok(b) => Arc::clone(b),
            Err(b) => return Step::Fatal(b.message),
        };
        self.task.regs[ra] = 0;
        let mut report = match self.build_report(self.task.regs[rb + 1], 0) {
            Ok(r) => r,
            Err(b) => return Step::Fatal(b.message),
        };
        // The frames of the isolate alone: not the boundary, nor where it was waited for
        if let Some(i) = report.stack.iter().position(|f| f.boundary.is_some()) {
            report.stack.truncate(i);
        }
        report.omitted = 0;
        let w = RuntimeWarning {
            code: "W0032",
            name: "unretrieved-isolate-exception",
            message: format!(
                "exception in {} was never retrieved: {}: {}",
                super::report::isolate_text(body.number, body.name.as_deref()),
                report.class,
                report.message
            ),
            fields: vec![
                ("isolate", WarningField::Int(body.number)),
                ("isolate_name", WarningField::Str(body.name.clone())),
            ],
            stack: Vec::new(),
            omitted: 0,
            exception: Some(Box::new(report)),
            started: body.started.clone(),
            started_by: Some("isolate"),
        };
        self.write_warning(&w);
        Step::Continue
    }

    /// Looks, when `run` starts, at what came from outside the isolate
    /// (`docs/spec/isolates.md` 12.6, 13): in an isolate the program started, its abandonment
    /// (it stops; `Some`) and its cancellation (its tasks are canceled); in the root, the `Halt`
    /// of another isolate, and the end of the isolates it waits for before its finishing stage.
    pub(super) fn outside_checks(&mut self) -> Option<super::RunOutcome> {
        if let Some(c) = &self.link.child {
            if c.body.aborted.load(Ordering::Acquire) {
                return Some(self.abandoned());
            }
            if !self.link.canceled && c.body.canceled.load(Ordering::Acquire) {
                self.link.canceled = true;
                self.sched.isolate_canceled = true;
                let signal = c.body.interrupted.load(Ordering::Acquire);
                if let Some(&s) = usize::from(signal)
                    .checked_sub(1)
                    .and_then(|i| Signal::ALL.get(i))
                {
                    self.sched.interrupt = Some(s);
                }
                if self.runs_program() {
                    self.cancel_all();
                }
            }
            self.pool_checks();
            return None;
        }
        if let Some(code) = self.link.program.take_halt() {
            self.take_halt(code);
        }
        let (signal, again) = self.link.program.take_signals();
        if let Some(signal) = signal {
            self.take_interrupt(signal);
        }
        if again {
            // A second signal: the grace period is over (`docs/design/process.md` 7.1 step 4)
            self.sched.grace_over = true;
        }
        if self.link.draining.is_some() {
            if self.link.program.is_empty() {
                let kind = self.link.draining.take().expect("checked above");
                return Some(self.end_program(kind));
            }
            if let Some(o) = self.check_grace() {
                return Some(o);
            }
            return Some(super::RunOutcome::Waiting);
        }
        None
    }

    /// An isolate the program started was abandoned past the grace period: it ends where it is,
    /// without its finishing stage, and places no result (`docs/spec/isolates.md` 13.6).
    fn abandoned(&mut self) -> super::RunOutcome {
        self.link.child = None;
        #[cfg(any(test, feature = "instrument"))]
        self.end_probe();
        let code = self.exit_code_byte();
        let st = super::ExitStatus {
            kind: ExitKind::Code(code),
            code,
            stdout_error: None,
            leaks: Vec::new(),
            halt_exceptions: Vec::new(),
            fini_exceptions: Vec::new(),
            halted: self.halted,
            unfinished: None,
            signal: self.sched.interrupt,
        };
        self.phase = Phase::Ended;
        self.finished = Some(st.clone());
        super::RunOutcome::Finished(st)
    }

    /// The root takes the `Halt` of another isolate (`docs/spec/isolates.md` 13.3 step 4): its
    /// exit code becomes `ExitCode`, the program task gets `Halt` at its next wait, and the
    /// other tasks are canceled.
    fn take_halt(&mut self, code: u8) {
        self.set_exit_code(i64::from(code));
        if !matches!(self.phase, Phase::Main) || self.sched.main_end.is_some() {
            return;
        }
        self.halted = true;
        self.sched.inject_halt = true;
        if !self.sched.halting {
            self.sched.halting = true;
            // Before the tasks are canceled, which sends the isolates their cancellation (12.6)
            self.main_ended();
            self.cancel_all();
        }
        self.start_grace();
    }

    /// `TSignals.ShutdownGrace` (`docs/spec/stdlib/Puy.Signals/README.md`): the grace period of
    /// the ends of the program that start from now on. Only the root's counts.
    pub(super) fn set_shutdown_grace(&mut self, grace: std::time::Duration) {
        if self.link.child.is_some() {
            return;
        }
        self.sched.grace = grace;
        self.link.program.set_grace(grace);
    }

    /// In the root, the signal sent to the program, taken or not.
    pub(super) fn root_signal(&self) -> Option<Signal> {
        self.link
            .child
            .is_none()
            .then(|| self.link.program.signal())
            .flatten()
    }

    /// The root takes the signal that interrupts the program (`docs/design/process.md` 7.1
    /// step 2): while the program's code runs, the tasks are canceled for it (`EInterrupted`
    /// where they wait, the program task among them) and the isolates get the cancellation for
    /// it. Once the program is ending already, that end goes on; either way, the program ends
    /// by the signal.
    fn take_interrupt(&mut self, signal: Signal) {
        self.sched.interrupt = Some(signal);
        if !self.runs_program() || self.sched.main_end.is_some() || self.sched.halting {
            return;
        }
        // Before the tasks are canceled, which sends the isolates their cancellation (12.6)
        self.main_ended();
        self.cancel_all();
        self.start_grace();
    }

    /// An isolate the program started writes what its tasks do for the report past the grace
    /// period, once it was canceled (`docs/spec/isolates.md` 13.6): at most once in
    /// [`REPORT_INTERVAL`] of the watch clock while it runs on (every time without a clock).
    pub(super) fn report_tasks_outside(&mut self) {
        if !self.link.canceled {
            return;
        }
        let Some(body) = self.link.child.as_ref().map(|c| Arc::clone(&c.body)) else {
            return;
        };
        let now = watch_now(&mut self.host);
        if let (Some(now), Some(last)) = (now, self.link.reported_at)
            && now.saturating_sub(last) < REPORT_INTERVAL
        {
            return;
        }
        self.link.reported_at = now;
        let tasks = self.task_reports(false);
        body.lock().report = Some(tasks);
    }

    /// The program task of the isolate ended, or `Halt` began to end it
    /// (`docs/spec/isolates.md` 13.1, 13.3): an isolate the program started no longer runs its
    /// entry; the root begins to end the program, warning of the isolates still running (W0031)
    /// and sending every isolate a cancellation. Called before the tasks are canceled, whose
    /// futures send their isolates the cancellation too.
    pub(super) fn main_ended(&mut self) {
        if let Some(c) = &self.link.child {
            c.body.entry_done.store(true, Ordering::Release);
            return;
        }
        if std::mem::replace(&mut self.link.end_begun, true) {
            return;
        }
        let live = self.link.program.begin_end();
        if live.is_empty() {
            return;
        }
        let signal = self.link.program.signal();
        // A signal stops the isolates on purpose: no W0031 (`docs/spec/isolates.md` 13.4)
        for b in live.iter().filter(|_| signal.is_none()) {
            if !b.entry_done.load(Ordering::Acquire) {
                self.warn_still_running(b);
            }
        }
        for b in &live {
            b.cancel_for(signal);
        }
        self.start_grace();
    }

    /// W0031 for the isolate of `body` (`docs/spec/isolates.md` 13.4).
    fn warn_still_running(&mut self, body: &IsolateBody) {
        let w = RuntimeWarning {
            code: "W0031",
            name: "isolate-still-running",
            message: format!(
                "{} was still running when the program ended",
                super::report::isolate_text(body.number, body.name.as_deref())
            ),
            fields: vec![
                ("isolate", WarningField::Int(body.number)),
                ("isolate_name", WarningField::Str(body.name.clone())),
            ],
            stack: Vec::new(),
            omitted: 0,
            exception: None,
            started: body.started.clone(),
            started_by: Some("isolate"),
        };
        self.write_warning(&w);
    }

    /// The isolate runs `Halt` (`docs/spec/isolates.md` 13.3 step 2): the first one ends the
    /// program. An isolate the program started no longer runs its entry.
    pub(super) fn isolate_halted(&mut self) {
        let root = match &self.link.child {
            Some(c) => {
                c.body.entry_done.store(true, Ordering::Release);
                false
            }
            None => true,
        };
        self.link.program.halt(self.exit_code_byte(), root);
    }

    /// The root ended its program (`docs/spec/isolates.md` 13.1 step 2): whether it waits for
    /// the isolates still alive before its finishing stage.
    pub(super) fn waits_for_isolates(&mut self, kind: &ExitKind) -> bool {
        if self.link.child.is_some() {
            return false;
        }
        self.main_ended();
        // Looked at once the program is ending: an isolate that leaves after this wakes the
        // root, whichever ends first
        if !self.link.program.end_with_live() {
            return false;
        }
        self.link.draining = Some(kind.clone());
        self.start_grace();
        true
    }

    /// Whether another isolate of the program runs: one alive that is not made yet, or that has
    /// a task it can run (it did not wait since it was last woken). An isolate whose tasks all
    /// wait (for the host, a channel, a future, a timer) does not. A runtime whose clock moves
    /// only when nothing runs (a stopped clock of tests) does not move it while this holds
    /// (`docs/spec/isolates.md` 13.6).
    pub fn isolates_running(&self) -> bool {
        let own = self.link.child.as_ref().map(|c| &*c.body);
        self.link.program.runs_other(own)
    }

    /// Past the grace period in the root: the isolates still alive, abandoned
    /// (`docs/spec/isolates.md` 13.6).
    pub(super) fn abandon_isolates(&mut self) -> Vec<IsolateReport> {
        if self.link.child.is_some() {
            return Vec::new();
        }
        let mut live = self.link.program.abort_live();
        live.sort_by_key(|b| b.number);
        live.iter()
            .map(|b| IsolateReport {
                isolate: b.number,
                name: b.name.clone(),
                started: b.started.clone(),
                tasks: b.lock().report.clone(),
            })
            .collect()
    }

    /// `IsolateInfo(Kind)` (`I199`): root (0), number (1), or parallel test root (2;
    /// `docs/spec/isolates.md` 12.7, 15.2).
    pub(super) fn op_isolate_info(&mut self, ra: usize, rb: usize) -> Step {
        self.task.regs[ra] = match self.task.regs[rb] {
            INFO_IS_MAIN => i64::from(self.is_main()),
            INFO_NUMBER => self.link.number as i64,
            INFO_PARALLEL_TEST => i64::from(
                self.is_main()
                    && self
                        .link
                        .template
                        .as_ref()
                        .is_some_and(|c| c.parallel_tests),
            ),
            k => return Step::Fatal(format!("`IsolateInfo` of kind {k}")),
        };
        Step::Continue
    }

    /// The settings the isolate was started with (`None` only in an isolate that cannot start
    /// others).
    pub(super) fn started_config(&self) -> Option<&IsolateConfig> {
        self.link.template.as_ref()
    }

    /// The isolates of the program alive, the main one counted.
    pub(super) fn live_isolates(&self) -> usize {
        1 + self.link.program.live_count()
    }

    /// Whether the isolate is the main one: a root (`docs/spec/isolates.md` 12.1, 15).
    pub(super) fn is_main(&self) -> bool {
        self.link.number == 0
    }

    /// The random seed `q` of the isolate (`docs/spec/isolates.md` 15.3): fixed when it was
    /// made, or else taken from the host's source of random numbers the first time (8 bytes,
    /// little-endian). An error without a source, or when it fails (it is asked again next
    /// time).
    pub(super) fn random_seed(&mut self) -> Result<u64, SeedError> {
        if let Some(q) = self.link.random_seed {
            return Ok(q);
        }
        let q = self.fresh_seed()?;
        self.link.random_seed = Some(q);
        Ok(q)
    }

    /// `IsolateName` (`I189`; `docs/spec/isolates.md` 12.7): `rA :=` the name of the isolate
    /// (empty: none).
    pub(super) fn op_isolate_name(&mut self, ra: usize) -> Step {
        let name = self.link.name.as_deref().unwrap_or("");
        let text = match PStr::from_text(name) {
            Ok(t) => t,
            Err(OutOfMemory) => return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory")),
        };
        let x = match self.alloc_string(text) {
            Ok(x) => x,
            Err(e) => return Step::Error(e),
        };
        match self.put(ra, x) {
            Ok(()) => Step::Continue,
            Err(b) => Step::Fatal(b.message),
        }
    }

    /// `IsolateSetLimit(Bytes)` (`I202`; `docs/spec/isolates.md` 15.4): the memory limit of the
    /// isolate becomes `r(B)` bytes (0: none; not negative, which `Puy.Runtime` checks), unless
    /// that is above the limit it was started with. `rA` is 0.
    pub(super) fn op_isolate_set_limit(&mut self, ra: usize, rb: usize) -> Step {
        let limit = match self.task.regs[rb] {
            0 => None,
            // Beyond the address space, which no limit reaches either
            n => Some(usize::try_from(n).unwrap_or(usize::MAX)),
        };
        if let Some(start) = self.link.start_limit
            && limit.is_none_or(|l| l > start)
        {
            return Step::Error(rt(
                exc::INVALID_OPERATION,
                format!(
                    "the memory limit of this isolate cannot be raised above {start} bytes, the limit it was started with"
                ),
            ));
        }
        self.heap.set_limit(limit);
        self.task.regs[ra] = 0;
        Step::Continue
    }

    /// `ProcessSetLimit(Bytes)` (`I203`; `docs/spec/isolates.md` 15.4): asks the host to make
    /// the memory limit of the process `r(B)` bytes (0: none; not negative). A host that
    /// refuses, or has no `MemoryStats`: `ENotSupportedException`. `rA` is 0.
    pub(super) fn op_process_set_limit(&mut self, ra: usize, rb: usize) -> Step {
        let limit = match self.task.regs[rb] {
            0 => None,
            n => Some(usize::try_from(n).unwrap_or(usize::MAX)),
        };
        let r = match self.host.memory.as_deref() {
            Some(m) => m.set_limit(limit).map_err(|e| e.message),
            None => Err(PROCESS_LIMIT_REFUSED.to_string()),
        };
        if let Err(message) = r {
            return Step::Error(rt(exc::NOT_SUPPORTED, message));
        }
        self.task.regs[ra] = 0;
        Step::Continue
    }
}

/// The message of `TMemory.SetLimit` without a `MemoryStats` (the default refusal's).
const PROCESS_LIMIT_REFUSED: &str =
    "the host does not allow changing the memory limit of the process";

/// What the order of a child is multiplied by before it is mixed with its parent's seed
/// (`docs/spec/isolates.md` 15.3).
const CHILD_SEED_STEP: u64 = 0x9E37_79B9_7F4A_7C15;

/// The random seed of the `k`th isolate (from 1) a parent of seed `parent` started with
/// `TIsolate.Run` / `TIsolate.Detached` (`docs/spec/isolates.md` 15.3):
/// `mix64(parent xor (k * $9E3779B97F4A7C15))`, the product cut to 64 bits.
pub(super) fn child_random_seed(parent: u64, k: u64) -> u64 {
    super::hash::mix64(parent ^ k.wrapping_mul(CHILD_SEED_STEP))
}

/// What the order of an isolate of the pool is multiplied by (`docs/spec/isolates.md` 15.3).
const POOL_SEED_STEP: u64 = 0xC2B2_AE3D_27D4_EB4F;

/// The random seed of the `p`th isolate (from 1) of the pool of `TParallel` of a parent of seed
/// `parent` (`docs/spec/isolates.md` 15.3): `mix64(parent xor (p * $C2B2AE3D27D4EB4F))`.
pub(super) fn pool_random_seed(parent: u64, p: u64) -> u64 {
    super::hash::mix64(parent ^ p.wrapping_mul(POOL_SEED_STEP))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::Module;
    use crate::source::MemorySourceProvider;
    use puy_host::{HostError, HostSet};

    // `mix64(q xor (k * $9E3779B97F4A7C15))` (`docs/spec/isolates.md` 15.3), the values worked
    // out from the definition of `mix64` in `docs/spec/equality.md` 7.2.
    #[test]
    fn child_random_seed_follows_the_definition() {
        for (q, k, seed) in [
            (42, 1, 0xBDD7_3226_2FEB_6E95),
            (42, 2, 0xD963_9A00_6C85_ADB0),
            (0, 1, 0xE220_A839_7B1D_CDAF),
            (u64::MAX, 3, 0x8F33_8340_13B3_1F7C),
        ] {
            assert_eq!(child_random_seed(q, k), seed, "{q} {k}");
        }
    }

    /// Keeps the starts it is asked for, running none; refuses the next one while its flag is
    /// set.
    #[derive(Default)]
    struct KeepStarts(Mutex<Vec<puy_host::IsolateStart>>, AtomicBool);

    impl IsolateHost for KeepStarts {
        fn spawn(&self, start: puy_host::IsolateStart) -> Result<(), HostError> {
            if self.1.swap(false, Ordering::Relaxed) {
                return Err(HostError::other("refused"));
            }
            self.0.lock().expect("not poisoned").push(start);
            Ok(())
        }

        fn host_set(&self) -> HostSet {
            HostSet::empty()
        }

        fn parallelism(&self) -> u32 {
            1
        }
    }

    impl KeepStarts {
        fn take(&self) -> Vec<Start> {
            std::mem::take(&mut *self.0.lock().expect("not poisoned"))
                .into_iter()
                .map(|s| *s.into_inner::<Start>().expect("a start of this VM"))
                .collect()
        }
    }

    /// Runs `iso` until it waits (for the isolates it started).
    fn run_to_wait(iso: &mut Isolate) {
        loop {
            match iso.run(1000) {
                super::super::RunOutcome::BudgetExhausted => continue,
                super::super::RunOutcome::Waiting => return,
                other => panic!("{other:?}"),
            }
        }
    }

    /// The root isolate of the program `src`, its random seed 42, started on `starts`.
    fn start_root(src: &str, starts: &Arc<KeepStarts>) -> Isolate {
        start_root_with(src, starts, Arc::default())
    }

    /// [`start_root`] with the table of the runtime settings `settings`.
    fn start_root_with(
        src: &str,
        starts: &Arc<KeepStarts>,
        settings: Arc<puy_host::RuntimeSettings>,
    ) -> Isolate {
        let mut provider = MemorySourceProvider::new();
        let out = crate::driver::compile(
            "t.pas",
            src.as_bytes().to_vec(),
            &mut provider,
            &crate::driver::test_options(),
        );
        assert!(
            !out.diagnostics.iter().any(|d| d.is_error()),
            "{:#?}",
            out.diagnostics
        );
        let module =
            Arc::new(Module::decode(&out.module.expect("module"), crate::VERSION).unwrap());
        let host = HostSet {
            isolates: Some(Arc::clone(starts) as Arc<dyn IsolateHost>),
            ..HostSet::empty()
        };
        let config = IsolateConfig {
            hash_seed: super::super::HashSeed::Fixed(0),
            random_seed: Some(42),
            extensions: crate::driver::test_options().extensions,
            settings,
            ..Default::default()
        };
        let mut root = Isolate::new(module, host, config).unwrap();
        root.start_main(vec!["t.pas".into()]).unwrap();
        root
    }

    // A start the host refused does not count in the order of the children
    // (`docs/spec/isolates.md` 15.3): the child started after it gets the seed of a first child.
    #[test]
    fn refused_starts_do_not_count_for_child_seeds() {
        let src = "program T;
uses Puy.Tasks, Puy.Isolates;
begin
  var A := TIsolate.Detached(procedure begin end);
  try
    A.Wait;
  except
    on E: EIsolateInitError do ;
  end;
  var B := TIsolate.Detached(procedure begin end);
  B.Wait;
end.
";
        let starts = Arc::new(KeepStarts::default());
        starts.1.store(true, Ordering::Relaxed);
        let mut root = start_root(src, &starts);
        run_to_wait(&mut root);
        let seeds: Vec<_> = starts.take().iter().map(|s| s.config.random_seed).collect();
        assert_eq!(seeds, vec![Some(0xBDD7_3226_2FEB_6E95)]);
    }

    // The isolates of the pool of `TParallel` get their seeds from the order among the pool's
    // isolates, and do not count among the children (`docs/spec/isolates.md` 15.3): the child
    // started after them gets the seed of a first child.
    #[test]
    fn pool_seeds_are_counted_apart_from_children() {
        let src = "program T;
uses Puy.Tasks, Puy.Isolates;
var O: TParallelOptions;
begin
  O.MaxIsolates := 2;
  // Runs once the pool's isolates started and the program waits for them
  TTask.Future(procedure begin TIsolate.Detached(procedure begin end) end);
  TParallel.&For(1, 4, procedure(const I: Integer) begin end, O);
end.
";
        let starts = Arc::new(KeepStarts::default());
        let mut root = start_root(src, &starts);
        run_to_wait(&mut root);
        let seeds: Vec<_> = starts.take().iter().map(|s| s.config.random_seed).collect();
        assert_eq!(
            seeds,
            vec![
                Some(0xAA52_55FF_67BF_8BBF),
                Some(0x7275_A12C_91BF_9919),
                Some(0xBDD7_3226_2FEB_6E95)
            ]
        );
    }

    // The isolates the program starts get the root's table of the runtime settings
    // (`docs/design/logging.md` 7.2): the runtime reads the settings once, for the process.
    #[test]
    fn started_isolates_share_the_runtime_settings() {
        let src = "program T;
uses Puy.Tasks, Puy.Isolates;
begin
  var A := TIsolate.Detached(procedure begin end);
  A.Wait;
end.
";
        let mut table = puy_host::RuntimeSettings::new();
        table.set("io-threads", "4", puy_host::SettingSource::Environment);
        let settings = Arc::new(table);
        let starts = Arc::new(KeepStarts::default());
        let mut root = start_root_with(src, &starts, Arc::clone(&settings));
        run_to_wait(&mut root);
        let started = starts.take();
        assert_eq!(started.len(), 1);
        assert!(Arc::ptr_eq(&started[0].config.settings, &settings));
    }

    // A signal makes the program task raise where it waits, and a second one ends the program
    // past the grace period even with no clock to measure it (the default end of an embedder).
    #[test]
    fn second_interrupt_ends_the_program_past_the_grace_period() {
        let src = "program T;
uses Puy.Tasks, Puy.Isolates;
begin
  var A := TIsolate.Detached(procedure begin end);
  try
    A.Wait;
  finally
    A.Wait;
  end;
end.
";
        let starts = Arc::new(KeepStarts::default());
        let mut root = start_root(src, &starts);
        run_to_wait(&mut root);
        assert!(root.handle().interrupt(Signal::Int));
        // The first wait raised `EInterrupted`; the `finally` block waits again
        run_to_wait(&mut root);
        assert!(!root.handle().interrupt(Signal::Term));
        match root.run(1000) {
            super::super::RunOutcome::Finished(st) => {
                assert_eq!(st.signal, Some(Signal::Int));
                // The program task is among the tasks left, and the isolate never ran
                let report = st.unfinished.expect("the report of the tasks left");
                assert!(report.tasks.iter().any(|t| t.task == 0), "{report:?}");
                assert_eq!(report.isolates.len(), 1);
            }
            other => panic!("{other:?}"),
        }
    }

    // Abandoning a test's program also stops children that the host has yet to run.
    #[test]
    fn handle_abort_stops_children_before_their_first_run() {
        let src = "program T;
uses Puy.Tasks, Puy.Isolates;
begin
  var A := TIsolate.Detached(procedure begin while True do begin end end);
  TIsolate.Detached(procedure begin while True do begin end end);
  A.Wait;
end.
";
        let starts = Arc::new(KeepStarts::default());
        let mut root = start_root(src, &starts);
        run_to_wait(&mut root);
        root.handle().abort();
        let children = starts.take();
        assert_eq!(children.len(), 2);
        for start in children {
            let number = start.number;
            let mut child =
                Isolate::from_start(puy_host::IsolateStart::new(number, start)).unwrap();
            assert!(matches!(
                child.run(1000),
                super::super::RunOutcome::Finished(_)
            ));
        }
    }

    /// Counts the times it is woken.
    #[derive(Default)]
    struct CountWakes(AtomicU64);

    impl std::task::Wake for CountWakes {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    // The root looks at the table once the program is ending (`docs/spec/isolates.md` 13.1):
    // the last isolate that leaves after that wakes it, so it does not wait for the grace period.
    #[test]
    fn last_isolate_leaving_after_the_end_begins_wakes_the_root() {
        let program = Program::default();
        let wakes = Arc::new(CountWakes::default());
        program.set_root(Waker::from(Arc::clone(&wakes)));
        let body = Arc::new(IsolateBody::new(1, None, Vec::new()));
        assert!(program.add(&body));
        assert!(program.end_with_live());
        program.remove(&body);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
    }

    // The last isolate leaving before the program starts ending: the root sees an empty table
    // and does not wait (`docs/spec/isolates.md` 13.6).
    #[test]
    fn last_isolate_leaving_before_the_end_begins_leaves_nothing_to_wait_for() {
        let program = Program::default();
        let wakes = Arc::new(CountWakes::default());
        program.set_root(Waker::from(Arc::clone(&wakes)));
        let body = Arc::new(IsolateBody::new(1, None, Vec::new()));
        assert!(program.add(&body));
        program.remove(&body);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 0);
        assert!(!program.end_with_live());
    }

    // A child's random seed comes from its parent's and the order in which the parent started
    // it (`docs/spec/isolates.md` 15.3), not from a count shared by the root: the first child
    // of the first child gets the seed of a first child of its parent.
    #[test]
    fn child_seeds_follow_the_parent_and_its_order_of_starts() {
        let src = "program T;
uses Puy.Tasks, Puy.Isolates;
begin
  var A := TIsolate.Detached(
    procedure
    begin
      TIsolate.Detached(procedure begin end);
    end);
  TIsolate.Detached(procedure begin end);
  // Running on while the children start theirs
  A.Wait;
end.
";
        let starts = Arc::new(KeepStarts::default());
        let mut root = start_root(src, &starts);
        run_to_wait(&mut root);
        let children = starts.take();
        let seeds: Vec<_> = children.iter().map(|s| s.config.random_seed).collect();
        assert_eq!(
            seeds,
            vec![Some(0xBDD7_3226_2FEB_6E95), Some(0xD963_9A00_6C85_ADB0)]
        );
        let first = children.into_iter().next().expect("two children");
        let mut child = Isolate::from_start(puy_host::IsolateStart::new(1, first)).unwrap();
        run_to_wait(&mut child);
        let seeds: Vec<_> = starts.take().iter().map(|s| s.config.random_seed).collect();
        assert_eq!(seeds, vec![Some(0xE372_41C0_9304_F97F)]);
    }
}
