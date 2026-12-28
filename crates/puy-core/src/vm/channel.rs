//! Channels between isolates (`docs/spec/isolates.md` 14.1; `docs/design/isolates.md` 3.3).
//!
//! A `TChannel<T>` works within its isolate with the queues of `Puy.Isolates` until it is copied
//! to another isolate. Then [`export`] moves it out of the heap: its **body** ([`ChannelBody`]:
//! the capacity, the values sent and not received yet as packets, the waits of the tasks that
//! wait to receive and to send, whether it is closed) is shared by every isolate, and each
//! `TChannel<T>` object referring to it is a **proxy** whose operations copy the values
//! (`ChannelOp`, `ChannelSend`, `ChannelTake`; `docs/spec/bytecode.md` 2.26).
//!
//! A task waits for a body as for a channel of its isolate, on a wait token
//! (`docs/spec/tasks.md` 7.1), but another isolate wakes it through its isolate's
//! [`WakeQueue`]. Each wait in a body is an [`OuterWait`], which the case that takes it first
//! chooses: a case of the body (in any isolate) or a case of a channel of the isolate (`Take` of
//! `Puy.Tasks`), so that a `TTask.Select` can mix both. The wait is "outside the isolate"
//! (`docs/spec/tasks.md` 9.1) while another isolate holds the channel; once every other isolate
//! let go of it, the waits are woken to wait again as waits on a token.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use super::heap::{BadRef, Heap, OutOfMemory};
use super::task::{NumberHash, WakeQueue};
use super::transfer::{self, Origin, PackError, Packet};
use super::{Isolate, RefError, Slot, exc, rt};
use crate::bytecode::SLOT_REF;

/// The class every channel descends from (its fields are the ones the VM reads).
pub(super) const CHANNEL_CLASS: &str = "Puy.Isolates.TChannelCore";

/// The slots of a channel object the VM reads and writes (`Puy.Isolates.TChannelCore`, then
/// the buffer of `TChannel<T>`): the body (a `TFrozenRef`), whether it moved out, the capacity,
/// whether it is closed, the first value and the number of values in the buffer, the buffer.
const SLOT_OUTER: usize = 0;
const SLOT_MOVED: usize = 1;
const SLOT_CAPACITY: usize = 2;
const SLOT_CLOSED: usize = 3;
const SLOT_HEAD: usize = 4;
const SLOT_COUNT: usize = 5;
const SLOT_BUFFER: usize = 6;

/// The operations of `ChannelOp` (`I183`).
const OP_CLOSED: i64 = 0;
const OP_CLOSE: i64 = 1;
const OP_RECEIVE: i64 = 2;
const OP_READY_RECEIVE: i64 = 3;
const OP_READY_SEND: i64 = 4;
const OP_TAKE: i64 = 5;
const OP_SETTLE: i64 = 6;
const OP_RESEND: i64 = 7;
const OP_PUT_BACK: i64 = 8;

/// The modes of a receive (`ChannelOp`) and a send (`ChannelSend`, `I184`) besides 0 (now or not
/// at all): now or else in the queue as the one case of a wait; in the queue as case
/// `mode - MODE_CASE` of a `TTask.Select` (it takes nothing until the select chooses it, so one
/// ready already wakes its wait at once).
const MODE_WAIT: i64 = 1;
const MODE_CASE: i64 = 2;
/// The mode of a send as [`MODE_WAIT`] whose value is handed over: its contents move
/// (`docs/spec/isolates.md` 3.2), and come back when it is not sent ([`OP_PUT_BACK`]).
const MODE_MOVE: i64 = -1;

/// The body of a channel moved out of the heap (`docs/spec/isolates.md` 14.1).
#[derive(Debug)]
pub struct ChannelBody {
    state: Mutex<ChanState>,
    /// The proxies and the packets that refer to it ([`ChannelRef`]).
    holders: AtomicUsize,
}

#[derive(Debug)]
struct ChanState {
    capacity: usize,
    /// The values sent and not received yet, each a packet of a dynamic array of one element.
    buffer: VecDeque<Packet>,
    receivers: VecDeque<Entry>,
    /// Each with the value it sends.
    senders: VecDeque<Entry>,
    closed: bool,
}

/// A wait in a queue of a body: the wait, the index of its case, and the value a sender sends.
#[derive(Debug)]
struct Entry {
    wait: Arc<OuterWait>,
    index: i32,
    value: Option<Packet>,
    /// The contents of the value moved into it: it goes back to the sender when it is not sent.
    moved: bool,
}

impl Entry {
    /// Lets go of the value of a sender that was not sent: one that moved is left in the wait for
    /// the sender, a copy is dropped (with `out`).
    fn not_sent(&mut self, out: &mut Released) {
        let value = self.value.take();
        if self.moved {
            self.wait.lock().unsent = value;
        } else {
            out.dropped.extend(value);
        }
    }
}

/// One wait of a task that waits in a body (`TCaseWait` of `Puy.Tasks` with `Outer` set): the
/// first case to take it chooses it, and wakes its task.
pub(super) struct OuterWait {
    token: i64,
    queue: Arc<WakeQueue>,
    state: Mutex<WaitState>,
}

#[derive(Debug, Default)]
struct WaitState {
    /// The case that took the wait (-1: none yet).
    chosen: i32,
    /// The case found its channel closed.
    closed: bool,
    /// The value a sender gave the receiving case, and the body it came from.
    received: Option<(Arc<ChannelBody>, Packet)>,
    /// The value of the sending case that was not sent, when its contents had moved.
    unsent: Option<Packet>,
}

impl std::fmt::Debug for OuterWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OuterWait")
            .field("token", &self.token)
            .finish_non_exhaustive()
    }
}

impl OuterWait {
    fn lock(&self) -> MutexGuard<'_, WaitState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wake(&self) {
        self.queue.push_token(self.token);
    }
}

/// A holder of a body: a proxy's block, or a packet's item. When the holders drop to one, the
/// waits in the body are woken to wait again (the one isolate left can be stuck; 14.1).
#[derive(Debug)]
pub struct ChannelRef(Arc<ChannelBody>);

impl Clone for ChannelRef {
    fn clone(&self) -> Self {
        self.0.holders.fetch_add(1, Ordering::AcqRel);
        ChannelRef(Arc::clone(&self.0))
    }
}

impl Drop for ChannelRef {
    fn drop(&mut self) {
        if self.0.holders.fetch_sub(1, Ordering::AcqRel) == 2 {
            self.0.wake_all();
        }
    }
}

impl ChannelRef {
    pub(super) fn body(&self) -> &Arc<ChannelBody> {
        &self.0
    }
}

/// What a receive got.
enum Received {
    Value(Packet),
    Closed,
    Nothing,
}

impl ChannelBody {
    fn open(capacity: usize, closed: bool, buffer: VecDeque<Packet>) -> ChannelRef {
        ChannelRef(Arc::new(ChannelBody {
            state: Mutex::new(ChanState {
                capacity,
                buffer,
                receivers: VecDeque::new(),
                senders: VecDeque::new(),
                closed,
            }),
            holders: AtomicUsize::new(1),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, ChanState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether another isolate (or a packet on its way) holds the channel too.
    fn shared(&self) -> bool {
        self.holders.load(Ordering::Acquire) > 1
    }

    /// Wakes every wait in the queues without choosing it: each looks again.
    fn wake_all(&self) {
        let waits: Vec<Arc<OuterWait>> = {
            let st = self.lock();
            st.receivers
                .iter()
                .chain(st.senders.iter())
                .map(|e| Arc::clone(&e.wait))
                .collect()
        };
        for w in waits {
            w.wake();
        }
    }

    /// Receives now: from the buffer (a sender waiting puts its value in the place taken) or from
    /// a sender waiting.
    fn receive_now(st: &mut ChanState, out: &mut Released) -> Received {
        if let Some(p) = st.buffer.pop_front() {
            if st.buffer.len() < st.capacity
                && let Some(v) = Self::take_sender(st, out)
            {
                st.buffer.push_back(v);
            }
            return Received::Value(p);
        }
        if let Some(v) = Self::take_sender(st, out) {
            return Received::Value(v);
        }
        if st.closed {
            Received::Closed
        } else {
            Received::Nothing
        }
    }

    /// The value of the first sender waiting whose wait no case took yet, choosing its wait.
    /// The values of the senders whose wait another case took are not sent.
    fn take_sender(st: &mut ChanState, out: &mut Released) -> Option<Packet> {
        while let Some(mut e) = st.senders.pop_front() {
            let mut ws = e.wait.lock();
            if ws.chosen >= 0 {
                // Only a case of a select, whose value was copied: the one entry of a send that
                // moved its value leaves the queue when its wait is chosen
                drop(ws);
                out.dropped.extend(e.value.take());
                continue;
            }
            ws.chosen = e.index;
            drop(ws);
            out.woken.push(Arc::clone(&e.wait));
            return e.value.take();
        }
        None
    }

    /// Sends `p` now: to the first receiver waiting whose wait no case took yet, or into the
    /// buffer. Gives `p` back when neither can.
    fn send_now(
        self: &Arc<Self>,
        st: &mut ChanState,
        p: Packet,
        out: &mut Released,
    ) -> Result<(), Packet> {
        while let Some(e) = st.receivers.pop_front() {
            let mut ws = e.wait.lock();
            if ws.chosen >= 0 {
                continue;
            }
            ws.chosen = e.index;
            ws.received = Some((Arc::clone(self), p));
            drop(ws);
            out.woken.push(e.wait);
            return Ok(());
        }
        if st.buffer.len() < st.capacity {
            st.buffer.push_back(p);
            return Ok(());
        }
        Err(p)
    }

    fn ready_receive(st: &ChanState) -> bool {
        !st.buffer.is_empty() || st.closed || st.senders.iter().any(|e| e.wait.lock().chosen < 0)
    }

    fn ready_send(st: &ChanState) -> bool {
        st.closed
            || st.buffer.len() < st.capacity
            || st.receivers.iter().any(|e| e.wait.lock().chosen < 0)
    }

    /// Closes the body (`false`: it was closed): every wait in the queues is chosen with the
    /// channel closed, and the senders' values are not sent.
    fn close(&self) -> bool {
        let mut out = Released::default();
        {
            let mut st = self.lock();
            if st.closed {
                return false;
            }
            st.closed = true;
            let receivers = std::mem::take(&mut st.receivers);
            let senders = std::mem::take(&mut st.senders);
            for mut e in receivers.into_iter().chain(senders) {
                e.not_sent(&mut out);
                let mut ws = e.wait.lock();
                if ws.chosen < 0 {
                    ws.chosen = e.index;
                    ws.closed = true;
                    drop(ws);
                    out.woken.push(e.wait);
                }
            }
        }
        out.finish();
        true
    }

    /// Puts back a value received that did not fit the heap (`docs/spec/isolates.md` 14.1): to
    /// a receiver waiting, or first in the buffer.
    fn put_back(self: &Arc<Self>, p: Packet) {
        let mut woken = Vec::new();
        {
            let mut st = self.lock();
            let mut p = Some(p);
            while let Some(e) = st.receivers.pop_front() {
                let mut ws = e.wait.lock();
                if ws.chosen >= 0 {
                    continue;
                }
                ws.chosen = e.index;
                ws.received = p.take().map(|p| (Arc::clone(self), p));
                drop(ws);
                woken.push(e.wait);
                break;
            }
            if let Some(p) = p {
                st.buffer.push_front(p);
            }
        }
        for w in woken {
            w.wake();
        }
    }

    /// Takes the entries of the wait `w` out of the queues; their values are not sent (one whose
    /// contents moved is left in the wait).
    fn delist(&self, w: &Arc<OuterWait>) {
        let mut out = Released::default();
        {
            let mut st = self.lock();
            st.receivers.retain(|e| !Arc::ptr_eq(&e.wait, w));
            let senders = std::mem::take(&mut st.senders);
            for mut e in senders {
                if Arc::ptr_eq(&e.wait, w) {
                    e.not_sent(&mut out);
                } else {
                    st.senders.push_back(e);
                }
            }
        }
        out.finish();
    }
}

/// A wait of a task of this isolate in the bodies, by its token.
struct Registered {
    wait: Arc<OuterWait>,
    /// The bodies it has entries in.
    bodies: Vec<Arc<ChannelBody>>,
    /// Where the contents of the value it sends came from, when they moved.
    origin: Option<Origin>,
}

/// What the scheduler keeps of the channels outside the heap.
#[derive(Default)]
pub(super) struct OuterWaits {
    waits: HashMap<i64, Registered, NumberHash>,
    /// The value the last receive got, before `ChannelTake` makes it again.
    staged: Option<(Arc<ChannelBody>, Packet)>,
    /// The value of a send in [`MODE_MOVE`] that was not sent, and where its contents came from,
    /// until it is sent again ([`OP_RESEND`]) or put back ([`OP_PUT_BACK`]). The task does one of
    /// them before it waits, so there is one at most.
    unsent: Option<(Packet, Origin)>,
}

impl OuterWaits {
    pub(super) fn is_empty(&self) -> bool {
        self.waits.is_empty()
    }

    /// The tokens of the waits outside the isolate: another isolate (or a packet on its way)
    /// holds one of their bodies now, whenever the wait was put in.
    pub(super) fn outside_tokens(&self) -> impl Iterator<Item = i64> + '_ {
        self.waits
            .iter()
            .filter(|(_, r)| r.bodies.iter().any(|b| b.shared()))
            .map(|(t, _)| *t)
    }

    /// The wait on `token`, made the first time, entered in `body`; `origin` is where the
    /// contents of the value it sends came from, when they moved.
    fn enter(
        &mut self,
        token: i64,
        queue: &Arc<WakeQueue>,
        body: &Arc<ChannelBody>,
        origin: Option<Origin>,
    ) -> Arc<OuterWait> {
        let r = self.waits.entry(token).or_insert_with(|| Registered {
            wait: Arc::new(OuterWait {
                token,
                queue: Arc::clone(queue),
                state: Mutex::new(WaitState {
                    chosen: -1,
                    ..WaitState::default()
                }),
            }),
            bodies: Vec::new(),
            origin: None,
        });
        if let Some(o) = origin {
            // A send that moved its value is the one case of a wait made for it: losing where the
            // contents came from would lose the value
            debug_assert!(r.origin.is_none() && r.bodies.is_empty());
            r.origin = Some(o);
        }
        if !r.bodies.iter().any(|b| Arc::ptr_eq(b, body)) {
            r.bodies.push(Arc::clone(body));
        }
        Arc::clone(&r.wait)
    }
}

/// What an operation on a body leaves to do once its lock is released: the waits to wake, and
/// the values to drop (a value may hold a channel, whose holder locks its body when dropped,
/// maybe this very body).
#[derive(Default)]
struct Released {
    woken: Vec<Arc<OuterWait>>,
    dropped: Vec<Packet>,
}

impl Released {
    fn finish(self) {
        for w in self.woken {
            w.wake();
        }
        drop(self.dropped);
    }
}

/// Moves the channel object `obj` out of the heap (`docs/spec/isolates.md` 14.1) if it has not
/// moved yet, and returns a holder of its body: the values in its buffer are copied into the
/// body in order (each as a dynamic array of one element, of at most `room` bytes together),
/// and its first field refers to the body from now on. The tasks of the isolate waiting on it
/// are woken by the VM ([`Heap::take_exported`]). Never undone. Also returns the bytes of the
/// values copied (0 when it had moved already).
pub(super) fn export(
    heap: &mut Heap,
    obj: Slot,
    room: usize,
) -> Result<(ChannelRef, usize), PackError> {
    let mut f = [0i64; SLOT_BUFFER + 1];
    {
        let slots = heap.any_slots(obj)?.1;
        if slots.len() <= SLOT_BUFFER {
            return Err(BadRef {
                message: format!("a channel of {} slots", slots.len()),
            }
            .into());
        }
        f.copy_from_slice(&slots[..=SLOT_BUFFER]);
    }
    if f[SLOT_MOVED] != 0 {
        return Ok((heap.channel(f[SLOT_OUTER])?.clone(), 0));
    }
    let (capacity, closed, head, count, buffer) = (
        f[SLOT_CAPACITY],
        f[SLOT_CLOSED] != 0,
        f[SLOT_HEAD],
        f[SLOT_COUNT],
        f[SLOT_BUFFER],
    );
    let capacity = usize::try_from(capacity).map_err(|_| BadRef {
        message: format!("a channel of capacity {capacity}"),
    })?;
    let mut values = VecDeque::new();
    let mut left = room;
    for i in 0..count {
        let at = usize::try_from((head + i) % capacity.max(1) as i64).unwrap_or(0);
        let p = transfer::pack_element(heap, buffer, at, left)?;
        left = left.saturating_sub(p.size());
        if values.try_reserve(1).is_err() {
            return Err(PackError::OutOfMemory);
        }
        values.push_back(p);
    }
    let chan = ChannelBody::open(capacity, closed, values);
    let block = heap.alloc_channel(chan.clone())?;
    let old = heap.any_replace(obj, SLOT_OUTER, block)?;
    heap.release(old)?;
    heap.any_replace(obj, SLOT_MOVED, 1)?;
    // The values are the body's now; the buffer is left for the object to let go of
    heap.any_replace(obj, SLOT_HEAD, 0)?;
    heap.any_replace(obj, SLOT_COUNT, 0)?;
    heap.set_exported();
    Ok((chan, room - left))
}

/// The proxy of `chan` made on `heap` (`docs/spec/isolates.md` 14.1): an object of the channel
/// class `class` (made without its constructor) referring to the body, holding its one
/// reference.
pub(super) fn make_proxy(
    heap: &mut Heap,
    class: u32,
    capacity: i64,
    chan: &ChannelRef,
) -> Result<Result<Slot, OutOfMemory>, BadRef> {
    let block = match heap.alloc_channel(chan.clone()) {
        Ok(b) => b,
        Err(e) => return Ok(Err(e)),
    };
    let obj = match heap.alloc_obj(class)? {
        Ok(o) => o,
        Err(e) => {
            heap.discard_fresh(block);
            return Ok(Err(e));
        }
    };
    heap.any_replace(obj, SLOT_OUTER, block)?;
    heap.any_replace(obj, SLOT_MOVED, 1)?;
    heap.any_replace(obj, SLOT_CAPACITY, capacity)?;
    Ok(Ok(obj))
}

/// The capacity and the body of the channel object `obj` (`None`: it has not moved out).
pub(super) fn moved(heap: &Heap, obj: Slot) -> Result<Option<(i64, ChannelRef)>, BadRef> {
    let slots = heap.any_slots(obj)?.1;
    if slots.get(SLOT_MOVED).copied().unwrap_or(0) == 0 {
        return Ok(None);
    }
    let outer = slots.get(SLOT_OUTER).copied().unwrap_or(0);
    let capacity = slots.get(SLOT_CAPACITY).copied().unwrap_or(0);
    Ok(Some((capacity, heap.channel(outer)?.clone())))
}

/// Drops, without running anything, the proxy [`make_proxy`] made, when the value it was made
/// for does not fit the heap.
pub(super) fn discard_proxy(heap: &mut Heap, obj: Slot) {
    if let Ok(block) = heap.any_slot(obj, SLOT_OUTER) {
        heap.discard_fresh(block);
    }
    heap.discard_fresh(obj);
}

impl Isolate {
    fn channel_body(&self, r: Slot) -> Result<Arc<ChannelBody>, BadRef> {
        Ok(Arc::clone(self.heap.channel(r)?.body()))
    }

    /// `ChannelOp(Op, R, Token, Index)` (`I183`; `docs/spec/bytecode.md` 2.26): an operation on
    /// the body `R` of a channel, or on the wait on `Token`. `rA` is its result.
    pub(super) fn op_channel_op(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let regs = &self.task.regs;
        let (op, r, token, index) = (regs[rb], regs[rb + 1], regs[rb + 2], regs[rb + 3]);
        let result = match op {
            OP_CLOSED => i64::from(self.channel_body(r)?.lock().closed),
            OP_CLOSE => i64::from(self.channel_body(r)?.close()),
            OP_RECEIVE => self.channel_receive(r, token, index)?,
            OP_READY_RECEIVE => {
                i64::from(ChannelBody::ready_receive(&self.channel_body(r)?.lock()))
            }
            OP_READY_SEND => i64::from(ChannelBody::ready_send(&self.channel_body(r)?.lock())),
            OP_TAKE => {
                // A case of a channel of the isolate takes a wait that may be in a body too
                match self.sched.outer.waits.get(&token) {
                    Some(reg) => {
                        let mut ws = reg.wait.lock();
                        if ws.chosen >= 0 {
                            0
                        } else {
                            ws.chosen = (index >> 1) as i32;
                            ws.closed = index & 1 != 0;
                            1
                        }
                    }
                    None => 1,
                }
            }
            OP_SETTLE => self.channel_settle(token),
            OP_RESEND => self.channel_resend(r, token)?,
            OP_PUT_BACK => self.channel_put_back()?,
            _ => {
                return Err(BadRef {
                    message: format!("`ChannelOp` of operation {op}"),
                }
                .into());
            }
        };
        self.task.regs[ra] = result;
        Ok(())
    }

    /// A receive from the body `r` in mode `mode` (the wait on `token`): 1 got a value (staged
    /// for `ChannelTake`), -1 the channel is closed and empty, 0 neither (put in the queue).
    fn channel_receive(&mut self, r: Slot, token: i64, mode: i64) -> Result<i64, RefError> {
        let body = self.channel_body(r)?;
        let mut out = Released::default();
        let result = {
            let mut st = body.lock();
            if mode >= MODE_CASE {
                // In the queue whatever is there: a case of a select takes nothing until the
                // select chooses it, so one that is ready already wakes its wait at once
                let ready = ChannelBody::ready_receive(&st);
                let w = self
                    .sched
                    .outer
                    .enter(token, &self.sched.wakes, &body, None);
                st.receivers.push_back(Entry {
                    wait: Arc::clone(&w),
                    index: (mode - MODE_CASE) as i32,
                    value: None,
                    moved: false,
                });
                if ready {
                    out.woken.push(w);
                }
                0
            } else {
                match ChannelBody::receive_now(&mut st, &mut out) {
                    Received::Value(p) => {
                        self.sched.outer.staged = Some((Arc::clone(&body), p));
                        1
                    }
                    Received::Closed => -1,
                    Received::Nothing => {
                        if mode == MODE_WAIT {
                            let w = self
                                .sched
                                .outer
                                .enter(token, &self.sched.wakes, &body, None);
                            st.receivers.push_back(Entry {
                                wait: w,
                                index: 0,
                                value: None,
                                moved: false,
                            });
                        }
                        0
                    }
                }
            }
        };
        out.finish();
        Ok(result)
    }

    /// Ends the wait on `token` in the bodies: its entries leave their queues, and how it ended
    /// is read (the value a sender gave it is staged for `ChannelTake`). -1 when no case took it,
    /// else the case's index times 2, plus 1 if the case found its channel closed. A value whose
    /// contents moved and that was not sent is kept for `OP_RESEND` or `OP_PUT_BACK`.
    fn channel_settle(&mut self, token: i64) -> i64 {
        let Some(reg) = self.sched.outer.waits.remove(&token) else {
            return -1;
        };
        for b in &reg.bodies {
            b.delist(&reg.wait);
        }
        let mut ws = reg.wait.lock();
        if let (Some(p), Some(origin)) = (ws.unsent.take(), reg.origin) {
            self.sched.outer.unsent = Some((p, origin));
        }
        if ws.chosen < 0 {
            return -1;
        }
        if let Some(v) = ws.received.take() {
            self.sched.outer.staged = Some(v);
        }
        i64::from(ws.chosen) * 2 + i64::from(ws.closed)
    }

    /// `ChannelSend(R, Mode, Token, A)` (`I184`): copies the value `A` (a dynamic array of one
    /// element) and sends it to the body `R` in mode `Mode` (the wait on `Token`). `rA` is 1
    /// when sent, -1 when the channel is closed, 0 otherwise (put in the queue with the wait, or
    /// not sent). `EOutOfMemory` when the copy does not fit the process (nothing is sent).
    ///
    /// In [`MODE_MOVE`] the caller hands over the value: the contents nothing else refers to
    /// move, and `rA` is 2 more when some were copied. The caller keeps `A` until the value is
    /// sent, since its blocks take the contents back when it is not.
    pub(super) fn op_channel_send(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let regs = &self.task.regs;
        let (r, mode, token, v) = (regs[rb], regs[rb + 1], regs[rb + 2], regs[rb + 3]);
        let body = self.channel_body(r)?;
        let moves = mode == MODE_MOVE;
        if mode < MODE_CASE && body.lock().closed {
            self.task.regs[ra] = -1;
            return Ok(());
        }
        let room = self.process_room();
        let packed = transfer::pack_with_origin(&mut self.heap, v, SLOT_REF, moves, room);
        let (p, origin) = match packed {
            Ok(p) => p,
            Err(PackError::OutOfMemory) => {
                return Err(RefError::Rt(rt(exc::OUT_OF_MEMORY, "out of memory")));
            }
            Err(PackError::Bad(b)) => return Err(b.into()),
        };
        let result = if moves {
            let copied = if origin.copied { 2 } else { 0 };
            match self.channel_place(&body, MODE_WAIT, token, p, Some(origin)) {
                -1 => -1,
                sent => sent + copied,
            }
        } else {
            self.channel_place(&body, mode, token, p, None)
        };
        self.task.regs[ra] = result;
        Ok(())
    }

    /// Sends the value of a send in [`MODE_MOVE`] that was not sent again, waiting on `token` if
    /// needed; the result is that of `ChannelSend`.
    #[cold]
    fn channel_resend(&mut self, r: Slot, token: i64) -> Result<i64, BadRef> {
        let (p, origin) = self.sched.outer.unsent.take().ok_or_else(|| BadRef {
            message: "no value to send to a channel again".into(),
        })?;
        let body = self.channel_body(r)?;
        Ok(self.channel_place(&body, MODE_WAIT, token, p, Some(origin)))
    }

    /// Puts the contents of a value that was not sent back into the blocks they came from: 1, or
    /// 0 when there is none.
    #[cold]
    fn channel_put_back(&mut self) -> Result<i64, BadRef> {
        let Some((p, origin)) = self.sched.outer.unsent.take() else {
            return Ok(0);
        };
        transfer::put_back(&mut self.heap, p, &origin)?;
        Ok(1)
    }

    /// Sends the packet `p` to `body` in mode `mode`; the result is that of `ChannelSend`. With
    /// `origin`, the contents of `p` moved: when it is not sent, it is kept to be put back.
    fn channel_place(
        &mut self,
        body: &Arc<ChannelBody>,
        mode: i64,
        token: i64,
        p: Packet,
        mut origin: Option<Origin>,
    ) -> i64 {
        let mut out = Released::default();
        let moved = origin.is_some();
        let result = {
            let mut st = body.lock();
            if mode >= MODE_CASE {
                let ready = ChannelBody::ready_send(&st);
                let w = self.sched.outer.enter(token, &self.sched.wakes, body, None);
                st.senders.push_back(Entry {
                    wait: Arc::clone(&w),
                    index: (mode - MODE_CASE) as i32,
                    value: Some(p),
                    moved,
                });
                if ready {
                    out.woken.push(w);
                }
                0
            } else if st.closed {
                match origin.take() {
                    Some(o) => self.sched.outer.unsent = Some((p, o)),
                    None => out.dropped.push(p),
                }
                -1
            } else {
                match body.send_now(&mut st, p, &mut out) {
                    Ok(()) => 1,
                    Err(p) if mode == MODE_WAIT => {
                        // The one entry of its wait, which is made here
                        let origin = origin.take();
                        let w = self
                            .sched
                            .outer
                            .enter(token, &self.sched.wakes, body, origin);
                        st.senders.push_back(Entry {
                            wait: w,
                            index: 0,
                            value: Some(p),
                            moved,
                        });
                        0
                    }
                    Err(p) => {
                        out.dropped.push(p);
                        0
                    }
                }
            }
        };
        out.finish();
        result
    }

    /// `ChannelTake(R, X)` (`I188`): the value the last receive got, made again here into `rA`
    /// (a dynamic array of one element). When it does not fit the heap, the value goes back to
    /// the front of its body and `EOutOfMemory` is raised.
    pub(super) fn op_channel_take(&mut self, ra: usize) -> Result<(), RefError> {
        let Some((body, p)) = self.sched.outer.staged.take() else {
            return Err(BadRef {
                message: "no value received from a channel to make".into(),
            }
            .into());
        };
        match transfer::unpack(&mut self.heap, p)? {
            Ok(v) => Ok(self.put(ra, v)?),
            Err((p, OutOfMemory)) => {
                body.put_back(p);
                Err(RefError::Rt(rt(exc::OUT_OF_MEMORY, "out of memory")))
            }
        }
    }

    /// `ChannelHeld(A, Type)` (`I221`): the first element of the array `A`, a record or static
    /// array of type `Type` laid out flat, read into `rA` as `AggLoad` reads it, but in a block
    /// the isolate's limit does not refuse: the value of a send that was not sent goes back to
    /// its variable, also when other tasks filled the memory while the send waited
    /// (`docs/spec/isolates.md` 14.1).
    #[cold]
    pub(super) fn op_channel_held(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let (array, ty) = (self.task.regs[rb], self.task.regs[rb + 1]);
        let ty = u32::try_from(ty).map_err(|_| BadRef {
            message: format!("type {ty} out of range"),
        })?;
        let limit = self.heap.limit();
        self.heap.set_limit(None);
        let read = self.agg_load(ra, Some(array), 0, ty, None);
        self.heap.set_limit(limit);
        read
    }

    /// A channel moved out of the heap: the tasks waiting on a channel of the isolate, or in a
    /// `TTask.Select`, run again to look at it again (`docs/spec/isolates.md` 14.1).
    pub(super) fn wake_channel_waits(&mut self) {
        if !self.heap.take_exported() {
            return;
        }
        let waiting = self.sched.tasks_where(|s| {
            matches!(
                s,
                super::task::TaskState::Token {
                    wait: super::task::TokenWait::Plain | super::task::TokenWait::Select,
                    ..
                }
            )
        });
        for id in waiting {
            self.sched.make_ready(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A wait put in a body while this isolate alone held it is outside the isolate once another
    // holder comes (the channel passed on again), not only when it was put in: else the
    // isolate would raise EDeadlockError while another isolate can still wake the wait.
    #[test]
    fn wait_becomes_outside_when_a_holder_comes_later() {
        let queue = Arc::new(WakeQueue::default());
        let chan = ChannelBody::open(0, false, VecDeque::new());
        let mut waits = OuterWaits::default();
        waits.enter(7, &queue, chan.body(), None);
        assert_eq!(
            waits.outside_tokens().collect::<Vec<_>>(),
            Vec::<i64>::new()
        );
        let passed = chan.clone();
        assert_eq!(waits.outside_tokens().collect::<Vec<_>>(), vec![7]);
        drop(passed);
        assert_eq!(
            waits.outside_tokens().collect::<Vec<_>>(),
            Vec::<i64>::new()
        );
    }

    // A value dropped by an operation on a body may hold that very channel (a channel sent
    // through itself), whose last but one holder going wakes the waits of the body, locking it:
    // the value is dropped once the body's lock is released, not while it is held. Runs the
    // operation on a thread to catch the hang, so not on WASM, which has none.
    #[test]
    #[cfg(not(target_family = "wasm"))]
    fn values_that_hold_their_channel_drop_outside_the_lock() {
        let queue = Arc::new(WakeQueue::default());
        let chan = ChannelBody::open(0, false, VecDeque::new());
        let body = Arc::clone(chan.body());
        let mut waits = OuterWaits::default();
        let w = waits.enter(7, &queue, &body, None);
        body.lock().senders.push_back(Entry {
            wait: Arc::clone(&w),
            index: 0,
            value: Some(Packet::of_channel(chan.clone())),
            moved: false,
        });
        let (done, finished) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            body.delist(&w);
            done.send(()).expect("the test waits for it");
        });
        assert!(
            finished
                .recv_timeout(std::time::Duration::from_secs(10))
                .is_ok(),
            "delist locked the body twice"
        );
        worker.join().expect("delist does not panic");
        drop(chan);
    }
}
