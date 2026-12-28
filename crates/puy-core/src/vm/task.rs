//! The execution state of a task (`docs/design/stackless-vm.md` 3.1, 3.8): what each lightweight
//! task (requirements §7.1) needs of its own, apart from what the isolate shares among its tasks.
//!
//! The isolate holds the running task by value ([`super::Isolate`]'s `task`), so that the fast
//! path reaches the registers and frames as directly as when they were fields of the isolate; the
//! [`Scheduler`] keeps the other tasks aside in a table of slots and swaps one in to run it
//! (`docs/spec/tasks.md` chapter 2, `docs/design/tasks.md` 3.1). The program task (the units'
//! `<init>`, `<main>`, the `<fini>`) is slot 0; the tasks `Puy.Tasks` starts take the others.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Wake, Waker};

use puy_ext::{AbandonToken, CancelMode, ExtFuture, ForeignWait};

use super::cancel::{Raised, Scope};
use super::heap::{BadRef, JobOrigin, JobStack};
use super::host::{Deliver, WAIT_IN_CALLBACK};
use super::{Isolate, PollError, RtError, RunOutcome, Slot, Step, VmError, exc, rt};

/// The number of a task: the generation of its slot in the high 32 bits, the slot in the low
/// ones (`docs/spec/bytecode.md` 2.25). Never 0: generations start at 1.
pub(super) type TaskId = i64;

/// The function of the boundary frame at the bottom of a task `Puy.Tasks` started: the task's
/// procedure runs above it, and returning to it ends the task. Its `ret_reg` holds the number of
/// its registers: `r0` takes the call, `r1` holds the procedure (a reference of the task's own).
/// Below `CALLBACK_FN` and `DTOR_FN`, so that one comparison tells the three from functions.
pub(super) const TASK_FN: u32 = u32::MAX - 2;

/// The registers of the boundary frame of a task.
pub(super) const TASK_REGS: u32 = 2;

/// The program task: slot 0, generation 1.
pub(super) const PROGRAM_TASK: TaskId = 1 << 32;

/// The number the `Waker` of the abandoned calls wakes (never a task's: generations start at 1).
const ABANDONED: TaskId = 0;

/// The number the `Waker` of what comes from outside the isolate wakes (another isolate's
/// cancellation, `Halt` or end; `isolate.rs`): slot 1 of generation 0, never a task's. Waking it
/// makes the runtime run the isolate, which looks at what came when `run` starts.
pub(super) const OUTSIDE: TaskId = 1;

/// The most slots of tasks: a wait token keeps the slot in its low [`TOKEN_SLOT_BITS`] bits.
const TOKEN_SLOT_BITS: u32 = 24;
pub(super) const MAX_TASKS: usize = 1 << TOKEN_SLOT_BITS;

/// The slot of a task.
pub(super) fn task_slot(id: TaskId) -> usize {
    (id as u64 & 0xFFFF_FFFF) as usize
}

fn task_gen(id: TaskId) -> u32 {
    (id as u64 >> 32) as u32
}

fn task_id(slot: usize, generation: u32) -> TaskId {
    ((u64::from(generation) << 32) | slot as u64) as TaskId
}

/// The slot of the task a wait token belongs to (`docs/spec/tasks.md` 2.4): the token is a serial
/// number of the isolate above the slot, so a token is never made twice.
pub(super) fn token_slot(token: i64) -> usize {
    (token as u64 & ((1 << TOKEN_SLOT_BITS) - 1)) as usize
}

/// The hashing of the tables keyed by a number the VM gives out (a task's, a scope's): the
/// numbers are not chosen by the program, so a plain mix of the bits does.
#[derive(Default, Clone, Copy)]
pub(super) struct NumberHash;

impl std::hash::BuildHasher for NumberHash {
    type Hasher = NumberHasher;
    fn build_hasher(&self) -> NumberHasher {
        NumberHasher(0)
    }
}

/// The hasher of [`NumberHash`].
pub(super) struct NumberHasher(u64);

impl std::hash::Hasher for NumberHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(8) ^ u64::from(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }

    fn write_i64(&mut self, n: i64) {
        // The slot in the low bits and the generation in the high ones both reach the top bits
        self.0 = (n as u64 ^ (n as u64 >> 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

/// The tasks a wait on a token waits for (`docs/spec/tasks.md` 2.4, 9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenWait {
    /// None: only the token wakes it.
    Plain,
    /// The task (`Value`, `Wait`).
    For(TaskId),
    /// Any of the slot's `targets` (`WaitForAny`): a cycle only when every one leads back.
    Any,
    /// The children of a task group (the slot's `targets`), at its end: a cycle when one leads
    /// back. Neither a deadline nor a cancellation ends it (6.1).
    Group,
    /// `TTask.Select` (7.3): the token, the end of any of the slot's `targets`, or a timer wakes
    /// it. No edge: a channel case may wake it whatever the tasks do.
    Select,
    /// A lock (7.2): the owners the lock of this number has in [`Scheduler::locks`] are the
    /// tasks waited for (a cycle when one leads back), and the end of one wakes it. A lock
    /// without owners (`TSemaphore`) has no entry there, and the wait no edge.
    Lock(i64),
}

/// What a task is doing (`docs/spec/tasks.md` 9.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskState {
    /// The slot holds no task.
    Free,
    /// The running task (held by the isolate).
    Running,
    /// In the queue of runnable tasks.
    Ready,
    /// Waits on the token, and for the tasks `wait` says, which wake it by finishing.
    Token { token: i64, wait: TokenWait },
    /// Waits for a host call (its `Pending`), woken through its `Waker`.
    Host,
    /// Waits on the timer with the serial number `seq` (`clock.rs`).
    Timer { seq: u64 },
    /// The program task after `<main>`, while the other tasks run on (`docs/spec/tasks.md` 8.1).
    Done,
}

struct TaskSlot {
    generation: u32,
    state: TaskState,
    /// The serial number of the wait the task is in (or was in last): a timer set for a wait
    /// lives while the task is in that wait (`clock.rs`).
    wait: u64,
    /// The tasks that waited on a token for this one (some may have been woken since).
    waiters: Vec<TaskId>,
    /// The tasks a wait on a token for several waits for ([`TokenWait::Any`],
    /// [`TokenWait::Group`]).
    targets: Vec<TaskId>,
    /// The task while it does not run (`None` for the running task and a free slot).
    task: Option<Box<Task>>,
}

/// The queue a `Waker` puts the number of its task into, from any thread
/// (`docs/spec/tasks.md` 12.1). The isolate takes the numbers at the start of `run`; the runtime
/// may register a function called after each push, to wake its loop.
#[derive(Default)]
pub struct WakeQueue {
    woken: Mutex<Vec<i64>>,
    /// The wait tokens another isolate woke (a channel outside the heap;
    /// `docs/spec/isolates.md` 14.1): the task waiting on each, if it still does, runs again.
    tokens: Mutex<Vec<i64>>,
    /// Whether `tokens` may hold any, read without the lock on every choice of a task.
    has_tokens: std::sync::atomic::AtomicBool,
    notify: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Set by every wake, taken by the root that runs the isolate among its own
    /// (`local.rs`): whether it may run again since it last waited.
    woke: std::sync::atomic::AtomicBool,
    /// The isolate waits and no wake came since (`run` returned `Waiting`): another isolate does
    /// not count it as running ([`Isolate::isolates_running`]). Cleared by every wake.
    stopped: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for WakeQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WakeQueue")
            .field("stopped", &self.is_stopped())
            .finish_non_exhaustive()
    }
}

impl WakeQueue {
    /// Registers the function called after each wake (the runtime's notifier).
    pub fn set_notifier(&self, f: Box<dyn Fn() + Send + Sync>) {
        *self.notify.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    fn push(&self, id: TaskId) {
        self.woken
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(id);
        self.woke.store(true, std::sync::atomic::Ordering::Release);
        self.stopped
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.notify();
    }

    /// Wakes the task waiting on `token`, from any thread (a stale token wakes nobody).
    pub(super) fn push_token(&self, token: i64) {
        self.tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(token);
        self.has_tokens
            .store(true, std::sync::atomic::Ordering::Release);
        self.woke.store(true, std::sync::atomic::Ordering::Release);
        self.stopped
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.notify();
    }

    /// Calls the runtime's notifier, if any.
    pub(super) fn notify(&self) {
        if let Some(f) = &*self.notify.lock().unwrap_or_else(|e| e.into_inner()) {
            f();
        }
    }

    /// The isolate waits (`run` returned `Waiting`): stopped until the next wake. A wake
    /// pushed before this but not taken yet leaves it running; one pushed after clears it, as
    /// the wake clears the mark after it pushes.
    pub(super) fn set_stopped(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if !self.is_empty() {
            self.stopped
                .store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// The isolate runs again (woken, or its time came without a wake): another isolate counts
    /// it as running until it waits again.
    pub(super) fn clear_stopped(&self) {
        self.stopped
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// Whether the isolate waits and no wake came since ([`WakeQueue::set_stopped`]).
    pub(super) fn is_stopped(&self) -> bool {
        self.stopped.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Whether a wake came since the last call (`local.rs`).
    pub(super) fn take_woke(&self) -> bool {
        self.woke.swap(false, std::sync::atomic::Ordering::AcqRel)
    }

    fn take(&self) -> Vec<i64> {
        std::mem::take(&mut *self.woken.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn take_tokens(&self) -> Vec<i64> {
        if !self.has_tokens.load(std::sync::atomic::Ordering::Acquire) {
            return Vec::new();
        }
        let mut t = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        // Cleared under the lock: a token pushed after this sets it again
        self.has_tokens
            .store(false, std::sync::atomic::Ordering::Release);
        std::mem::take(&mut *t)
    }

    /// Whether a wake is waiting to be taken.
    pub fn is_empty(&self) -> bool {
        self.woken
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
            && self
                .tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
    }
}

/// The `Waker` of a task: wakes it through the isolate's [`WakeQueue`].
struct TaskWaker {
    queue: Arc<WakeQueue>,
    id: TaskId,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.queue.push(self.id);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.queue.push(self.id);
    }
}

/// The tasks of an isolate other than the running one, and the order they run in
/// (`docs/spec/tasks.md` 2.1).
pub(super) struct Scheduler {
    slots: Vec<TaskSlot>,
    /// The free slots, reused before the table grows.
    free: Vec<usize>,
    /// The runnable tasks, first in first out.
    pub(super) ready: VecDeque<TaskId>,
    pub(super) wakes: Arc<WakeQueue>,
    /// The number of the running task.
    pub(super) current: TaskId,
    /// The next serial number of a wait token.
    next_token: i64,
    /// The number of tasks waiting for a host call.
    pub(super) hosts: usize,
    /// The timers of the program's clock (`clock.rs`).
    pub(super) timers: super::clock::Timers,
    /// How `<main>` ended, while the other tasks run on before the program finishes
    /// (`docs/spec/tasks.md` 8.1).
    pub(super) main_end: Option<super::ExitKind>,
    /// A task other than the program task ran `Halt`: every task was canceled, and the
    /// program task's `ECanceledError` ends the program as `Halt` (`docs/spec/tasks.md` 8.2).
    pub(super) halting: bool,
    /// The isolate was sent a cancellation (`docs/spec/isolates.md` 12.6): its tasks were
    /// canceled, and those started from now on are canceled too.
    pub(super) isolate_canceled: bool,
    /// Another isolate ran `Halt` (`docs/spec/isolates.md` 13.3 step 4): the program task runs
    /// `Halt` at its next wait instead of raising there.
    pub(super) inject_halt: bool,
    /// The signal that interrupts the program (`docs/design/process.md` 7.1): the tasks are
    /// canceled for it (`EInterrupted`), and the program ends by it.
    pub(super) interrupt: Option<puy_host::Signal>,
    /// A second signal came: the grace period is over, whatever the clock says.
    pub(super) grace_over: bool,
    /// The time on the host's monotonic clock the tasks canceled at the end have to finish by
    /// (`docs/spec/tasks.md` 8.3; `None`: not ending, or no clock).
    pub(super) grace_due: Option<u64>,
    /// The waits of the tasks in the bodies of channels moved out of the heap (`channel.rs`).
    pub(super) outer: super::channel::OuterWaits,
    /// `IsolateConfig::shutdown_grace`.
    pub(super) grace: std::time::Duration,
    /// The grace period passed: the program ended without its finishing stage.
    pub(super) grace_expired: bool,
    /// The cancel scopes `ScopePush` entered and not left yet, by number (`ScopeCancel`).
    pub(super) scopes: HashMap<i64, Rc<Scope>, NumberHash>,
    /// The number of the last scope entered.
    pub(super) last_scope: i64,
    /// Where the finished tasks whose futures still live were started (W0030; `warn.rs`).
    pub(super) starts: HashMap<TaskId, Box<Start>, NumberHash>,
    /// Whether each function of the module is one of `Puy.Tasks` (made on the first start).
    pub(super) tasks_funcs: Vec<bool>,
    /// The calls of the host the tasks abandoned (`docs/spec/tasks.md` 5.4): polled when woken,
    /// dropped when done.
    pub(super) abandoned: Vec<HostCall>,
    /// The tasks whose call is held while the records it wrote are written (`ext_log.rs`), and
    /// whether it was woken meanwhile.
    held_calls: Vec<(TaskId, bool)>,
    /// The number of tasks started so far (a task's number in the reports; the program task is
    /// 0).
    started: u64,
    /// The first time a host call waited for is to be warned of (`warn.rs`; `None`: none is
    /// watched).
    pub(super) watch_due: Option<u64>,
    /// `IsolateConfig::long_host_operation` and `log` (`warn.rs`).
    pub(super) long_host_operation: std::time::Duration,
    pub(super) log: crate::log::LogConfig,
    /// What the running call of an extension asked for its wait (`ext.rs`).
    pub(super) call_wait: super::ext::CallWait,
    /// The abandoned calls are polled ([`Isolate::poll_abandoned`]).
    pub(super) polls_abandoned: bool,
    /// The scope and cause of the exception about to be made for a cancel scope of the running
    /// task (`cancel.rs`).
    pub(super) raising: Option<(Rc<Scope>, super::cancel::Cause)>,
    /// The owners of the locks a task has waited for, by the lock's number (`LockOwner`;
    /// `docs/spec/tasks.md` 7.2, 9.2): the edges of the waits for a lock follow them.
    pub(super) locks: HashMap<i64, Vec<TaskId>, NumberHash>,
    /// The other way round: the locks of `locks` each task owns, so that the end of a task looks
    /// at its own locks only.
    held: HashMap<TaskId, Vec<i64>, NumberHash>,
    /// The state of the generator `TTask.Select` chooses among ready cases with (SplitMix64;
    /// `docs/spec/tasks.md` 7.3), made from the isolate's seed so that `Random` is left alone.
    pub(super) select_rng: u64,
    /// The host's mark "the call may be done where it is called" (`HostSet::inline`): set while
    /// the isolate has one live task, outside a scope with a deadline
    /// ([`Scheduler::update_inline`]).
    pub(super) inline: puy_host::InlineHint,
    /// The running task is under a cancel scope with a deadline ([`Isolate::scope_changed`]).
    pub(super) deadline_scope: bool,
}

impl Scheduler {
    pub(super) fn new() -> Scheduler {
        Scheduler {
            slots: vec![TaskSlot {
                generation: 1,
                state: TaskState::Running,
                wait: 0,
                waiters: Vec::new(),
                targets: Vec::new(),
                task: None,
            }],
            free: Vec::new(),
            ready: VecDeque::new(),
            wakes: Arc::new(WakeQueue::default()),
            current: PROGRAM_TASK,
            next_token: 1,
            hosts: 0,
            timers: super::clock::Timers::default(),
            main_end: None,
            halting: false,
            isolate_canceled: false,
            inject_halt: false,
            interrupt: None,
            grace_over: false,
            grace_due: None,
            grace: std::time::Duration::ZERO,
            outer: super::channel::OuterWaits::default(),
            grace_expired: false,
            scopes: HashMap::default(),
            last_scope: 0,
            starts: HashMap::default(),
            tasks_funcs: Vec::new(),
            abandoned: Vec::new(),
            held_calls: Vec::new(),
            started: 0,
            watch_due: None,
            long_host_operation: std::time::Duration::ZERO,
            log: crate::log::LogConfig::default(),
            call_wait: super::ext::CallWait::default(),
            polls_abandoned: false,
            raising: None,
            locks: HashMap::default(),
            held: HashMap::default(),
            select_rng: 0,
            inline: puy_host::InlineHint::default(),
            deadline_scope: false,
        }
    }

    /// Sets the host's mark "the call may be done where it is called" (`docs/spec/tasks.md` 3):
    /// a host call made with no other task to switch to may be done at once, unless a deadline
    /// is to stop the wait for it. Called whenever a task starts or ends, and whenever the
    /// running task's scopes change.
    pub(super) fn update_inline(&self) {
        self.inline.set(self.live() <= 1 && !self.deadline_scope);
    }

    /// `SelectRandom` (`I177`): a number from 0 to `n - 1` from the generator of `TTask.Select`,
    /// every one as likely (a draw in the uneven top of the range is drawn again). 0 if `n < 2`.
    pub(super) fn select_random(&mut self, n: i64) -> i64 {
        let Ok(n) = u64::try_from(n) else {
            return 0;
        };
        if n < 2 {
            return 0;
        }
        super::hash::splitmix64_below(&mut self.select_rng, n) as i64
    }

    /// `LockOwner` (`I179`): the task `task` holds the lock `lock` from now on (`hold`), or no
    /// longer does; `task` 0 with `hold` false forgets the lock (its object is destroyed).
    pub(super) fn lock_owner(&mut self, lock: i64, task: TaskId, hold: bool) {
        if hold {
            let owners = self.locks.entry(lock).or_default();
            if !owners.contains(&task) {
                owners.push(task);
                self.held.entry(task).or_default().push(lock);
            }
        } else if task == 0 {
            for t in self.locks.remove(&lock).unwrap_or_default() {
                self.forget_held(t, lock);
            }
        } else if let Some(owners) = self.locks.get_mut(&lock) {
            owners.retain(|&t| t != task);
            self.forget_held(task, lock);
        }
    }

    /// The task `task` no longer owns the lock `lock` (the reverse table of [`Scheduler::locks`]).
    fn forget_held(&mut self, task: TaskId, lock: i64) {
        if let Some(locks) = self.held.get_mut(&task) {
            locks.retain(|&l| l != lock);
            if locks.is_empty() {
                self.held.remove(&task);
            }
        }
    }

    /// The task `id` finished: it no longer owns a lock, and the tasks waiting for a lock it
    /// owned are woken (it finished without releasing it; `docs/spec/tasks.md` 7.2).
    fn drop_lock_owner(&mut self, id: TaskId) {
        let Some(held) = self.held.remove(&id) else {
            return;
        };
        for lock in &held {
            if let Some(owners) = self.locks.get_mut(lock) {
                owners.retain(|&t| t != id);
            }
        }
        let waiting = self.tasks_where(
            |s| matches!(s, TaskState::Token { wait: TokenWait::Lock(l), .. } if held.contains(&l)),
        );
        for w in waiting {
            self.make_ready(w);
        }
    }

    /// The number of live tasks, the program task among them while it runs.
    pub(super) fn live(&self) -> usize {
        self.slots.len() - self.free.len() - usize::from(self.slots[0].state == TaskState::Done)
    }

    /// Whether the isolate has tasks other than the program task.
    pub(super) fn has_others(&self) -> bool {
        self.slots.len() > self.free.len() + 1
    }

    /// The state of a live task (`None`: finished, or not a task number).
    pub(super) fn state(&self, id: TaskId) -> Option<TaskState> {
        let s = self.slots.get(task_slot(id))?;
        (s.generation == task_gen(id) && s.state != TaskState::Free).then_some(s.state)
    }

    pub(super) fn set_state(&mut self, id: TaskId, state: TaskState) {
        let s = &mut self.slots[task_slot(id)];
        debug_assert_eq!(s.generation, task_gen(id));
        if s.state == TaskState::Host {
            self.hosts -= 1;
        }
        if state == TaskState::Host {
            self.hosts += 1;
        }
        s.state = state;
    }

    /// Makes a waiting task runnable: at the end of the queue (a task runnable already stays
    /// where it is).
    pub(super) fn make_ready(&mut self, id: TaskId) {
        if matches!(
            self.state(id),
            Some(TaskState::Ready | TaskState::Running) | None
        ) {
            return;
        }
        self.set_state(id, TaskState::Ready);
        self.ready.push_back(id);
    }

    /// A new slot for a task (`None`: [`MAX_TASKS`] reached), with the task's number and its
    /// `Waker`.
    pub(super) fn new_slot(&mut self) -> Option<(TaskId, Waker)> {
        let slot = match self.free.pop() {
            Some(s) => s,
            None if self.slots.len() < MAX_TASKS => {
                self.slots.push(TaskSlot {
                    generation: 0,
                    state: TaskState::Free,
                    wait: 0,
                    waiters: Vec::new(),
                    targets: Vec::new(),
                    task: None,
                });
                self.slots.len() - 1
            }
            None => return None,
        };
        let s = &mut self.slots[slot];
        s.generation = s.generation.wrapping_add(1).max(1);
        s.state = TaskState::Ready;
        let id = task_id(slot, s.generation);
        self.update_inline();
        Some((id, self.waker(id)))
    }

    /// A new wait of the task `id`: its serial number, which the timers set for it name.
    pub(super) fn next_wait(&mut self, id: TaskId) -> u64 {
        let seq = self.timers.next_seq();
        self.slots[task_slot(id)].wait = seq;
        seq
    }

    /// Whether the task `id` still waits in the wait `seq` (a timer set for it is live).
    pub(super) fn waits(&self, id: TaskId, seq: u64) -> bool {
        Self::slot_waits(&self.slots, id, seq)
    }

    fn slot_waits(slots: &[TaskSlot], id: TaskId, seq: u64) -> bool {
        slots.get(task_slot(id)).is_some_and(|s| {
            s.generation == task_gen(id)
                && s.wait == seq
                && matches!(
                    s.state,
                    TaskState::Token { .. } | TaskState::Host | TaskState::Timer { .. }
                )
        })
    }

    /// Sets a timer after the task enters its wait, so compaction sees the new timer as live.
    pub(super) fn push_timer(&mut self, at: u64, seq: u64, id: TaskId) {
        debug_assert!(self.waits(id, seq));
        let slots = &self.slots;
        self.timers
            .push(at, seq, id, |id, seq| Self::slot_waits(slots, id, seq));
    }

    /// The number of the next task started.
    fn next_serial(&mut self) -> u64 {
        self.started += 1;
        self.started
    }

    /// The `Waker` of the task `id`.
    pub(super) fn waker(&self, id: TaskId) -> Waker {
        Waker::from(Arc::new(TaskWaker {
            queue: Arc::clone(&self.wakes),
            id,
        }))
    }

    /// A `Waker` of the task `id` that also tells that it is its call that was woken.
    pub(super) fn call_waker(&self, id: TaskId) -> Waker {
        self.waker(-id)
    }

    /// The call of the task `id` is held.
    pub(super) fn call_held(&mut self, id: TaskId) {
        self.held_calls.push((id, false));
    }

    /// The calls of the task `id` that are held are to be polled when they are not any more.
    pub(super) fn wake_held(&mut self, id: TaskId) {
        for (_, woken) in self.held_calls.iter_mut().filter(|(t, _)| *t == id) {
            *woken = true;
        }
    }

    /// The call of the task `id` is not held any more: whether it was woken meanwhile.
    pub(super) fn call_let_go(&mut self, id: TaskId) -> bool {
        // One woken with the queue not looked at since wakes the task as any other does
        let found = self.held_calls.iter().rposition(|(t, _)| *t == id);
        found.is_some_and(|i| self.held_calls.remove(i).1)
    }

    /// Puts a task that does not run into its slot.
    pub(super) fn park(&mut self, task: Box<Task>) {
        let slot = task_slot(task.cold.id);
        debug_assert!(self.slots[slot].task.is_none());
        self.slots[slot].task = Some(task);
    }

    /// A task that does not run, if it is in its slot.
    fn parked(&self, id: TaskId) -> Option<&Task> {
        self.slots.get(task_slot(id))?.task.as_deref()
    }

    /// A task that does not run.
    pub(super) fn parked_mut(&mut self, id: TaskId) -> &mut Task {
        self.slots[task_slot(id)]
            .task
            .as_mut()
            .expect("a task that does not run is in its slot")
    }

    /// Takes a task out of its slot to run it.
    pub(super) fn unpark(&mut self, id: TaskId) -> Box<Task> {
        self.slots[task_slot(id)]
            .task
            .take()
            .expect("a task that does not run is in its slot")
    }

    /// Frees the slot of a task that finished: its number is never used again.
    pub(super) fn free_slot(&mut self, id: TaskId) {
        self.set_state(id, TaskState::Free);
        self.slots[task_slot(id)].waiters = Vec::new();
        self.slots[task_slot(id)].targets = Vec::new();
        self.free.push(task_slot(id));
        self.update_inline();
    }

    /// A new wait token of the running task.
    pub(super) fn new_token(&mut self) -> i64 {
        let t = (self.next_token << TOKEN_SLOT_BITS) | task_slot(self.current) as i64;
        self.next_token += 1;
        t
    }

    /// The task waiting on `token`, if one does.
    pub(super) fn token_waiter(&self, token: i64) -> Option<TaskId> {
        let slot = token_slot(token);
        let s = self.slots.get(slot)?;
        match s.state {
            TaskState::Token { token: t, .. } if t == token => Some(task_id(slot, s.generation)),
            _ => None,
        }
    }

    /// Records that the running task waits for `target` (woken when it finishes).
    pub(super) fn add_waiter(&mut self, target: TaskId) {
        let me = self.current;
        self.slots[task_slot(target)].waiters.push(me);
    }

    /// Whether the task `w` still waits on a token for the task `target`.
    fn waits_for(&self, w: TaskId, target: TaskId) -> bool {
        match self.state(w) {
            Some(TaskState::Token { wait, .. }) => match wait {
                TokenWait::Plain | TokenWait::Lock(_) => false,
                TokenWait::For(t) => t == target,
                TokenWait::Any | TokenWait::Group | TokenWait::Select => {
                    self.slots[task_slot(w)].targets.contains(&target)
                }
            },
            _ => false,
        }
    }

    /// The tasks still waiting on a token for the task `target` (woken when it finishes).
    pub(super) fn take_waiters(&mut self, target: TaskId) -> Vec<TaskId> {
        let mut waiters = std::mem::take(&mut self.slots[task_slot(target)].waiters);
        waiters.retain(|&w| self.waits_for(w, target));
        waiters
    }

    /// Sets the tasks the running task's wait for several waits for.
    pub(super) fn set_targets(&mut self, targets: Vec<TaskId>) {
        self.slots[task_slot(self.current)].targets = targets;
    }

    /// The tasks the task `id` waits for, and whether its wait needs every one of them to lead
    /// back for a cycle (`None`: it waits for no task; `docs/spec/tasks.md` 9.2).
    pub(super) fn wait_edges(&self, id: TaskId) -> Option<(&[TaskId], bool)> {
        let s = self.slots.get(task_slot(id))?;
        if s.generation != task_gen(id) {
            return None;
        }
        match &s.state {
            TaskState::Token {
                wait: TokenWait::For(t),
                ..
            } => Some((std::slice::from_ref(t), false)),
            TaskState::Token {
                wait: TokenWait::Any,
                ..
            } => Some((&s.targets, true)),
            TaskState::Token {
                wait: TokenWait::Group,
                ..
            } => Some((&s.targets, false)),
            TaskState::Token {
                wait: TokenWait::Lock(l),
                ..
            } => self.locks.get(l).map(|o| (o.as_slice(), false)),
            // A call of an extension waiting for tasks it started (`docs/spec/extensions.md`
            // 5.7): its future may wait for any one of them, so a cycle needs every one
            TaskState::Host => {
                let w = s.task.as_ref()?.cold.host_wait.as_ref()?;
                (!w.awaits.is_empty()).then_some((w.awaits.as_slice(), true))
            }
            _ => None,
        }
    }

    /// Whether the waits from the task `from` lead back to the task `me` (`docs/spec/tasks.md`
    /// 9.2): a wait for one task or a group's end leads back when one of its tasks does, a wait
    /// for any of several when all of them do. A task met again on the way counts as not leading
    /// back (the node that met it first looks at its other ways). Without recursion, so that a
    /// long chain of waits does not use the Rust stack.
    pub(super) fn leads_back(
        &self,
        from: TaskId,
        me: TaskId,
        memo: &mut HashMap<TaskId, Option<bool>>,
    ) -> bool {
        struct Node<'a> {
            id: TaskId,
            edges: &'a [TaskId],
            next: usize,
            every: bool,
            found: bool,
        }
        let mut stack: Vec<Node> = Vec::new();
        let mut visit = Some(from);
        let mut result: Option<bool> = None;
        loop {
            if let Some(n) = visit.take() {
                result = if n == me {
                    Some(true)
                } else if let Some(m) = memo.get(&n) {
                    Some(m.unwrap_or(false))
                } else {
                    match self.wait_edges(n) {
                        Some((edges, every)) if !edges.is_empty() => {
                            memo.insert(n, None);
                            stack.push(Node {
                                id: n,
                                edges,
                                next: 0,
                                every,
                                found: every,
                            });
                            None
                        }
                        _ => {
                            memo.insert(n, Some(false));
                            Some(false)
                        }
                    }
                };
            }
            let Some(top) = stack.last_mut() else {
                return result.unwrap_or(false);
            };
            if let Some(v) = result.take() {
                if top.every {
                    top.found &= v;
                } else {
                    top.found |= v;
                }
                if top.found != top.every {
                    // Settled: one way back (or, for any of several, one that is not) is enough
                    top.next = top.edges.len();
                }
            }
            if top.next < top.edges.len() {
                visit = Some(top.edges[top.next]);
                top.next += 1;
                continue;
            }
            let done = stack.pop().expect("the top node");
            memo.insert(done.id, Some(done.found));
            result = Some(done.found);
        }
    }

    /// The tasks waiting for a host call, in slot order.
    fn host_tasks(&self) -> impl Iterator<Item = TaskId> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.state == TaskState::Host)
            .map(|(k, s)| task_id(k, s.generation))
    }

    /// The live tasks in a state `f` accepts, in slot order.
    pub(super) fn tasks_where(&self, f: impl Fn(TaskState) -> bool) -> Vec<TaskId> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.state != TaskState::Free && f(s.state))
            .map(|(k, s)| task_id(k, s.generation))
            .collect()
    }

    /// Takes the tasks the `Waker`s woke: those still waiting for a host call become runnable
    /// (a late or stale wake is dropped; `docs/spec/tasks.md` 12.1). Returns whether one woke an
    /// abandoned call: they are to be polled ([`Isolate::poll_abandoned`]).
    #[must_use]
    pub(super) fn take_wakes(&mut self) -> bool {
        let tokens = self.wakes.take_tokens();
        if !self.outer.is_empty() {
            for token in tokens {
                if let Some(id) = self.token_waiter(token) {
                    self.make_ready(id);
                }
            }
        }
        // Without a wait in a body, a token that came late wakes nobody: it is dropped
        if self.hosts == 0 && self.abandoned.is_empty() && self.held_calls.is_empty() {
            // Nobody to wake; the queue is emptied all the same
            self.wakes.take();
            return false;
        }
        let mut abandoned = false;
        for id in self.wakes.take() {
            if id == ABANDONED {
                abandoned = true;
                continue;
            }
            // Of the call of a task ([`Scheduler::call_waker`])
            let (id, call) = (if id < 0 { -id } else { id }, id < 0);
            if call {
                // Or of a call the handler waits for meanwhile: the task looks at that one too
                self.wake_held(id);
            }
            if self.state(id) == Some(TaskState::Host) {
                self.make_ready(id);
            }
        }
        abandoned
    }
}

/// The state of one task.
pub(super) struct Task {
    /// The registers of all the task's frames (`docs/design/vm.md` 3.14: each frame's window
    /// follows its base; never shrinks).
    pub(super) regs: Vec<Slot>,
    /// The call frames, the running one last.
    pub(super) frames: Vec<Frame>,
    /// The suspendable host call the task waits for (`docs/design/stackless-vm.md` 3.3;
    /// `host.rs`).
    pub(super) pending: Option<Pending>,
    /// The active `Read` and `ReadLn` statements holding standard input, innermost last.
    pub(super) read_scopes: Vec<ReadScope>,
    /// What the fast path never reads, in a box of its own so that the running task held by the
    /// isolate stays as small as it was (`docs/design/tasks.md` 3.1).
    pub(super) cold: Box<TaskCold>,
}

/// An input statement holding standard input (`docs/spec/bytecode.md` 2.17).
pub(super) struct ReadScope {
    /// The frame depth (`frames.len()`) where the statement began.
    pub(super) depth: usize,
    /// True for `ReadLn`. Words and `Char`s in its own frame stay within the line, and an
    /// exception leaving the statement drops the rest of that line.
    pub(super) newline: bool,
}

/// The part of a task only the scheduler and the waits read.
pub(super) struct TaskCold {
    /// The task's number.
    pub(super) id: TaskId,
    /// The `pc` a wait on a token or `TaskYield` goes on at; the frame's `pc` stays at the
    /// instruction while it waits, so that unwinding from the wait starts there.
    pub(super) resume_pc: Option<u32>,
    /// The wait goes on with the exception of [`ALL_WAITING`].
    pub(super) all_waiting: bool,
    /// The task waits at the end of a task group: woken, it goes on whatever its scopes say.
    pub(super) group_wait: bool,
    /// Where the task was started (W0030), until it finishes.
    pub(super) start: Option<Box<Start>>,
    /// The `Waker` given to the futures the task waits for (made once, when the task starts).
    pub(super) waker: Waker,
    /// The release jobs of the task while it does not run (`docs/spec/tasks.md` 2.2;
    /// [`super::heap::Heap::swap_jobs`]).
    pub(super) jobs: JobStack,
    /// The task's number in the reports: in the order the tasks started, the program task 0.
    pub(super) serial: u64,
    /// The innermost cancel scope of the task (`cancel.rs`).
    pub(super) scope: Rc<Scope>,
    /// The root scope, which `ITask.Cancel` marks.
    pub(super) root: Rc<Scope>,
    /// The last exception raised for a cancel scope (boxed: few tasks ever have one).
    pub(super) raised: Option<Box<Raised>>,
    /// What the deadlines and the warnings read of the call the task waits for (`pending`; set
    /// with it).
    pub(super) host_wait: Option<Box<HostWait>>,
    /// How many of its host calls the task left behind (`docs/spec/tasks.md` 5.4), wrapping.
    pub(super) abandoned_calls: u32,
}

impl TaskCold {
    fn new(id: TaskId, waker: Waker, root: Rc<Scope>, serial: u64) -> Box<TaskCold> {
        Box::new(TaskCold {
            id,
            resume_pc: None,
            all_waiting: false,
            group_wait: false,
            start: None,
            waker,
            jobs: JobStack::default(),
            serial,
            scope: Rc::clone(&root),
            root,
            raised: None,
            host_wait: None,
            abandoned_calls: 0,
        })
    }
}

impl Task {
    /// The program task.
    pub(super) fn new(waker: Waker) -> Task {
        Task {
            regs: Vec::with_capacity(256),
            frames: Vec::with_capacity(16),
            pending: None,
            read_scopes: Vec::new(),
            cold: TaskCold::new(PROGRAM_TASK, waker, Scope::root(None), 0),
        }
    }

    /// A task `Puy.Tasks` starts: small at first (`docs/spec/tasks.md` 2.2), its registers grow
    /// as the program task's do.
    pub(super) fn spawned(id: TaskId, waker: Waker, root: Rc<Scope>, serial: u64) -> Task {
        Task {
            regs: Vec::new(),
            frames: Vec::with_capacity(4),
            pending: None,
            read_scopes: Vec::new(),
            cold: TaskCold::new(id, waker, root, serial),
        }
    }

    /// Whether code at frame depth `depth` runs inside a `ReadLn` statement of its own frame.
    pub(super) fn in_readln(&self, depth: usize) -> bool {
        self.read_scopes
            .last()
            .is_some_and(|scope| scope.depth == depth && scope.newline)
    }

    /// An exception was caught by a handler at frame depth `depth` (`None`: not caught): each
    /// input statement it left (run at that depth or deeper) ends. Returns whether a `ReadLn`
    /// ended, so the rest of the line can be dropped.
    pub(super) fn unwind_read_scopes(&mut self, depth: Option<usize>) -> bool {
        let keep = depth.map_or(0, |depth| {
            self.read_scopes
                .partition_point(|scope| scope.depth < depth)
        });
        let drop_line = self.read_scopes[keep..].iter().any(|scope| scope.newline);
        self.read_scopes.truncate(keep);
        drop_line
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Frame {
    pub(super) func: u32,
    pub(super) base: u32,
    pub(super) pc: u32,
    /// The caller's register to write the return value to (absolute position; [`Frame::ret`]),
    /// and in the top bit the mark of a frame whose `r0` holds a counted `Self` that leaving the
    /// frame lets go of ([`FRAME_COUNTED_SELF`]).
    pub(super) ret_reg: u32,
}

/// The mark in [`Frame::ret_reg`] of a frame `CallClosure` made for a method of a reference
/// counted class (`docs/spec/objects.md` 14.9): `r0` holds `Self`, counted. The bit is above any
/// register number (the stack limit keeps them far smaller).
pub(super) const FRAME_COUNTED_SELF: u32 = 1 << 31;

impl Frame {
    /// The caller's register the return value goes to.
    pub(super) fn ret(&self) -> u32 {
        self.ret_reg & !FRAME_COUNTED_SELF
    }

    /// Whether `r0` holds a counted `Self` ([`FRAME_COUNTED_SELF`]).
    pub(super) fn counted_self(&self) -> bool {
        self.ret_reg & FRAME_COUNTED_SELF != 0
    }
}

/// A call to a suspendable host function that was not done when first polled (`host.rs`): the
/// one shape every such call waits in (`docs/design/extensions.md` 3.7).
pub(super) struct Pending {
    /// The call, its result made into an owned value (its failure, the exception to raise).
    pub(super) call: HostCall,
    /// Where the result goes.
    pub(super) deliver: Deliver,
    /// The `pc` to go on at when done (the instruction after `CallHost`, or an instruction that
    /// runs again, such as an input instruction). On failure it is not advanced, so the report
    /// points at the instruction.
    pub(super) resume_pc: u32,
}

/// The work a [`Pending`] call waits for.
pub(super) enum HostCall {
    Future(ExtFuture),
    /// Of a function of a shared library, polled with the isolate
    /// ([`Isolate::poll_call`](super::Isolate::poll_call)).
    Foreign(Box<dyn ForeignWait>),
}

/// What the deadlines, the cancellation and the warnings read of the task's [`Pending`] call,
/// kept in [`TaskCold`] so that the running task held by the isolate stays as small as it was
/// (set with the call; read only while there is one).
pub(super) struct HostWait {
    /// What a deadline or a cancellation does to the call (`docs/spec/tasks.md` 5.4).
    pub(super) mode: CancelMode,
    /// The token the call took to learn that it was abandoned.
    pub(super) abandon: Option<AbandonToken>,
    /// The operation (`Console.Write`, the extension function's `Unit.Name`), for the reports
    /// of what the tasks wait for (`docs/spec/tasks.md` 9.3).
    pub(super) operation: String,
    /// The warning of a long operation (`None`: not watched, or warned already).
    pub(super) watch: Option<Watch>,
    /// The isolate whose result the call waits for (`IsolateAwait`): a deadline or a
    /// cancellation is sent on to it, and the task waits on for its result
    /// (`docs/spec/isolates.md` 12.6).
    pub(super) isolate: Option<Arc<super::isolate::IsolateBody>>,
    /// The tasks the call of an extension started (`ctx.spawn_call`; `docs/spec/extensions.md`
    /// 5.7) that have not finished.
    pub(super) spawned: Vec<TaskId>,
    /// Those of `spawned` its future waited for when last polled: the tasks the call waits for
    /// (`docs/spec/tasks.md` 9), set by [`Isolate::note_awaited`].
    pub(super) awaits: Vec<TaskId>,
    /// The `Waker` the call is polled with when it is not the task's own
    /// ([`Isolate::new_call_waker`]): the same as long as it waits, since what it waits for tells
    /// the tasks by it.
    pub(super) waker: Option<Waker>,
}

/// The watch of a host call for the warning of a long operation (W0029;
/// `docs/spec/tasks.md` 5.5).
pub(super) struct Watch {
    /// The operation (`Console.Write`, the extension function's `Unit.Name`).
    pub(super) operation: String,
    /// What it works on, if the call said.
    pub(super) target: Option<String>,
    /// The time on the host's monotonic clock to warn at.
    pub(super) due: u64,
}

/// Where a task was started, for W0030 (`docs/spec/tasks.md` 10.2): the frames of the code that
/// started it as (function, position), outermost first, without those of `Puy.Tasks` (a release
/// build keeps only the innermost function). The lines are looked up only for a warning.
pub(super) struct Start {
    /// The task's number in the reports.
    pub(super) serial: u64,
    pub(super) frames: Vec<(u32, u32)>,
    /// All the frames with their lines (`false`: the function alone).
    pub(super) full: bool,
}

/// The message of the `EDeadlockError` raised in every task waiting on a token when no task can
/// run any more and none waits for the host or a timer (`docs/spec/tasks.md` 9.1).
pub(super) const ALL_WAITING: &str = "all tasks in the isolate are waiting for each other";

/// The message of a wait for the running task itself (`docs/spec/tasks.md` 9.2).
pub(super) const WAIT_FOR_ITSELF: &str = "a task cannot wait for itself";

/// The message of a wait that would close a cycle of waits through the task numbered `serial`
/// (`docs/spec/tasks.md` 9.2).
fn cycle_message(serial: u64) -> String {
    format!(
        "waiting for task {serial} would never finish: the tasks wait for each other in a cycle"
    )
}

/// The message of a task started in the finishing stage (`docs/spec/tasks.md` 4).
const START_IN_FINI: &str = "cannot start a task during finalization";

impl Isolate {
    /// The queue the `Waker`s of the isolate's tasks put woken tasks into
    /// (`docs/spec/tasks.md` 12.1): a runtime registers its notifier there.
    pub fn wake_queue(&self) -> Arc<WakeQueue> {
        Arc::clone(&self.sched.wakes)
    }

    /// `TaskSpawn` (`I155`): a task that calls `proc_` (a reference of its own), at the end of
    /// the queue; the caller goes on (`docs/spec/tasks.md` 2.1). `parent` says the scope it
    /// starts under ([`Isolate::spawn_scope`]); `trace`, whether all the frames that started it
    /// are kept for W0030 (a debug build) or the function alone.
    pub(super) fn spawn_task(
        &mut self,
        proc_: Slot,
        parent: i64,
        trace: bool,
    ) -> Result<TaskId, RtError> {
        if proc_ == 0 {
            return Err(rt(exc::ACCESS_VIOLATION, super::NIL_ACCESS));
        }
        if !self.runs_program() {
            return Err(rt(exc::INVALID_OPERATION, START_IN_FINI));
        }
        // The task's reference, first: nothing below has to be undone if the value is bad
        if let Err(e) = self.heap.add_ref(proc_) {
            return Err(rt(exc::INVALID_OPERATION, e.message));
        }
        let room = TASK_REGS as usize * std::mem::size_of::<Slot>();
        let refused = if self.heap.account(room).is_err() {
            Some(rt(exc::OUT_OF_MEMORY, "out of memory"))
        } else {
            None
        };
        let slot = if refused.is_none() {
            self.sched.new_slot()
        } else {
            None
        };
        let Some((id, waker)) = slot else {
            let e = refused.unwrap_or_else(|| {
                self.heap.unaccount(room);
                rt(
                    exc::OUT_OF_MEMORY,
                    format!("too many tasks (at most {MAX_TASKS})"),
                )
            });
            if let Err(b) = self.heap.release(proc_) {
                return Err(rt(exc::INVALID_OPERATION, b.message));
            }
            return Err(e);
        };
        let serial = self.sched.next_serial();
        let start = self.start_of(serial, trace);
        let mut task = Task::spawned(id, waker, self.spawn_scope(parent), serial);
        task.cold.start = Some(start);
        // The language of the task that starts it (`docs/spec/stdlib/Puy.Translations/README.md`)
        self.res_strs.task_started(self.sched.current, id);
        // The fields of the scope of the log, likewise (`logging.rs`)
        if let Err(b) = self.log_scope_started(id) {
            return Err(rt(exc::INVALID_OPERATION, b.message));
        }
        task.regs.resize(TASK_REGS as usize, 0);
        task.regs[0] = proc_;
        // The boundary frame at `pc` 0: the procedure is entered when the task first runs
        task.frames.push(Frame {
            func: TASK_FN,
            base: 0,
            pc: 0,
            ret_reg: TASK_REGS,
        });
        self.sched.park(Box::new(task));
        self.sched.ready.push_back(id);
        #[cfg(any(test, feature = "instrument"))]
        self.trace_task_started(serial);
        Ok(id)
    }

    /// The job just opened, if any, goes to a task of its own, for which it is all there is to do:
    /// the task that let go of the instance waits, and the destructor is not to wait with it
    /// (`docs/spec/extensions.md` 5.4). An exception of the destructor goes with the task, and it
    /// inherits neither a deadline nor a cancellation. The job stays open where no task can start
    /// (the finishing stage, too many tasks).
    fn release_in_task(&mut self) {
        if !self.heap.job_open() || !self.runs_program() {
            return;
        }
        let Some((id, waker)) = self.sched.new_slot() else {
            return;
        };
        let serial = self.sched.next_serial();
        // Without frames, as a task whose end runs the last destructors
        let mut task = Task::spawned(id, waker, self.spawn_scope(0), serial);
        task.cold.jobs = self.heap.take_open_job();
        self.sched.park(Box::new(task));
        self.sched.ready.push_back(id);
        #[cfg(any(test, feature = "instrument"))]
        if let Some(trace) = self.trace().filter(|t| t.watches_tasks()) {
            trace.task_started(serial, None);
        }
    }

    /// Handles what an extension let go of while the task that last ran waits: a destructor runs in a
    /// task of its own ([`Isolate::release_in_task`]), or without one when that task goes on.
    pub(super) fn let_go_waiting(&mut self) -> Result<(), BadRef> {
        self.drain_ext_queue()?;
        self.release_in_task();
        if self.heap.job_open() {
            let depth = self.task.frames.len() as u32;
            self.heap.stamp_job(JobOrigin::Nested, depth);
        }
        Ok(())
    }

    /// No task is runnable: handles what an extension let go of in a poll since, for which the loop
    /// would wait until a task runs (`docs/spec/extensions.md` 5.4). It may make tasks runnable.
    #[cold]
    fn let_go_idle(&mut self) -> Result<(), BadRef> {
        // A cancellation does not wake the task that last ran, which waits here as the others do
        let id = self.sched.current;
        let waits = self
            .sched
            .state(id)
            .is_some_and(super::cancel::waits_cancelably);
        let was_canceled = waits && self.find_cause_current().cause.is_some();
        self.let_go_waiting()?;
        if waits && !was_canceled && self.find_cause_current().cause.is_some() {
            self.sched.make_ready(id);
        }
        Ok(())
    }

    /// The running task's procedure has to start, or returned to the boundary frame, or its
    /// frames are gone (the end of a task left over, or the destructors run by its end).
    pub(super) fn task_boundary(&mut self) -> Step {
        if let Some(fr) = self.task.frames.last_mut()
            && fr.func == TASK_FN
        {
            if fr.pc == 0 {
                // The first run: the procedure is called above the boundary (`enter_call`
                // writes the boundary's `pc`, which then tells that it has started)
                if let Err(e) = self.grow_regs(TASK_REGS as usize + 1) {
                    return Step::Error(e);
                }
                // The arguments of a task an extension started (`ext.rs`). Failing, the task
                // has started all the same: the exception ends it
                let n = match self.ext_task_args() {
                    Ok(n) => n,
                    Err(e) => {
                        self.task.frames[0].pc = 1;
                        return Step::Error(e);
                    }
                };
                let v = self.task.regs[0];
                let step = self.enter_callable(v, TASK_REGS as usize, n);
                self.task.frames[0].pc = 1;
                return step;
            }
            if let Err(b) = self.release_task_boundary() {
                return Step::Fatal(b.message);
            }
        }
        if self.heap.job_open() {
            self.heap.stamp_job(JobOrigin::TaskEnd, 0);
            return Step::Continue;
        }
        if self.heap.has_jobs() {
            // The destructors started by the end run first; their job ends with `Step::Boundary`
            return Step::Continue;
        }
        match self.finish_task() {
            Some(o) => Step::Done(Box::new(o)),
            None => Step::Continue,
        }
    }

    /// Whether a `Step::Boundary` is a task's: its boundary frame is on top, or the frames of a
    /// task that ended are gone.
    pub(super) fn at_task_boundary(&self) -> bool {
        self.task
            .frames
            .last()
            .map_or(self.sched.current != PROGRAM_TASK, |f| f.func == TASK_FN)
    }

    /// Takes the boundary frame of the running task off, letting go of its procedure.
    pub(super) fn release_task_boundary(&mut self) -> Result<(), BadRef> {
        let fr = self.task.frames.pop().expect("the boundary frame");
        debug_assert_eq!(fr.func, TASK_FN);
        let v = std::mem::take(&mut self.task.regs[fr.base as usize]);
        self.heap.release(v)?;
        self.log_scope_finished()?;
        // The result of a task an extension started goes to its future (`ext.rs`)
        self.ext_task_end()
    }

    /// The running task has no frame left: it finishes, the tasks waiting for it are woken, and
    /// the next task runs (`None`: it does).
    fn finish_task(&mut self) -> Option<RunOutcome> {
        let id = self.sched.current;
        debug_assert_ne!(id, PROGRAM_TASK, "the program task ends with the program");
        #[cfg(any(test, feature = "instrument"))]
        self.trace_task_ended();
        self.task.pending = None;
        for w in self.sched.take_waiters(id) {
            self.sched.make_ready(w);
        }
        self.stdin_left(id);
        self.sched.drop_lock_owner(id);
        self.res_strs.task_finished(id);
        self.drop_task_logs(id);
        // Read when its future is let go of (W0030)
        if let Some(start) = self.task.cold.start.take() {
            self.sched.starts.insert(id, start);
        }
        self.heap
            .unaccount(self.task.regs.len() * std::mem::size_of::<Slot>());
        let mut jobs = JobStack::default();
        self.heap.swap_jobs(&mut jobs);
        self.heap.drop_jobs(jobs);
        self.sched.free_slot(id);
        self.schedule()
    }

    /// Makes `id`, which is runnable, the running task. A finished task in its place is dropped;
    /// another one goes back to its slot.
    fn switch_to(&mut self, id: TaskId) {
        let old = self.sched.current;
        if id != old {
            let mut next = self.sched.unpark(id);
            std::mem::swap(&mut self.task, &mut next);
            let mut prev = next;
            // The release jobs and the lending table go with their task (2.2)
            self.heap.swap_jobs(&mut prev.cold.jobs);
            self.heap.swap_jobs(&mut self.task.cold.jobs);
            #[cfg(any(test, feature = "instrument"))]
            if let Some(p) = self.probe.as_deref_mut() {
                let look = super::probe::Look {
                    frames: &prev.frames,
                    memory: super::display::Memory {
                        heap: &self.heap,
                        regs: &prev.regs,
                        globals: &self.globals,
                    },
                };
                p.switch(look, self.task.cold.serial, self.sched.state(old).is_none());
            }
            if self.sched.state(old).is_some() {
                self.heap.park_loans(old);
                self.sched.park(prev);
            }
            self.heap.unpark_loans(id);
            self.sched.current = id;
            self.scope_changed();
        }
        self.sched.set_state(id, TaskState::Running);
    }

    /// The running task's step ended with `Waiting`: a host call it waits for (a wait on a
    /// token set its state already). Another task runs (`None`), or the run waits.
    pub(super) fn park_current(&mut self) -> Option<RunOutcome> {
        if self.heap.job_open() {
            let pc = self.task.frames.last().map_or(0, |f| f.pc);
            self.stamp_instr(pc);
        }
        if self.task.pending.is_some() {
            // A call that is not done is a wait: the chain may say to raise instead (5.4)
            let found = self.find_cause_current();
            if let Some((scope, cause)) = found.cause
                && !self.forward_cancel()
            {
                match self.pending_canceled(&scope) {
                    Ok(true) => {
                        let e = self.cancel_error(scope, cause);
                        return self.raise(e);
                    }
                    Ok(false) => {}
                    Err(e) => return self.poll_failed(e),
                }
            }
            let id = self.sched.current;
            self.wait_host(id, found.deadline);
        }
        #[cfg(any(test, feature = "instrument"))]
        self.probe_wait();
        self.schedule()
    }

    /// The running task `id` waits for its host call, polled and not done.
    fn wait_host(&mut self, id: TaskId, deadline: Option<u64>) {
        self.note_awaited();
        let seq = self.sched.next_wait(id);
        self.sched.set_state(id, TaskState::Host);
        self.watch_deadline(seq, deadline);
    }

    /// Whether a task waits for something outside the isolate (`docs/spec/tasks.md` 9.1): a host
    /// call, unless it is a call of an extension whose future waits for a task it started that
    /// has not finished (`docs/spec/extensions.md` 5.7). Such a call is woken by that task.
    fn waits_outside(&self) -> bool {
        // A wait in the body of a channel another isolate holds (`docs/spec/isolates.md` 14.1)
        if !self.sched.outer.is_empty()
            && self
                .sched
                .outer
                .outside_tokens()
                .any(|t| self.sched.token_waiter(t).is_some())
        {
            return true;
        }
        if self.sched.hosts == 0 {
            return false;
        }
        // The common case: no task an extension started runs, so no call waits for one
        if !self.ext_spawned_live() {
            return true;
        }
        self.sched.host_tasks().any(|id| {
            let task = if id == self.sched.current {
                Some(&self.task)
            } else {
                self.sched.parked(id)
            };
            let awaits = task
                .and_then(|t| t.cold.host_wait.as_ref())
                .map_or(&[][..], |w| w.awaits.as_slice());
            !awaits.iter().any(|&t| !self.task_done(t))
        })
    }

    /// A failure of polling a host call, as the run takes it.
    fn poll_failed(&mut self, e: PollError) -> Option<RunOutcome> {
        match e {
            PollError::Rt(e) => self.raise(e),
            PollError::Throw(x) => self.throw(x),
            PollError::Halt => self.halt(None),
            PollError::Fatal(e) => {
                self.flush_stdout().ok();
                Some(RunOutcome::Fatal(self.vm_error(e.message)))
            }
        }
    }

    /// The running task's host call meets a deadline or a cancellation of `scope`: what its
    /// cancel mode says (`docs/spec/tasks.md` 5.4). Returns whether the task raises now (the call
    /// is dropped, abandoned, or done with its result dropped); `false` when it completes first.
    fn pending_canceled(&mut self, scope: &Scope) -> Result<bool, PollError> {
        let mode = self
            .task
            .cold
            .host_wait
            .as_ref()
            .map_or(CancelMode::Drop, |w| w.mode);
        match mode {
            CancelMode::Drop => {
                self.task.pending = None;
            }
            CancelMode::Detach => self.abandon_pending(),
            CancelMode::Complete if scope.abandon => self.abandon_pending(),
            CancelMode::Complete => {
                let polled = self.poll_running_call();
                // Not the call's own failure, which is dropped as its result is: one the VM found
                if let Some(message) = self.polled() {
                    return Err(PollError::Fatal(super::heap::BadRef { message }));
                }
                if polled.is_pending() {
                    return Ok(false);
                }
                // Done: its result is dropped (a read of standard input waits as `Drop`, and its
                // bytes stay with the isolate; `input.rs`)
                self.task.pending = None;
            }
        }
        Ok(true)
    }

    /// The running task's host call waits for an isolate (`IsolateAwait`) and meets a deadline
    /// or a cancellation: the isolate is sent the cancellation, and the call is waited for as if
    /// nothing came (`docs/spec/isolates.md` 12.6). Returns whether it did.
    fn forward_cancel(&mut self) -> bool {
        match self
            .task
            .cold
            .host_wait
            .as_ref()
            .and_then(|w| w.isolate.as_ref())
        {
            Some(body) => {
                body.cancel();
                true
            }
            None => false,
        }
    }

    /// Moves the running task's host call to the abandoned calls, telling it through its token.
    fn abandon_pending(&mut self) {
        let mut p = self.task.pending.take().expect("a call is pending");
        if let Some(t) = self
            .task
            .cold
            .host_wait
            .as_mut()
            .and_then(|w| w.abandon.take())
        {
            t.abandon();
        }
        if let HostCall::Foreign(w) = &mut p.call {
            self.with_foreign(w, |w, ctx| w.abandoned(ctx));
        }
        let cold = &mut self.task.cold;
        cold.abandoned_calls = cold.abandoned_calls.wrapping_add(1);
        self.sched.abandoned.push(p.call);
        self.poll_abandoned();
    }

    /// Polls the abandoned calls, dropping those done with their results.
    fn poll_abandoned(&mut self) {
        let mut calls = std::mem::take(&mut self.sched.abandoned);
        if calls.is_empty() {
            return;
        }
        let waker = self.sched.waker(ABANDONED);
        let mut cx = Context::from_waker(&waker);
        self.sched.polls_abandoned = true;
        calls.retain_mut(|c| self.poll_call(c, &mut cx).is_pending());
        self.sched.polls_abandoned = false;
        self.sched.abandoned = calls;
    }

    /// Runs the next runnable task (`None`: it is the running task now, and goes on), or tells
    /// why none can: the run waits for the host or a timer, or no task will ever run again.
    pub(super) fn schedule(&mut self) -> Option<RunOutcome> {
        self.schedule_next(false)
    }

    /// [`Isolate::schedule`] at the start of `run`: with nothing runnable, the host calls waited
    /// for are polled again (`repoll`).
    pub(super) fn schedule_next(&mut self, repoll: bool) -> Option<RunOutcome> {
        self.wake_channel_waits();
        let mut polled = !repoll;
        // The real clock is read once for the whole choice
        let mut now = None;
        loop {
            if self.sched.take_wakes() {
                self.poll_abandoned();
            }
            self.fire_timers_read(&mut now);
            let next = self.sched.ready.pop_front();
            if next.is_some_and(|id| self.sched.state(id) != Some(TaskState::Ready)) {
                continue;
            }
            let Some(id) = next else {
                if !self.ext.queue.is_empty() && !self.ext.queue.is_taken() {
                    if let Err(e) = self.let_go_idle() {
                        return Some(self.fatal(e));
                    }
                    continue;
                }
                if self.sched.hosts > 0 {
                    // Idle on the host: a call waited for too long is warned of (W0029)
                    self.check_watches();
                }
                if self.waits_outside() {
                    if polled {
                        return Some(RunOutcome::Waiting);
                    }
                    // A runtime that runs again without waiting for a `Waker` (M5-89): every
                    // host call waited for is polled again (a future allows a spurious poll)
                    polled = true;
                    for t in self.sched.tasks_where(|s| s == TaskState::Host) {
                        self.sched.make_ready(t);
                    }
                    continue;
                }
                if self.has_timers() {
                    // The virtual clock moves on to the first timer; the real one is waited for
                    if self.advance_to_timer() {
                        continue;
                    }
                    return Some(RunOutcome::Waiting);
                }
                return self.stalled();
            };
            self.switch_to(id);
            if self.task.pending.is_some() {
                let found = self.find_cause_current();
                if let Some((scope, cause)) = found.cause
                    && !self.forward_cancel()
                {
                    let canceled = self.pending_canceled(&scope);
                    if let Ok(false) = canceled {
                        self.wait_host(id, None);
                        continue;
                    }
                    #[cfg(any(test, feature = "instrument"))]
                    self.probe_wait_over();
                    return match canceled {
                        Ok(_) => {
                            let e = self.cancel_error(scope, cause);
                            self.raise(e)
                        }
                        Err(e) => self.poll_failed(e),
                    };
                }
                let polled = self.poll_pending();
                #[cfg(any(test, feature = "instrument"))]
                if !matches!(polled, Ok(false)) {
                    self.probe_wait_over();
                }
                match polled {
                    Ok(true) => return None,
                    Ok(false) => {
                        // A wake or an early run can poll the future before its timer fires.
                        // The old timer was invalidated when the task became runnable.
                        self.wait_host(id, found.deadline);
                        continue;
                    }
                    Err(e) => return self.poll_failed(e),
                }
            }
            #[cfg(any(test, feature = "instrument"))]
            self.probe_wait_over();
            if let Some(pc) = self.task.cold.resume_pc.take() {
                let group = std::mem::take(&mut self.task.cold.group_wait);
                if std::mem::take(&mut self.task.cold.all_waiting) {
                    // Raised at the wait (the frame's `pc` is still there)
                    return self.raise(rt(exc::DEADLOCK, ALL_WAITING));
                }
                // A deadline or a cancellation raises at the wait it woke (5.3), except at the
                // end of a task group, which waits for its children whatever comes (6.1)
                if !group && let Some(e) = self.wake_check() {
                    return self.raise(e);
                }
                self.set_pc(pc);
            }
            return None;
        }
    }

    /// No task is runnable and none waits for the host or a timer: once `<main>` has ended and
    /// every other task has finished, the program finishes. Otherwise every task waiting on a
    /// token gets `EDeadlockError` at its wait, nothing would wake them (`docs/spec/tasks.md`
    /// 9.1); the ends of task groups are left out while other waits get it (their children then
    /// end).
    fn stalled(&mut self) -> Option<RunOutcome> {
        let waiting = self
            .sched
            .tasks_where(|s| matches!(s, TaskState::Token { .. }));
        if waiting.is_empty() {
            if let Some(kind) = self.sched.main_end.take() {
                self.switch_to(PROGRAM_TASK);
                return Some(self.end_program(kind));
            }
            return Some(RunOutcome::Fatal(VmError::internal("no task to run")));
        }
        let leaves: Vec<TaskId> = waiting
            .iter()
            .copied()
            .filter(|&id| {
                !matches!(
                    self.sched.state(id),
                    Some(TaskState::Token {
                        wait: TokenWait::Group,
                        ..
                    })
                )
            })
            .collect();
        let chosen = if leaves.is_empty() { waiting } else { leaves };
        for id in chosen {
            self.sched.make_ready(id);
            if id == self.sched.current {
                self.task.cold.all_waiting = true;
            } else {
                self.sched.parked_mut(id).cold.all_waiting = true;
            }
        }
        self.schedule()
    }

    /// `WaitTokenWait` / `WaitTokenWaitFor` (`I158`, `I159`): the running task waits on
    /// `token` (and for the task `target`, 0 for none), going on at `next` when woken.
    pub(super) fn wait_token(&mut self, token: i64, target: TaskId, next: u32) -> Step {
        if let Err(e) = self.token_check(token) {
            return Step::Error(e);
        }
        if target != 0 {
            if self.task_done(target) {
                self.set_pc(next);
                return Step::Continue;
            }
            if let Err(e) = self.check_cycle(&[target], false) {
                return Step::Error(e);
            }
        }
        let deadline = match self.wait_check() {
            Ok(d) => d,
            Err(e) => return Step::Error(e),
        };
        self.task.cold.resume_pc = Some(next);
        if target != 0 {
            self.sched.add_waiter(target);
        }
        let wait = if target != 0 {
            TokenWait::For(target)
        } else {
            TokenWait::Plain
        };
        let id = self.sched.current;
        let seq = self.sched.next_wait(id);
        self.sched.set_state(id, TaskState::Token { token, wait });
        self.watch_deadline(seq, deadline);
        Step::Waiting
    }

    /// Whether the task `id` has finished (or is the program task after `<main>`).
    fn task_done(&self, id: TaskId) -> bool {
        self.sched.state(id).is_none_or(|s| s == TaskState::Done)
    }

    /// The running task is about to wait for `targets` (all of them for a cycle if `every`):
    /// `EDeadlockError` if one is itself, or if the waits lead back to it (`docs/spec/tasks.md`
    /// 9.2).
    fn check_cycle(&mut self, targets: &[TaskId], every: bool) -> Result<(), RtError> {
        let me = self.sched.current;
        if targets.contains(&me) {
            return Err(rt(exc::DEADLOCK, WAIT_FOR_ITSELF));
        }
        // The common case: no task waited for waits for a task itself (nothing to walk)
        if targets.iter().all(|&t| self.sched.wait_edges(t).is_none()) {
            return Ok(());
        }
        let mut memo = HashMap::new();
        let mut back = None;
        for &t in targets {
            if self.sched.leads_back(t, me, &mut memo) {
                back.get_or_insert(t);
            } else if every {
                return Ok(());
            }
        }
        match back {
            Some(t) => Err(rt(exc::DEADLOCK, cycle_message(self.serial_of(t)))),
            None => Ok(()),
        }
    }

    /// The number in the reports of the live task `id`.
    pub(super) fn serial_of(&mut self, id: TaskId) -> u64 {
        if id == self.sched.current {
            self.task.cold.serial
        } else {
            self.sched.parked_mut(id).cold.serial
        }
    }

    /// `WaitTokenWaitTasks` (`I176`): the running task waits on `token` until one of the tasks
    /// in the array `tasks` finishes, going on at `next` (`docs/spec/tasks.md` 6). `group`: the
    /// end of a task group, which neither a deadline nor a cancellation ends, and which closes a
    /// cycle when one of the tasks leads back; otherwise (`WaitForAny`) all of them have to.
    pub(super) fn wait_tasks(&mut self, token: i64, tasks: Slot, group: bool, next: u32) -> Step {
        if let Err(e) = self.token_check(token) {
            return Step::Error(e);
        }
        let targets: Vec<TaskId> = match self.heap.elems(tasks) {
            Ok(e) => e.to_vec(),
            Err(b) => return Step::Fatal(b.message),
        };
        if targets.is_empty() || targets.iter().any(|&t| self.task_done(t)) {
            self.set_pc(next);
            return Step::Continue;
        }
        if let Err(e) = self.check_cycle(&targets, !group) {
            return Step::Error(e);
        }
        let deadline = if group {
            None
        } else {
            match self.wait_check() {
                Ok(d) => d,
                Err(e) => return Step::Error(e),
            }
        };
        self.task.cold.resume_pc = Some(next);
        self.task.cold.group_wait = group;
        for &t in &targets {
            self.sched.add_waiter(t);
        }
        self.sched.set_targets(targets);
        let wait = if group {
            TokenWait::Group
        } else {
            TokenWait::Any
        };
        let id = self.sched.current;
        let seq = self.sched.next_wait(id);
        self.sched.set_state(id, TaskState::Token { token, wait });
        self.watch_deadline(seq, deadline);
        Step::Waiting
    }

    /// The checks every wait on a token starts with: the token is the running task's, and the
    /// task is not in a callback from an extension.
    fn token_check(&self, token: i64) -> Result<(), RtError> {
        if token_slot(token) != task_slot(self.sched.current) {
            return Err(rt(
                exc::INVALID_OPERATION,
                "the wait token belongs to another task",
            ));
        }
        if self.ext_depth() > 0 {
            return Err(rt(exc::INVALID_OPERATION, WAIT_IN_CALLBACK));
        }
        Ok(())
    }

    /// `WaitTokenSelect` (`I178`): the running task waits on `token` until it is woken, one of
    /// the tasks in the array `tasks` finishes, or the program's monotonic clock reaches `at`
    /// (none if negative), going on at `next` (`docs/spec/tasks.md` 7.3). It does not wait if a
    /// task has finished or the time has come. The wait has no edge (a channel case may end it).
    pub(super) fn wait_select(&mut self, token: i64, tasks: Slot, at: i64, next: u32) -> Step {
        if let Err(e) = self.token_check(token) {
            return Step::Error(e);
        }
        let targets: Vec<TaskId> = if tasks == 0 {
            Vec::new()
        } else {
            match self.heap.elems(tasks) {
                Ok(e) => e.to_vec(),
                Err(b) => return Step::Fatal(b.message),
            }
        };
        if targets.iter().any(|&t| self.task_done(t)) {
            self.set_pc(next);
            return Step::Continue;
        }
        let at = u64::try_from(at).ok();
        if let Some(at) = at {
            let now = match self.clock.mono(&mut self.host) {
                Ok(n) => n as u64,
                Err(e) => return Step::Error(e),
            };
            if now >= at {
                self.set_pc(next);
                return Step::Continue;
            }
        }
        let deadline = match self.wait_check() {
            Ok(d) => d,
            Err(e) => return Step::Error(e),
        };
        self.task.cold.resume_pc = Some(next);
        for &t in &targets {
            self.sched.add_waiter(t);
        }
        self.sched.set_targets(targets);
        let id = self.sched.current;
        let seq = self.sched.next_wait(id);
        self.sched.set_state(
            id,
            TaskState::Token {
                token,
                wait: TokenWait::Select,
            },
        );
        if let Some(at) = at {
            self.sched.push_timer(at, seq, id);
        }
        self.watch_deadline(seq, deadline.filter(|d| at.is_none_or(|a| *d < a)));
        Step::Waiting
    }

    /// `WaitTokenWaitLock` (`I180`): the running task waits on `token` for the owners of the lock
    /// `lock` (none if it has no entry in [`Scheduler::locks`]), going on at `next` (`docs/spec/tasks.md` 7.2). The end of an owner wakes
    /// it, and does not let it wait if it has come already; an owner that leads back to the task
    /// closes a cycle (9.2).
    pub(super) fn wait_lock(&mut self, token: i64, lock: i64, next: u32) -> Step {
        if let Err(e) = self.token_check(token) {
            return Step::Error(e);
        }
        let owners: Vec<TaskId> = self.sched.locks.get(&lock).cloned().unwrap_or_default();
        // An owner that finished (not the program task after `<main>`, which `TaskAlive` still
        // counts: `Puy.Tasks` would find the lock held and wait again at once)
        if owners.iter().any(|&t| self.sched.state(t).is_none()) {
            self.set_pc(next);
            return Step::Continue;
        }
        if !owners.is_empty()
            && let Err(e) = self.check_cycle(&owners, false)
        {
            return Step::Error(e);
        }
        let deadline = match self.wait_check() {
            Ok(d) => d,
            Err(e) => return Step::Error(e),
        };
        self.task.cold.resume_pc = Some(next);
        let id = self.sched.current;
        let seq = self.sched.next_wait(id);
        self.sched.set_state(
            id,
            TaskState::Token {
                token,
                wait: TokenWait::Lock(lock),
            },
        );
        self.watch_deadline(seq, deadline);
        Step::Waiting
    }

    /// `TaskYield` (`I161`) and `Sleep(0)`: the running task waits as on a timer that is already
    /// due, going to the end of the queue after the tasks whose timers are due, and goes on at
    /// `next` (`docs/spec/tasks.md` 2.1).
    pub(super) fn yield_task(&mut self, next: u32) -> Step {
        if self.ext_depth() > 0 {
            return Step::Error(rt(exc::INVALID_OPERATION, WAIT_IN_CALLBACK));
        }
        if let Err(e) = self.wait_check() {
            return Step::Error(e);
        }
        self.task.cold.resume_pc = Some(next);
        self.fire_timers();
        let id = self.sched.current;
        self.sched.set_state(id, TaskState::Ready);
        self.sched.ready.push_back(id);
        Step::Waiting
    }
}

/// Whether a function is one of `Puy.Tasks` (left out of the frames around a task boundary).
pub(super) fn tasks_unit_function(name: &str) -> bool {
    name.starts_with("Puy.Tasks.")
}

/// Whether an element of a stack trace is a boundary line (a task's, or an isolate's), not a frame.
pub(super) fn is_boundary(func: u32) -> bool {
    func == TASK_FN || func == super::transfer::ISOLATE_BOUNDARY
}

/// A boundary stores the number of omitted frames on its inner side in place of a line number.
pub(super) fn trace_boundary(marker: u32, omitted: usize) -> (u32, u32) {
    (marker, u32::try_from(omitted).unwrap_or(u32::MAX))
}

/// The elements of a stack trace (innermost first) with only the 16 innermost and the 16
/// outermost frames, and the number of frames left out (`docs/spec/diagnostics.md` chapter 8).
/// Boundary lines are kept without counting toward the limit. A boundary in the gap shows there
/// (`docs/spec/tasks.md` 4).
/// `vars` are the variables of the elements, which go with them.
fn keep_32_frames(
    mut trace: Vec<(u32, u32)>,
    vars: &mut Option<Box<super::heap::TraceVars>>,
) -> (Vec<(u32, u32)>, usize) {
    let frames = trace.iter().filter(|f| !is_boundary(f.0)).count();
    let drop = frames.saturating_sub(32);
    let mut n = 0usize;
    // Which elements stay, for `vars`
    let mut kept: Vec<bool> = Vec::with_capacity(trace.len());
    trace.retain_mut(|frame| {
        if is_boundary(frame.0) {
            let inner_drop = n.saturating_sub(16).min(drop);
            let omitted = (frame.1 as usize).saturating_add(inner_drop);
            *frame = trace_boundary(frame.0, omitted);
            kept.push(true);
            return true;
        }
        n += 1;
        let keep = n <= 16 || n > 16 + drop;
        kept.push(keep);
        keep
    });
    if let Some(vars) = vars {
        let mut kept = kept.into_iter();
        vars.frames.retain(|_| kept.next().unwrap_or(false));
    }
    (trace, drop)
}

impl Isolate {
    /// `TaskRethrowTrace` (`I163`): the stack trace of `x`, raised in a task and raised again
    /// where the task was waited for, becomes the frames of the task, the task boundary, and the
    /// frames of the running task (`docs/spec/tasks.md` 4). The frames of `Puy.Tasks` next to the
    /// boundary are left out; a later call replaces what follows the boundary.
    pub(super) fn rethrow_trace(&mut self, x: Slot) -> Result<(), BadRef> {
        self.rethrow_trace_at(x, TASK_FN)
    }

    /// `IsolateRethrowTrace` (`I181`): the stack trace of `x`, raised in another isolate and
    /// raised again where its future was waited for, becomes the frames of that isolate, the
    /// isolate boundary, and the frames of the running task (`docs/spec/isolates.md` 4.4, 14.2).
    /// The frames of `Puy.Tasks` and `Puy.Isolates` next to the boundary are left out; a later
    /// call replaces what follows the last isolate boundary.
    pub(super) fn rethrow_isolate_trace(&mut self, x: Slot) -> Result<(), BadRef> {
        self.rethrow_trace_at(x, super::transfer::ISOLATE_BOUNDARY)
    }

    /// The trace of `x` raised again across the boundary `marker` (a task's, or an isolate's).
    fn rethrow_trace_at(&mut self, x: Slot, marker: u32) -> Result<(), BadRef> {
        if x == 0 {
            return Ok(());
        }
        let (mut frames, mut omitted, mut vars) = match self.heap.exc_trace(x)? {
            Some(t) => (t.frames.clone(), t.omitted, t.vars.clone()),
            None => (Vec::new(), 0, None),
        };
        // A task's boundary is the first one after the last isolate boundary (`docs/spec/tasks.md`
        // 4; what comes before that is the sending isolate's, `docs/spec/isolates.md` 4.4); an
        // isolate's, the last one (the isolate's own task boundaries come before it)
        let iso = super::transfer::ISOLATE_BOUNDARY;
        let at = if marker == TASK_FN {
            let from = frames.iter().rposition(|f| f.0 == iso).map_or(0, |k| k + 1);
            frames[from..]
                .iter()
                .position(|f| f.0 == marker)
                .map(|k| from + k)
        } else {
            frames.iter().rposition(|f| f.0 == marker)
        };
        if let Some(k) = at {
            // Replace the waiting part and keep the omissions that preceded the boundary.
            omitted = frames[k].1 as usize;
            frames.truncate(k);
        }
        // The task's part, without the frames of the procedure `Puy.Tasks` ran it in (and, for an
        // isolate, those of `Puy.Isolates`: the loop of an isolate of the pool of `TParallel`;
        // `docs/spec/isolates.md` 17.3)
        while frames.last().is_some_and(|&(f, _)| {
            (f as usize) < self.module.funcs.len() && {
                let name = &self.module.funcs[f as usize].name;
                tasks_unit_function(name)
                    || (marker != TASK_FN && name.starts_with("Puy.Isolates."))
            }
        }) {
            frames.pop();
        }
        // The running task's frames, innermost first, without `Puy.Tasks`'s own
        let visible = self.visible_frames();
        let mut wait: Vec<(u32, u32)> = visible
            .into_iter()
            .rev()
            .map(|(func, line)| (func, self.trace_line(line)))
            .collect();
        let skip = wait
            .iter()
            .take_while(|&&(f, _)| {
                let name = &self.module.funcs[f as usize].name;
                tasks_unit_function(name)
                    || (marker != TASK_FN && name.starts_with("Puy.Isolates."))
            })
            .count();
        wait.drain(..skip);
        let task_part = frames.len();
        frames.push(trace_boundary(marker, omitted));
        frames.extend(wait);
        // The frames that wait get their variables when the exception is raised there
        if let Some(v) = &mut vars {
            v.frames.truncate(task_part);
            v.frames.resize(frames.len(), None);
        }
        let (out, drop) = keep_32_frames(frames, &mut vars);
        omitted += drop;
        self.heap.set_exc_trace(
            x,
            super::heap::Trace {
                frames: out,
                omitted,
                vars,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::transfer::ISOLATE_BOUNDARY;

    // Boundary lines stay without counting toward the 32 frames, and each remembers the number
    // omitted on its inner side (docs/spec/diagnostics.md 8, tasks.md 4).
    #[test]
    fn boundaries_not_counted_in_32_frames() {
        // 40 frames (numbered by their line) with a task boundary after the 20th and an isolate
        // boundary after the 38th
        let mut trace: Vec<(u32, u32)> = (1..=20).map(|l| (0, l)).collect();
        trace.push((TASK_FN, 0));
        trace.extend((21..=38).map(|l| (0, l)));
        trace.push((ISOLATE_BOUNDARY, 0));
        trace.extend((39..=40).map(|l| (0, l)));
        let (out, drop) = keep_32_frames(trace, &mut None);
        assert_eq!(drop, 8);
        let mut want: Vec<(u32, u32)> = (1..=16).map(|l| (0, l)).collect();
        want.push((TASK_FN, 4));
        want.extend((25..=38).map(|l| (0, l)));
        want.push((ISOLATE_BOUNDARY, 8));
        want.extend((39..=40).map(|l| (0, l)));
        assert_eq!(out, want);
    }

    // Boundary lines do not push 32 frames over the limit: nothing is left out.
    #[test]
    fn boundaries_do_not_push_32_frames_over() {
        let mut trace: Vec<(u32, u32)> = (1..=31).map(|l| (0, l)).collect();
        trace.push((TASK_FN, 0));
        trace.push((ISOLATE_BOUNDARY, 0));
        trace.push((0, 32));
        let (out, drop) = keep_32_frames(trace.clone(), &mut None);
        assert_eq!((out, drop), (trace, 0));
    }

    // `SelectRandom` stays within 0..n and gives each number about as often (Pascal cannot ask
    // for enough draws in a case to see the spread), and gives 0 below 2.
    #[test]
    fn select_random_covers_the_range_evenly() {
        let mut s = Scheduler::new();
        s.select_rng = 12345;
        for n in [0, 1, -3] {
            assert_eq!(s.select_random(n), 0, "{n}");
        }
        let mut counts = [0u32; 3];
        for _ in 0..30_000 {
            let k = s.select_random(3);
            assert!((0..3).contains(&k), "{k}");
            counts[k as usize] += 1;
        }
        for (k, c) in counts.iter().enumerate() {
            assert!((9_000..11_000).contains(c), "{k}: {c}");
        }
    }
}
