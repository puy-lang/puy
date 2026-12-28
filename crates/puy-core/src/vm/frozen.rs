//! Frozen values (`TShared<T>`; `docs/spec/isolates.md` chapter 5, 7.2, 7.3): making one, and
//! the instructions that walk one without copying what they pass (`docs/spec/bytecode.md` 2.26).
//!
//! A frozen value is a packet ([`transfer::Frozen`]) behind an `Arc`, which a heap block
//! ([`heap::Heap::alloc_frozen`]) refers to. A path through it is read with a cursor of two
//! registers, as a flat place's (`docs/spec/bytecode.md` 1.5): the slot number in the first, and
//! in the second the item and the block of the frozen value ([`cursor`]), not counted (the
//! register the path started from keeps the block alive). What a path reads out is made on the
//! heap: a scalar as it is, a string borrowed ([`heap::Borrowed`]), anything else copied
//! ([`materialize`]).

use super::packed::each;
use super::transfer::{self, Frozen, Item, Val};
use super::*;
use crate::bytecode::SLOT_REF;
use std::collections::HashMap;
use std::sync::Arc;

/// The number of the next frozen value made in the process (`FrozenId`): its identity, the same
/// in each run of a program that makes them in the same order (unlike an address).
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The item of a cursor at the root of a frozen value: a slot of its own, the root's value.
const ROOT: u32 = u32::MAX;

/// The item of a cursor in a record or static array at its default value (held as 0): every
/// slot is 0.
const DEFAULT: u32 = u32::MAX - 1;

/// The second register of a cursor at item `item` of the frozen value of the block `block`.
fn cursor(item: u32, block: heap::StrRef) -> Slot {
    ((u64::from(item) << 32) | (block as u64 & 0xFFFF_FFFF)) as Slot
}

/// The item and the block of the second register of a cursor ([`cursor`]).
fn uncursor(c: Slot) -> (u32, heap::StrRef) {
    (
        ((c as u64) >> 32) as u32,
        (c as u64 & 0xFFFF_FFFF) as heap::StrRef,
    )
}

/// The value of slot `i` of item `item` of `f` (the root's one slot for [`ROOT`], 0 for
/// [`DEFAULT`]); out of the item is `Fatal`.
fn slot_of(f: &Frozen, item: u32, i: usize) -> Result<Val, RefError> {
    let bad = || RefError::Fatal(format!("slot {i} out of item {item} of a frozen value"));
    if item == ROOT {
        return if i == 0 { Ok(f.root()) } else { Err(bad()) };
    }
    if item == DEFAULT {
        return Ok(Val::Plain(0));
    }
    let v = match f.items().get(item as usize) {
        Some(Item::Slots { slots, .. }) => *slots.get(i).ok_or_else(bad)?,
        Some(Item::Words { words, .. }) => Val::Plain(*words.get(i).ok_or_else(bad)?),
        Some(Item::Packed { items, .. }) => Val::Plain(items.get(i).ok_or_else(bad)?),
        _ => return Err(bad()),
    };
    Ok(v)
}

impl Isolate {
    /// The frozen value (borrowed, not counted) and the block of a cursor `r(at)`, `r(at+1)`,
    /// and the value of its slot with `off` added.
    fn frozen_slot(
        &self,
        at: usize,
        off: usize,
    ) -> Result<(&Arc<Frozen>, heap::StrRef, Val), RefError> {
        let (item, block) = uncursor(self.task.regs[at + 1]);
        let f = self.heap.frozen(block)?;
        let pos = self.task.regs[at];
        let i = usize::try_from(pos)
            .ok()
            .and_then(|p| p.checked_add(off))
            .ok_or_else(|| RefError::Fatal(format!("bad frozen cursor position {pos}")))?;
        let v = slot_of(f, item, i)?;
        Ok((f, block, v))
    }

    /// `FrozenRoot A B` with the type word `ty` (`TShared<T>`): the cursor `rA`, `r(A+1)` at the
    /// root of the frozen value `rB`; `EInvalidOperation` when `rB` is 0 (an empty `TShared<T>`;
    /// `docs/spec/isolates.md` 5.2).
    pub(super) fn op_frozen_root(&mut self, ra: usize, rb: usize, ty: u32) -> Result<(), RefError> {
        let r = self.task.regs[rb];
        if r == 0 {
            let full = self.heap.type_name(ty);
            let name = full.strip_prefix("Puy.Isolates.").unwrap_or(full);
            return Err(RefError::Rt(rt(
                exc::INVALID_OPERATION,
                format!("`{name}` is empty"),
            )));
        }
        self.heap.frozen(r)?;
        self.task.regs[ra] = 0;
        self.task.regs[ra + 1] = cursor(ROOT, r);
        Ok(())
    }

    /// `FrozenElem A B C`: the dynamic array in slot `rB` of the item at the cursor's second
    /// register `r(A+1)`; the cursor `rA`, `r(A+1)` moves to its element `rC` (range-checked as
    /// `DynGet`).
    pub(super) fn op_frozen_elem(
        &mut self,
        ra: usize,
        rb: usize,
        rc: usize,
    ) -> Result<(), RefError> {
        let (item, block) = uncursor(self.task.regs[ra + 1]);
        let f = self.heap.frozen(block)?;
        let pos = usize::try_from(self.task.regs[rb])
            .map_err(|_| RefError::Fatal("bad frozen cursor position".into()))?;
        let i = self.task.regs[rc];
        let (n, w, k) = match slot_of(f, item, pos)? {
            Val::Plain(0) => (0, 1, 0),
            Val::Item(k) => match f.items().get(k as usize) {
                Some(Item::Slots { ty, slots }) => {
                    let w = self.heap.width_of(*ty);
                    (slots.len() / w.max(1), w, k)
                }
                Some(Item::Words { ty, words }) => {
                    let w = self.heap.width_of(*ty);
                    (words.len() / w.max(1), w, k)
                }
                Some(Item::Packed { items, .. }) => (items.len(), 1, k),
                _ => return Err(RefError::Fatal("`FrozenElem` of no array".into())),
            },
            Val::Plain(_) => return Err(RefError::Fatal("`FrozenElem` of no array".into())),
        };
        if !(0..n as i64).contains(&i) {
            return Err(RefError::Rt(rt(exc::RANGE_ERROR, dyn_index_message(i, n))));
        }
        self.task.regs[ra] = i * w as i64;
        self.task.regs[ra + 1] = cursor(k, block);
        Ok(())
    }

    /// `FrozenId A B` (`I186`): `rA :=` the identity of the frozen value `rB` (0 for `nil`): the
    /// number it was given when made, the same in every isolate and for every block referring to
    /// it (its key equality and hash;
    /// `docs/spec/isolates.md` 5.1).
    pub(super) fn op_frozen_id(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let r = self.task.regs[rb];
        self.task.regs[ra] = if r == 0 {
            0
        } else {
            self.heap.frozen(r)?.id() as Slot
        };
        Ok(())
    }

    /// `FrozenEnter A B` (`I187`; `A` is `B`): the cursor `rB`, `r(B+1)` moves into the record or
    /// static array held in its slot (a box): to slot 0 of its item, or of the item of the
    /// default value, whose slots are all 0, for 0.
    pub(super) fn op_frozen_enter(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        if ra != rb {
            return Err(RefError::Fatal("`FrozenEnter` moves its own cursor".into()));
        }
        let (f, block, v) = self.frozen_slot(rb, 0)?;
        let item = match v {
            Val::Plain(0) => DEFAULT,
            Val::Item(k) => match f.items().get(k as usize) {
                Some(Item::Slots { .. } | Item::Words { .. }) => k,
                _ => return Err(RefError::Fatal("`FrozenEnter` of no record".into())),
            },
            Val::Plain(_) => return Err(RefError::Fatal("`FrozenEnter` of no record".into())),
        };
        self.task.regs[rb] = 0;
        self.task.regs[rb + 1] = cursor(item, block);
        Ok(())
    }

    /// `FrozenLen A B C`: `rA :=` the length of the string or dynamic array in slot `C` from the
    /// cursor `rB`, `r(B+1)` (0 for the default value), read without copying it.
    pub(super) fn op_frozen_len(
        &mut self,
        ra: usize,
        rb: usize,
        off: usize,
    ) -> Result<(), RefError> {
        let (f, _, v) = self.frozen_slot(rb, off)?;
        let n = match v {
            Val::Plain(_) => 0,
            Val::Item(k) => match f.items().get(k as usize) {
                Some(Item::Str(s)) => s.len(),
                Some(Item::U8(b)) => b.len(),
                Some(Item::Packed { items, .. }) => items.len(),
                Some(Item::Slots { ty, slots }) => slots.len() / self.heap.width_of(*ty).max(1),
                Some(Item::Words { ty, words }) => words.len() / self.heap.width_of(*ty).max(1),
                _ => return Err(RefError::Fatal("`FrozenLen` of no string or array".into())),
            },
        };
        self.task.regs[ra] = n as Slot;
        Ok(())
    }

    /// `FrozenGet` / `FrozenGetRef A B C`: `rA :=` the value in slot `C` from the cursor `rB`,
    /// `r(B+1)`: a scalar as it is, a string borrowed, a dynamic array or `UTF8String` copied, a
    /// frozen value counted. `…Ref` lets go of the old `rA`.
    pub(super) fn op_frozen_get(
        &mut self,
        ra: usize,
        rb: usize,
        off: usize,
        managed: bool,
    ) -> Result<(), RefError> {
        let x = match self.frozen_slot(rb, off)? {
            (_, _, Val::Plain(x)) => x,
            (f, _, v) => {
                let f = f.clone();
                self.frozen_value(&f, v)?
            }
        };
        if managed {
            self.put(ra, x)?;
        } else {
            self.task.regs[ra] = x;
        }
        Ok(())
    }

    /// `FrozenAgg A B` with the type word `ty` (a record or static array): `rA :=` a new value of
    /// type `ty` from the flat place at the cursor `rB`, `r(B+1)`, its slots read as
    /// `FrozenGet` reads one (0 when every slot is 0). The old `rA` is let go.
    pub(super) fn op_frozen_agg(&mut self, ra: usize, rb: usize, ty: u32) -> Result<(), RefError> {
        let w = self.place_width(ty)?;
        let mut vals = Vec::new();
        heap::try_reserve(&mut vals, w).map_err(oom)?;
        for k in 0..w {
            vals.push(self.frozen_slot(rb, k)?.2);
        }
        if vals.iter().all(|v| *v == Val::Plain(0)) {
            return Ok(self.put(ra, 0)?);
        }
        let f = self.frozen_slot(rb, 0)?.0.clone();
        let mut slots = Vec::new();
        heap::try_reserve(&mut slots, w).map_err(oom)?;
        for v in vals {
            match self.frozen_value(&f, v) {
                Ok(x) => slots.push(x),
                Err(e) => {
                    for s in slots {
                        self.heap.release(s)?;
                    }
                    return Err(e);
                }
            }
        }
        match self.heap.alloc_agg(ty, slots) {
            Ok(r) => Ok(self.put(ra, r)?),
            Err(OutOfMemory) => Err(oom(OutOfMemory)),
        }
    }

    /// `FrozenFind A B` (`docs/spec/bytecode.md` 2.26): `rA :=` the next entry whose hash is
    /// `r(B+1)` in the table of the frozen dictionary or set `rB` (0 for an empty one), from the
    /// bucket of the hash when `r(B+2) < 0`, else from the entry after `r(B+2)`; -1 if there is
    /// none. The keys are not compared.
    pub(super) fn op_frozen_find(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let r = &self.task.regs;
        let (block, h, start) = (r[rb], r[rb + 1], r[rb + 2]);
        let found = if block == 0 {
            -1
        } else {
            let f = self.heap.frozen(block)?;
            match table(f)? {
                Some(t) => t.find(h, start, |_| Ok(true))?,
                None => -1,
            }
        };
        self.task.regs[ra] = found;
        Ok(())
    }

    /// `FrozenLookup A B` / `FrozenLookupAgg A B` (`docs/spec/bytecode.md` 2.26): `rA :=` the
    /// entry whose hash is `r(B+1)` and whose key equals `r(B+2)` in the table of the frozen
    /// dictionary or set `rB` (0 for an empty one); -1 if there is none. The keys are compared
    /// in the frozen value. Without `agg` the key is a value of one slot: a string when the keys
    /// have managed slots (compared by content), else compared by its 64 bits (packed keys
    /// are extended to their slots). With `agg` it is a record (its block, 0 for its default value)
    /// laid out flat in the keys, compared slot by slot in the same way, the kind of each slot
    /// from the type of the keys.
    pub(super) fn op_frozen_lookup(
        &mut self,
        ra: usize,
        rb: usize,
        agg: bool,
    ) -> Result<(), RefError> {
        let r = &self.task.regs;
        let (block, h, key) = (r[rb], r[rb + 1], r[rb + 2]);
        let found = if block == 0 {
            -1
        } else {
            let heap = &self.heap;
            let f = heap.frozen(block)?;
            match table(f)? {
                None => -1,
                Some(t) => {
                    let keys = match t.keys {
                        Val::Plain(0) => None,
                        Val::Item(k) => f.items().get(k as usize),
                        Val::Plain(_) => return Err(bad_keys("no dynamic array")),
                    };
                    match (keys, agg) {
                        (None, _) => t.find(h, -1, |_| Err(bad_keys("an entry out of range")))?,
                        (Some(Item::Words { words, .. }), false) => {
                            t.find(h, -1, |i| Ok(at(words, i)? == key))?
                        }
                        (Some(Item::Packed { items, .. }), false) => {
                            each!(items, keys => t.find(h, -1, |i| Ok(at(keys, i)? == key))?)
                        }
                        (Some(Item::Slots { slots, .. }), false) => {
                            let wanted = heap.get(key)?;
                            t.find(h, -1, |i| {
                                let v = usize::try_from(i).ok().and_then(|i| slots.get(i));
                                frozen_str(
                                    f,
                                    heap,
                                    *v.ok_or_else(|| bad_keys("an entry out of range"))?,
                                )
                                .map(|s| s.equals(wanted))
                            })?
                        }
                        (Some(item @ (Item::Words { ty, .. } | Item::Slots { ty, .. })), true) => {
                            let kinds: &[u8] = match heap.type_entry(*ty) {
                                Some(e) => &e.refs,
                                None => return Err(bad_keys("an unknown type")),
                            };
                            let w = kinds.len();
                            let wanted: &[i64] = if key == 0 {
                                &[]
                            } else {
                                heap.any_slots(key)?.1
                            };
                            if w == 0 || (!wanted.is_empty() && wanted.len() != w) {
                                return Err(bad_keys("a key of another width"));
                            }
                            t.find(h, -1, |i| {
                                let base = usize::try_from(i)
                                    .ok()
                                    .and_then(|i| i.checked_mul(w))
                                    .ok_or_else(|| bad_keys("an entry out of range"))?;
                                for (j, kind) in kinds.iter().enumerate() {
                                    let v = match item {
                                        Item::Words { words, .. } => {
                                            words.get(base + j).map(|x| Val::Plain(*x))
                                        }
                                        Item::Slots { slots, .. } => slots.get(base + j).copied(),
                                        _ => None,
                                    }
                                    .ok_or_else(|| bad_keys("an entry out of range"))?;
                                    let x = wanted.get(j).copied().unwrap_or(0);
                                    let same = if *kind == SLOT_REF {
                                        frozen_str(f, heap, v)?.equals(heap.get(x)?)
                                    } else {
                                        v == Val::Plain(x)
                                    };
                                    if !same {
                                        return Ok(false);
                                    }
                                }
                                Ok(true)
                            })?
                        }
                        _ => return Err(bad_keys("no dynamic array")),
                    }
                }
            }
        };
        self.task.regs[ra] = found;
        Ok(())
    }

    /// The value `v` of a frozen value made on the heap ([`materialize`]).
    fn frozen_value(&mut self, f: &Arc<Frozen>, v: Val) -> Result<Slot, RefError> {
        match materialize(&mut self.heap, f, v)? {
            Ok(x) => Ok(x),
            Err(e) => Err(oom(e)),
        }
    }

    /// `SharedCreate A B` (`I185`): `rA :=` a new frozen value (its block) of the value `rB`,
    /// held in a slot of kind `r(B+1) & 0xFF`; bit 8 of `r(B+1)` says the value's reference is
    /// handed over (a temporary value; `docs/spec/isolates.md` 3.2, 5.2), and the caller lets go
    /// of it next. The frozen value counts toward the usage of the process: past what is left of
    /// its limit less the reserve, `EOutOfMemory`.
    pub(super) fn op_shared_create(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let v = self.task.regs[rb];
        let flags = self.task.regs[rb + 1];
        let (kind, owned) = ((flags & 0xFF) as u8, flags & 0x100 != 0);
        let room = self.process_room();
        let packet = match transfer::pack(&mut self.heap, v, kind, owned, room) {
            Ok(p) => p,
            Err(transfer::PackError::OutOfMemory) => return Err(oom(OutOfMemory)),
            Err(transfer::PackError::Bad(b)) => return Err(b.into()),
        };
        let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let r = self.heap.alloc_frozen(packet.freeze(id)).map_err(oom)?;
        Ok(self.put(ra, r)?)
    }

    /// The bytes the process may still take: its limit less the reserve and what it uses
    /// (`docs/spec/isolates.md` 3.3), unbounded when the host does not tell.
    pub(super) fn process_room(&self) -> usize {
        let Some(stats) = self.host.memory.as_deref() else {
            return usize::MAX;
        };
        match (stats.limit(), stats.current()) {
            (Some(limit), Some(used)) => limit
                .saturating_sub(stats.reserve().unwrap_or(0))
                .saturating_sub(used),
            _ => usize::MAX,
        }
    }
}

fn oom(_: OutOfMemory) -> RefError {
    RefError::Rt(rt(exc::OUT_OF_MEMORY, "out of memory"))
}

/// The value `v` of the frozen value `f` made on `heap`, holding its one reference: a scalar as
/// it is, a string borrowed, a dynamic array, record or `UTF8String` copied (the strings in it
/// borrowed, a frozen value in it counted; sharing within it kept), a frozen value counted. On
/// `OutOfMemory` nothing is left made.
pub(super) fn materialize(
    heap: &mut Heap,
    f: &Arc<Frozen>,
    v: Val,
) -> Result<Result<Slot, OutOfMemory>, BadRef> {
    let root = match v {
        Val::Plain(x) => return Ok(Ok(x)),
        Val::Item(k) => k,
    };
    // A leaf (a string, the most read value) is made at once, without the tables of the walk
    let leaf = f.items().get(root as usize).ok_or_else(|| BadRef {
        message: format!("item {root} out of a frozen value"),
    })?;
    if !matches!(leaf, Item::Slots { .. }) {
        return make_item(heap, f, root, leaf);
    }
    // The items reached from the root, each once, in the order found (no recursion: a deep
    // value does not use up Rust's stack)
    let mut order: Vec<u32> = vec![root];
    let mut index: HashMap<u32, usize> = HashMap::from([(root, 0)]);
    let mut next = 0;
    while next < order.len() {
        let k = order[next];
        next += 1;
        if let Some(Item::Slots { slots, .. }) = f.items().get(k as usize) {
            for s in slots {
                if let Val::Item(c) = *s
                    && !index.contains_key(&c)
                {
                    index.insert(c, order.len());
                    order.push(c);
                }
            }
        }
    }
    let mut made: Vec<Slot> = Vec::with_capacity(order.len());
    for &k in &order {
        let item = f.items().get(k as usize).ok_or_else(|| BadRef {
            message: format!("item {k} out of a frozen value"),
        })?;
        match make_item(heap, f, k, item)? {
            Ok(r) => made.push(r),
            Err(e) => {
                for r in made {
                    heap.discard_fresh(r);
                }
                return Ok(Err(e));
            }
        }
    }
    // The slots, then the references past the first of each block
    let mut uses = vec![0u32; order.len()];
    uses[0] = 1;
    for (n, &k) in order.iter().enumerate() {
        if let Some(Item::Slots { slots, .. }) = f.items().get(k as usize) {
            let r = made[n];
            let dst = heap.any_slots_mut(r)?;
            for (d, s) in dst.iter_mut().zip(slots) {
                *d = match *s {
                    Val::Plain(x) => x,
                    Val::Item(c) => {
                        let at = index[&c];
                        uses[at] += 1;
                        made[at]
                    }
                };
            }
        }
    }
    for (r, n) in made.iter().zip(uses) {
        if *r == 0 {
            continue;
        }
        for _ in 1..n {
            heap.add_ref(*r)?;
        }
    }
    Ok(Ok(made[0]))
}

/// The block of item `k` (`item`) of `f`, holding one reference: a string borrowed, the others
/// copied, a record or array with managed slots made with its slots at 0 (written next).
fn make_item(
    heap: &mut Heap,
    f: &Arc<Frozen>,
    k: u32,
    item: &Item,
) -> Result<Result<Slot, OutOfMemory>, BadRef> {
    Ok(match item {
        Item::Str(_) => {
            let b = heap::Borrowed::new(f, k).expect("the item is a string");
            heap.alloc_borrowed(b)
        }
        Item::U8(b) => match copy(b) {
            Ok(b) => heap.alloc_u8(b),
            Err(e) => Err(e),
        },
        Item::Words { ty, words } => match copy(words) {
            Ok(w) => heap
                .place_contents(*ty, heap::Taken::Slots(w))
                .map_err(|(_, e)| e),
            Err(e) => Err(e),
        },
        Item::Packed { ty, items } => match items.part(0, items.len()) {
            Ok(p) => heap
                .place_contents(*ty, heap::Taken::Packed(p))
                .map_err(|(_, e)| e),
            Err(e) => Err(e),
        },
        Item::Slots { ty, slots } => zeros(slots.len()).and_then(|z| heap.alloc_agg(*ty, z)),
        Item::Frozen(g) => heap.alloc_frozen(g.clone()),
        Item::Exception(_) | Item::Moving(_) | Item::Entry(_) | Item::Channel { .. } => {
            Err(BadRef {
                message: "an exception, an entry, a channel or a moving item in a frozen value"
                    .into(),
            })?
        }
    })
}

/// The error of keys of a frozen table the standard library does not make.
fn bad_keys(m: &str) -> RefError {
    RefError::Fatal(format!("the keys of a frozen table: {m}"))
}

/// Entry `i` of an array of a frozen table (widened: the keys may be packed), or the error of an
/// index outside it.
fn at<T: Copy + Into<i64>>(a: &[T], i: i64) -> Result<i64, RefError> {
    usize::try_from(i)
        .ok()
        .and_then(|i| a.get(i))
        .map(|x| (*x).into())
        .ok_or_else(|| {
            RefError::Fatal(format!(
                "a frozen table entry {i} out of range 0..{}",
                a.len()
            ))
        })
}

/// The string of the slot `v` of the frozen value `f` (0 is empty, read from `heap`).
fn frozen_str<'a>(f: &'a Frozen, heap: &'a Heap, v: Val) -> Result<&'a PStr, RefError> {
    match v {
        Val::Plain(0) => Ok(heap.get(0)?),
        Val::Item(k) => f.str_item(k).ok_or_else(|| bad_keys("no string")),
        Val::Plain(_) => Err(bad_keys("no string")),
    }
}

/// The table of a frozen dictionary or set (`docs/spec/bytecode.md` 2.26): the first four
/// fields of the record at its root, the buckets, the hashes, the next entries (as `HashFind`
/// reads them; 2.23) and the keys.
struct Table<'f> {
    buckets: &'f [i64],
    hashes: &'f [i64],
    next: &'f [i64],
    keys: Val,
}

/// The table of the frozen value `f` (`None` for a root at its default value: no entry);
/// anything the standard library does not make is `Fatal`.
fn table(f: &Frozen) -> Result<Option<Table<'_>>, RefError> {
    let fatal = |m: &str| RefError::Fatal(format!("a frozen table: {m}"));
    let slots = match f.root() {
        Val::Plain(0) => return Ok(None),
        Val::Item(k) => match f.items().get(k as usize) {
            Some(Item::Slots { slots, .. }) if slots.len() >= 4 => slots,
            _ => return Err(fatal("no record of four arrays at the root")),
        },
        Val::Plain(_) => return Err(fatal("no record at the root")),
    };
    let words = |v: Val| -> Result<&[i64], RefError> {
        match v {
            Val::Plain(0) => Ok(&[]),
            Val::Item(k) => match f.items().get(k as usize) {
                Some(Item::Words { words, .. }) => Ok(words),
                _ => Err(fatal("no array of integers")),
            },
            Val::Plain(_) => Err(fatal("no array of integers")),
        }
    };
    let t = Table {
        buckets: words(slots[0])?,
        hashes: words(slots[1])?,
        next: words(slots[2])?,
        keys: slots[3],
    };
    if !t.buckets.is_empty() && !t.buckets.len().is_power_of_two() {
        return Err(fatal("the length of the buckets is not a power of 2"));
    }
    Ok(Some(t))
}

impl Table<'_> {
    /// The first entry after `start` (from the bucket of `h` when `start < 0`) whose hash is
    /// `h` and for which `matches` is true; -1 if there is none.
    fn find(
        &self,
        h: i64,
        start: i64,
        mut matches: impl FnMut(i64) -> Result<bool, RefError>,
    ) -> Result<i64, RefError> {
        let mut i = if start >= 0 {
            at(self.next, start)?
        } else if self.buckets.is_empty() {
            -1
        } else {
            self.buckets[(h as u64 & (self.buckets.len() as u64 - 1)) as usize]
        };
        let mut steps = 0usize;
        while i >= 0 {
            steps += 1;
            if steps > self.next.len() {
                return Err(RefError::Fatal(
                    "a chain of a frozen table that goes round".into(),
                ));
            }
            if at(self.hashes, i)? == h && matches(i)? {
                return Ok(i);
            }
            i = at(self.next, i)?;
        }
        Ok(-1)
    }
}

/// `n` slots at 0 (the slots of a record or array whose values are written next).
fn zeros(n: usize) -> Result<Vec<Slot>, OutOfMemory> {
    let mut v = Vec::new();
    heap::try_reserve(&mut v, n)?;
    v.resize(n, 0);
    Ok(v)
}

/// A copy of `items` in a buffer of its own.
fn copy<T: Copy>(items: &[T]) -> Result<Vec<T>, OutOfMemory> {
    let mut v = Vec::new();
    heap::try_reserve(&mut v, items.len())?;
    v.extend_from_slice(items);
    Ok(v)
}
