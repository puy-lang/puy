//! The pool of `TParallel` (`docs/spec/isolates.md` chapter 17).
//!
//! An isolate keeps the isolates `TParallel` handed chunks to in its pool ([`PoolLink::members`])
//! and uses them again (17.4). Each one runs `Puy.Isolates.PoolMain`: it waits outside the isolate
//! for a chunk (`PoolAwait` with no batch), makes the chunk's runner, function and items again
//! (`PoolTake`), runs the runner, which hands the results back (`PoolPut`), and waits for the
//! next chunk; after the idle time with nothing to do it retires and ends. The caller of `Map` /
//! `For` opens a batch (`PoolOp`), hands chunks to the pool (`PoolSubmit`) and waits outside the
//! isolate for each chunk to end (`PoolAwait`), reading its results (`PoolTake`).

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use puy_ext::{CancelMode, Value};

use super::host::{Deliver, WAIT_IN_CALLBACK};
use super::isolate::{IsolateBody, Outcome};
use super::task::{HostCall, HostWait, Pending, TaskState};
use super::transfer::{self, PackError, Packet};
use super::{Isolate, Step, rt};
use crate::bytecode::{SLOT_REF, exc};

/// What a chunk ended with, as the caller reads it.
#[derive(Debug)]
pub(super) enum ChunkEnd {
    /// The runner handed back its results.
    Value(Packet),
    /// The runner raised this exception.
    Failed(Packet),
    /// The runner stopped at the cancellation the caller sent it (17.3).
    Canceled,
    /// The isolate of the pool ended while it had the chunk (`<init>` failed, `Halt`): how it
    /// ended.
    Ended(Outcome),
}

#[derive(Debug, Default)]
struct BatchState {
    /// The chunks that ended and were not read yet, in the order they ended.
    ended: VecDeque<(i64, ChunkEnd)>,
    /// The task of the caller waiting for one.
    waker: Option<Waker>,
}

/// One call of `Map` / `For`: where the isolates of the pool put what their chunks ended with.
#[derive(Debug, Default)]
pub(super) struct Batch {
    state: Mutex<BatchState>,
}

impl Batch {
    fn lock(&self) -> MutexGuard<'_, BatchState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The chunk `index` ended: wakes the caller.
    pub(super) fn post(&self, index: i64, end: ChunkEnd) {
        let waker = {
            let mut st = self.lock();
            st.ended.push_back((index, end));
            st.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }
}

/// A chunk handed to an isolate of the pool.
#[derive(Debug)]
pub(super) struct Job {
    batch: Arc<Batch>,
    index: i64,
    /// The chunk's number in the pool, to tell its cancellation from a later chunk's.
    seq: u64,
    runner: Option<Packet>,
    func: Option<Packet>,
    items: Option<Packet>,
}

#[derive(Debug, Default)]
struct MemberState {
    /// The chunk handed to it and not taken yet.
    job: Option<Job>,
    /// The batch, index and number of the chunk it runs.
    running: Option<(Arc<Batch>, i64, u64)>,
    /// The number of the chunk the caller canceled.
    cancel: Option<u64>,
    /// It retired after the idle time: it takes no chunk any more.
    retired: bool,
    /// Its task waiting for a chunk.
    waker: Option<Waker>,
}

/// An isolate of the pool, as the isolate whose pool it is and the isolate itself share it.
#[derive(Debug)]
pub(super) struct Member {
    state: Mutex<MemberState>,
    pub(super) body: Arc<IsolateBody>,
}

impl Member {
    pub(super) fn new(body: Arc<IsolateBody>, job: Job) -> Member {
        Member {
            state: Mutex::new(MemberState {
                job: Some(job),
                ..MemberState::default()
            }),
            body,
        }
    }

    fn lock(&self) -> MutexGuard<'_, MemberState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hands it the chunk in `job` if it has nothing to do (taking it out), waking it. Returns
    /// whether it took the chunk.
    fn give(&self, job: &mut Option<Job>) -> bool {
        let waker = {
            let mut st = self.lock();
            if st.retired || st.job.is_some() || st.running.is_some() {
                return false;
            }
            st.job = job.take();
            st.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
        true
    }

    /// Cancels its chunks of `batch`: one not taken yet ends as canceled at once; the one it
    /// runs is sent the cancellation (17.3).
    fn cancel(&self, batch: &Arc<Batch>) {
        let (given, wake) = {
            let mut st = self.lock();
            let given = st
                .job
                .take_if(|j| Arc::ptr_eq(&j.batch, batch))
                .map(|j| j.index);
            let wake = match &st.running {
                Some((b, _, seq)) if Arc::ptr_eq(b, batch) => {
                    st.cancel = Some(*seq);
                    true
                }
                _ => false,
            };
            (given, wake)
        };
        if let Some(index) = given {
            batch.post(index, ChunkEnd::Canceled);
        }
        if wake {
            self.body.wake_own();
        }
    }

    /// The isolate of the pool ended (`outcome`): the chunk it had, if any, ends with that.
    /// Returns the outcome when it had none.
    pub(super) fn ended(&self, outcome: Outcome) -> Option<Outcome> {
        let had = {
            let mut st = self.lock();
            st.retired = true;
            match (st.job.take(), st.running.take()) {
                (Some(j), _) => Some((j.batch, j.index)),
                (None, Some((b, i, _))) => Some((b, i)),
                (None, None) => None,
            }
        };
        match had {
            Some((batch, index)) => {
                batch.post(index, ChunkEnd::Ended(outcome));
                None
            }
            None => Some(outcome),
        }
    }
}

/// The wait of an isolate of the pool for its next chunk.
struct AwaitJob(Arc<Member>);

impl Future for AwaitJob {
    type Output = Result<Value, puy_ext::PasError>;

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut st = self.0.lock();
        if st.job.is_some() || st.retired {
            return Poll::Ready(Ok(Value::Nothing));
        }
        st.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// The wait of the caller for a chunk of its batch to end.
struct AwaitChunk(Arc<Batch>);

impl Future for AwaitChunk {
    type Output = Result<Value, puy_ext::PasError>;

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut st = self.0.lock();
        if !st.ended.is_empty() {
            return Poll::Ready(Ok(Value::Nothing));
        }
        st.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// A batch the isolate opened.
struct OpenBatch {
    batch: Arc<Batch>,
    /// Keep every frame of where the isolates it starts were started (a debug build).
    full: bool,
    /// The chunk read last (`PoolAwait`), for `PoolOp` and `PoolTake`.
    current: Option<ChunkEnd>,
}

/// What an isolate knows of the pool: its own pool and batches, and, in an isolate of a pool, the
/// chunk it runs.
#[derive(Default)]
pub(super) struct PoolLink {
    /// The isolates of its pool, in the order they were started.
    members: Vec<Arc<Member>>,
    batches: HashMap<i64, OpenBatch>,
    last_batch: i64,
    /// The number of the last chunk handed out.
    last_seq: u64,
    /// In an isolate of a pool: what it shares with the isolate whose pool it is.
    pub(super) member: Option<Arc<Member>>,
    /// The chunk it took, until its values are taken.
    job: Option<Job>,
    /// The scope the runner of its chunk runs in (0: not entered yet).
    job_scope: i64,
    /// The number of the chunk whose cancellation was seen.
    canceled_seq: Option<u64>,
}

impl Drop for PoolLink {
    /// The isolate ends: the isolates of its pool are canceled, which ends them (17.4).
    fn drop(&mut self) {
        for m in &self.members {
            m.body.cancel();
        }
    }
}

/// The operations of `PoolOp` (`I206`; `docs/spec/bytecode.md` 2.26).
const OP_NESTED: i64 = 0;
const OP_BEGIN: i64 = 1;
const OP_CANCEL: i64 = 2;
const OP_END: i64 = 3;
const OP_OUTCOME: i64 = 4;
const OP_JOB_SCOPE: i64 = 5;
const OP_JOB_CANCELED: i64 = 6;
const OP_RETIRE: i64 = 7;
const OP_SETTLE: i64 = 8;

/// What `PoolTake` (`I190`) makes again.
const TAKE_RUNNER: i64 = 0;
const TAKE_FUNC: i64 = 1;
const TAKE_ITEMS: i64 = 2;
const TAKE_VALUE: i64 = 3;
const TAKE_ERROR: i64 = 4;

/// How the runner's chunk ended (`PoolPut`, `I191`).
const PUT_VALUE: i64 = 0;
const PUT_FAILED: i64 = 1;
const PUT_CANCELED: i64 = 2;

/// What `PoolOp` answers of the chunk read last (`OP_OUTCOME`).
const OUTCOME_VALUE: i64 = 0;
const OUTCOME_FAILED: i64 = 1;
const OUTCOME_CANCELED: i64 = 2;

/// The name of the isolates of the pool (`docs/spec/isolates.md` 17.4).
const MEMBER_NAME: &str = "parallel";

impl Isolate {
    fn open_batch(&mut self, id: i64) -> Result<&mut OpenBatch, Step> {
        self.link
            .pool
            .batches
            .get_mut(&id)
            .ok_or_else(|| Step::Fatal(format!("no batch {id} of `TParallel`")))
    }

    /// `PoolOp(Op, X)` (`I206`): `rA :=` the answer of the operation `rB` on `r(B+1)`.
    pub(super) fn op_pool_op(&mut self, ra: usize, rb: usize) -> Step {
        let (op, x) = (self.task.regs[rb], self.task.regs[rb + 1]);
        let r = match op {
            // `TParallel` runs in order in an isolate of a pool (17.4)
            OP_NESTED => i64::from(self.link.pool.member.is_some()),
            // A new batch, keeping every frame of where it starts isolates if `X` (17.4)
            OP_BEGIN => {
                let p = &mut self.link.pool;
                p.last_batch += 1;
                p.batches.insert(
                    p.last_batch,
                    OpenBatch {
                        batch: Arc::default(),
                        full: x != 0,
                        current: None,
                    },
                );
                p.last_batch
            }
            // Cancels the chunks of the batch still running (17.3); `OP_END` closes it too
            OP_CANCEL | OP_END => {
                let batch = match self.link.pool.batches.get(&x) {
                    Some(b) => Arc::clone(&b.batch),
                    None => return Step::Fatal(format!("no batch {x} of `TParallel`")),
                };
                for m in &self.link.pool.members {
                    m.cancel(&batch);
                }
                if op == OP_END {
                    self.link.pool.batches.remove(&x);
                }
                0
            }
            OP_OUTCOME => match self.open_batch(x) {
                Ok(b) => match b.current {
                    Some(ChunkEnd::Value(_)) => OUTCOME_VALUE,
                    Some(ChunkEnd::Canceled) => OUTCOME_CANCELED,
                    Some(_) => OUTCOME_FAILED,
                    None => return Step::Fatal("no chunk of `TParallel` read".into()),
                },
                Err(s) => return s,
            },
            // In an isolate of a pool: the scope the runner runs in
            OP_JOB_SCOPE => {
                self.link.pool.job_scope = x;
                // A cancellation that came before the scope was entered applies now
                self.pool_checks();
                0
            }
            // Whether the caller canceled the chunk it runs
            OP_JOB_CANCELED => {
                let Some(m) = &self.link.pool.member else {
                    return Step::Fatal("`PoolOp` of a chunk outside the pool".into());
                };
                let st = m.lock();
                let canceled =
                    matches!((&st.running, st.cancel), (Some((_, _, s)), Some(c)) if *s == c);
                i64::from(canceled)
            }
            // The idle time passed: retires unless a chunk came meanwhile (1: retired)
            OP_RETIRE => {
                let Some(m) = &self.link.pool.member else {
                    return Step::Fatal("`PoolOp` of a chunk outside the pool".into());
                };
                let mut st = m.lock();
                if st.job.is_some() {
                    0
                } else {
                    st.retired = true;
                    1
                }
            }
            // The chunk ended: the tasks it left are canceled; one still running (0: none)
            OP_SETTLE => self.settle_tasks(),
            _ => return Step::Fatal(format!("`PoolOp` {op}")),
        };
        self.task.regs[ra] = r;
        Step::Continue
    }

    /// Cancels the tasks but the running one, returning one of them still running (0: none;
    /// 17.4).
    fn settle_tasks(&mut self) -> i64 {
        let current = self.sched.current;
        let others: Vec<_> = self
            .sched
            .tasks_where(|s| s != TaskState::Done)
            .into_iter()
            .filter(|&id| id != current)
            .collect();
        for &id in &others {
            self.cancel_task(id);
        }
        others.first().copied().unwrap_or(0)
    }

    /// `PoolSubmit(Batch, Index, Main, Runner, Fn, Items)` (`I204`): packs the chunk `r(B+1)`
    /// of the batch `rB` — its runner `r(B+3)`, function `r(B+4)` and items `r(B+5)` — and hands
    /// it to an isolate of the pool that has nothing to do, starting one whose entry is the
    /// routine `r(B+2)` (`Puy.Isolates.PoolMain`) if there is none (17.2, 17.4). `rA` is 0. The
    /// contents of the items move where nothing else refers to them (3.2): `TMapBatch.Submit`
    /// and `TForBatch.Submit` make the array for this call and do not read it after it.
    pub(super) fn op_pool_submit(&mut self, ra: usize, rb: usize) -> Step {
        let regs = &self.task.regs;
        let (id, index, main, runner, func, items) = (
            regs[rb],
            regs[rb + 1],
            regs[rb + 2],
            regs[rb + 3],
            regs[rb + 4],
            regs[rb + 5],
        );
        let (batch, full) = match self.open_batch(id) {
            Ok(b) => (Arc::clone(&b.batch), b.full),
            Err(s) => return s,
        };
        let room = self.process_room();
        let packed = transfer::pack_entry(&mut self.heap, runner, room).and_then(|r| {
            let f = transfer::pack_entry(&mut self.heap, func, room)?;
            let i = transfer::pack(&mut self.heap, items, SLOT_REF, true, room)?;
            Ok((r, f, i))
        });
        let (runner, func, items) = match packed {
            Ok(p) => p,
            Err(PackError::OutOfMemory) => {
                return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory"));
            }
            Err(PackError::Bad(b)) => return Step::Fatal(b.message),
        };
        self.link.pool.last_seq += 1;
        let job = Job {
            batch,
            index,
            seq: self.link.pool.last_seq,
            runner: Some(runner),
            func: Some(func),
            items: Some(items),
        };
        // The isolates that retired leave the pool
        self.link.pool.members.retain(|m| !m.lock().retired);
        let mut job = Some(job);
        if self.link.pool.members.iter().any(|m| m.give(&mut job)) {
            self.task.regs[ra] = 0;
            return Step::Continue;
        }
        let entry = match transfer::pack_entry(&mut self.heap, main, room) {
            Ok(p) => p,
            Err(PackError::OutOfMemory) => {
                return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory"));
            }
            Err(PackError::Bad(b)) => return Step::Fatal(b.message),
        };
        let member = match self.start_isolate(entry, 0, full, Some(MEMBER_NAME.into()), -1, job) {
            Ok(super::isolate::Started {
                member: Some(m), ..
            }) => m,
            Ok(_) => return Step::Fatal("an isolate of the pool without its share".into()),
            Err(s) => return s,
        };
        self.link.pool.members.push(member);
        self.task.regs[ra] = 0;
        Step::Continue
    }

    /// `PoolAwait(Batch)` (`I205`): waits outside the isolate until a chunk of the batch `rB`
    /// ended, then `rA :=` its index (what it ended with is kept for `PoolOp` and `PoolTake`). In
    /// an isolate of a pool with `rB` 0: waits for its next chunk, then `rA :=` 1, or 0 once it
    /// retired.
    pub(super) fn op_pool_await(&mut self, ra: usize, rb: usize, pc: u32, next: u32) -> Step {
        let id = self.task.regs[rb];
        if id == 0 {
            let Some(m) = self.link.pool.member.clone() else {
                return Step::Fatal("`PoolAwait` of a chunk outside the pool".into());
            };
            let taken = {
                let mut st = m.lock();
                match st.job.take() {
                    Some(job) => {
                        st.running = Some((Arc::clone(&job.batch), job.index, job.seq));
                        st.cancel = None;
                        Some(Some(job))
                    }
                    None if st.retired => Some(None),
                    None => None,
                }
            };
            return match taken {
                Some(Some(job)) => {
                    // Running a chunk: W0031 warns of it (13.4)
                    m.body.set_entry_done(false);
                    self.link.pool.job = Some(job);
                    // Its scope is entered later (`OP_JOB_SCOPE`)
                    self.link.pool.job_scope = 0;
                    self.task.regs[ra] = 1;
                    self.set_pc(next);
                    Step::Continue
                }
                Some(None) => {
                    self.task.regs[ra] = 0;
                    self.set_pc(next);
                    Step::Continue
                }
                None => self.wait_outside(Box::pin(AwaitJob(m)), "TParallel", pc),
            };
        }
        let batch = match self.open_batch(id) {
            Ok(b) => Arc::clone(&b.batch),
            Err(s) => return s,
        };
        let ended = batch.lock().ended.pop_front();
        match ended {
            Some((index, end)) => {
                match self.open_batch(id) {
                    Ok(b) => b.current = Some(end),
                    Err(s) => return s,
                }
                self.task.regs[ra] = index;
                self.set_pc(next);
                Step::Continue
            }
            None => self.wait_outside(Box::pin(AwaitChunk(batch)), "TParallel", pc),
        }
    }

    /// The running task waits outside the isolate on `fut`, running the instruction at `pc`
    /// again when it is ready. A deadline or a cancellation drops the wait (17.3).
    fn wait_outside(
        &mut self,
        fut: std::pin::Pin<Box<dyn Future<Output = Result<Value, puy_ext::PasError>>>>,
        operation: &str,
        pc: u32,
    ) -> Step {
        let mut fut = fut;
        let waker = self.task.cold.waker.clone();
        if fut
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_ready()
        {
            // Ready now (another thread got there meanwhile): the instruction runs again
            self.set_pc(pc);
            return Step::Continue;
        }
        if self.ext_depth() > 0 {
            return Step::Error(rt(exc::INVALID_OPERATION, WAIT_IN_CALLBACK));
        }
        self.task.cold.host_wait = Some(Box::new(HostWait {
            mode: CancelMode::Drop,
            abandon: None,
            operation: operation.to_string(),
            watch: None,
            isolate: None,
            spawned: Vec::new(),
            waker: None,
            awaits: Vec::new(),
        }));
        self.task.pending = Some(Pending {
            call: HostCall::Future(fut),
            deliver: Deliver::Drop,
            resume_pc: pc,
        });
        Step::Waiting
    }

    /// `PoolTake(Which, Batch, Kind)` (`I190`): `rA :=` a value of a chunk made again here: in
    /// an isolate of a pool, its runner, function or items (`rB` 0 to 2); in the caller, the
    /// results of the chunk of the batch `r(B+1)` read last (3) or the exception it failed with
    /// (4).
    pub(super) fn op_pool_take(&mut self, ra: usize, rb: usize) -> Step {
        let (which, id) = (self.task.regs[rb], self.task.regs[rb + 1]);
        let v = match which {
            TAKE_RUNNER | TAKE_FUNC | TAKE_ITEMS => {
                let Some(job) = self.link.pool.job.as_mut() else {
                    return Step::Fatal("`PoolTake` without a chunk".into());
                };
                let p = match which {
                    TAKE_RUNNER => job.runner.take(),
                    TAKE_FUNC => job.func.take(),
                    _ => job.items.take(),
                };
                let Some(p) = p else {
                    return Step::Fatal("a value of a chunk taken twice".into());
                };
                match transfer::unpack(&mut self.heap, p) {
                    Ok(Ok(v)) => v,
                    Ok(Err(_)) => return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory")),
                    Err(b) => return Step::Fatal(b.message),
                }
            }
            TAKE_VALUE => {
                let b = match self.open_batch(id) {
                    Ok(b) => b,
                    Err(s) => return s,
                };
                let Some(ChunkEnd::Value(p)) = b.current.take() else {
                    return Step::Fatal("no results of a chunk to read".into());
                };
                match transfer::unpack(&mut self.heap, p) {
                    Ok(Ok(v)) => v,
                    Ok(Err(_)) => return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory")),
                    Err(b) => return Step::Fatal(b.message),
                }
            }
            TAKE_ERROR => {
                let b = match self.open_batch(id) {
                    Ok(b) => b,
                    Err(s) => return s,
                };
                let end = b.current.take();
                let x = match end {
                    Some(ChunkEnd::Failed(p)) => self.outcome_exception(Outcome::Failed(p)),
                    Some(ChunkEnd::Ended(o)) => self.outcome_exception(o),
                    _ => return Step::Fatal("no exception of a chunk to read".into()),
                };
                match x {
                    Ok(Ok(x)) => x,
                    Ok(Err(e)) => return Step::Error(e),
                    Err(b) => return Step::Fatal(b.message),
                }
            }
            _ => return Step::Fatal(format!("`PoolTake` {which}")),
        };
        match self.put(ra, v) {
            Ok(()) => Step::Continue,
            Err(b) => Step::Fatal(b.message),
        }
    }

    /// `PoolPut(Mode, V)` (`I191`): in an isolate of a pool, its chunk ended: with the results
    /// `r(B+1)` (`rB` 0), whose contents move where nothing else refers to them (3.2; the runner
    /// does not read them after this call), the others copied; with the exception `r(B+1)` (1);
    /// or canceled (2). Once a chunk put its end, a later one is not put. `rA` is 0.
    pub(super) fn op_pool_put(&mut self, ra: usize, rb: usize) -> Step {
        let (mode, v) = (self.task.regs[rb], self.task.regs[rb + 1]);
        let Some(m) = self.link.pool.member.clone() else {
            return Step::Fatal("`PoolPut` outside the pool".into());
        };
        let running = m.lock().running.clone();
        let Some((batch, index, _)) = running else {
            self.task.regs[ra] = 0;
            return Step::Continue;
        };
        let end = match mode {
            PUT_VALUE => {
                let room = self.process_room();
                match transfer::pack(&mut self.heap, v, SLOT_REF, true, room) {
                    Ok(p) => ChunkEnd::Value(p),
                    Err(PackError::OutOfMemory) => {
                        return Step::Error(rt(exc::OUT_OF_MEMORY, "out of memory"));
                    }
                    Err(PackError::Bad(b)) => return Step::Fatal(b.message),
                }
            }
            PUT_FAILED => match self.pack_exception(v) {
                Ok(p) => ChunkEnd::Failed(p),
                Err(b) => return Step::Fatal(b.message),
            },
            PUT_CANCELED => ChunkEnd::Canceled,
            _ => return Step::Fatal(format!("`PoolPut` {mode}")),
        };
        m.lock().running = None;
        self.link.pool.job = None;
        // Waiting for its next chunk: W0031 does not warn of it (17.4)
        m.body.set_entry_done(true);
        batch.post(index, end);
        self.task.regs[ra] = 0;
        Step::Continue
    }

    /// Looks, when `run` starts, at the cancellation of the chunk the isolate of a pool runs
    /// (17.3): its scope is canceled once.
    pub(super) fn pool_checks(&mut self) {
        let Some(m) = &self.link.pool.member else {
            return;
        };
        let cancel = {
            let st = m.lock();
            match (&st.running, st.cancel) {
                (Some((_, _, s)), Some(c)) if *s == c => Some(c),
                _ => None,
            }
        };
        let Some(seq) = cancel else {
            return;
        };
        // Not before the runner's scope is entered (`OP_JOB_SCOPE` looks again then)
        let scope = self.link.pool.job_scope;
        if scope == 0 || self.link.pool.canceled_seq == Some(seq) {
            return;
        }
        self.link.pool.canceled_seq = Some(seq);
        self.scope_cancel(scope);
        self.wake_current_if_canceled();
    }

    /// The task that last ran wakes if it waits under a scope canceled from outside.
    fn wake_current_if_canceled(&mut self) {
        let current = self.sched.current;
        if self
            .sched
            .state(current)
            .is_some_and(super::cancel::waits_cancelably)
            && self.find_cause_current().cause.is_some()
        {
            self.sched.make_ready(current);
        }
    }
}
