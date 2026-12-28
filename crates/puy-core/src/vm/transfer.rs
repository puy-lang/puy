//! Copies of values between isolates (`docs/spec/isolates.md` chapters 3, 4 and 7.1;
//! `docs/design/isolates.md` 3.3, 3.5): [`pack`] copies a value out of an isolate's heap into a
//! [`Packet`], which holds nothing of the heap and can go to another thread, and [`unpack`]
//! makes the value again on a heap. The one place values cross isolates; the entries that send
//! and receive (a channel, the start of an isolate, a future's result) call these.
//!
//! A packet is a flat list of items, one per block, so that neither making it nor freeing it
//! recurses: a slot that refers to a block holds the item's number. A block reached twice in one
//! packing (shared, or in a cycle) is one item, so the copy keeps the sharing and the cycles.

use super::heap::{
    Callable, CallableKind, Caps, Contents, Heap, OutOfMemory, PStr, Taken, Trace, try_reserve,
};
use super::packed::Packed;
use crate::bytecode::{
    CLASS_TRANSFERABLE, EXC_SLOT_INNER, EXC_SLOT_MESSAGE, SLOT_PLAIN, SLOT_REF, STDLIB_EXC_BASE,
    STDLIB_EXCEPTIONS, TYPE_DYNARRAY, exc,
};
use std::collections::HashMap;
use std::sync::Arc;

pub use super::heap::BadRef;

/// The function of a stack trace's frame that stands for the isolate boundary
/// (`docs/spec/isolates.md` 4.4): the frames before it ran in the isolate the exception came
/// from. Only in traces, never a frame's function (below `TASK_FN`, which a trace also holds).
pub(super) const ISOLATE_BOUNDARY: u32 = u32::MAX - 3;

/// The position in [`STDLIB_EXCEPTIONS`] of the class a non-transferable exception becomes
/// (`docs/spec/isolates.md` 4.3). Its last slot is `OriginalClassName`.
const ISOLATE_ERROR_INDEX: usize = (exc::ISOLATE_ERROR - STDLIB_EXC_BASE) as usize;

/// A slot's value in a packet: a value that is no reference (an unmanaged slot, or a managed one
/// at its default value 0), or the block of item `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Val {
    Plain(i64),
    Item(u32),
}

/// A block in a packet.
#[derive(Debug)]
pub enum Item {
    /// A string, in its form (one byte per character, UTF-16, short).
    Str(PStr),
    U8(Vec<u8>),
    /// A record, static array or dynamic array with managed slots: its type and each slot.
    Slots {
        ty: u32,
        slots: Vec<Val>,
    },
    /// A record, static array, dynamic array or big set with no managed slot: its type and the
    /// slots as they are.
    Words {
        ty: u32,
        words: Vec<i64>,
    },
    /// A packed dynamic array.
    Packed {
        ty: u32,
        items: Packed,
    },
    Exception(Box<PackedException>),
    /// A frozen value inside the value (`TShared<T>`; `docs/spec/isolates.md` 3.4): its root,
    /// counted, never copied.
    Frozen(Arc<Frozen>),
    /// The entry of a new isolate, at the root of its packet (`docs/spec/isolates.md` 2.6).
    Entry(Box<PackedEntry>),
    /// A channel moved out of the heap (`docs/spec/isolates.md` 14.1): its class and capacity,
    /// and its body, made a proxy where the packet is unpacked.
    Channel {
        class: u32,
        capacity: i64,
        chan: super::channel::ChannelRef,
    },
    /// A block whose contents move into the packet once the packing succeeds (never left in a
    /// packet [`pack`] returns).
    Moving(i64),
}

/// An exception object in a packet (`docs/spec/isolates.md` 4.1): its class, its fields, and
/// what it holds besides them.
#[derive(Debug)]
pub struct PackedException {
    pub class: u32,
    pub slots: Vec<Val>,
    pub trace: Option<Trace>,
    pub suppressed: Vec<Val>,
    pub values: Vec<(String, String)>,
}

/// The entry of a new isolate in a packet (`docs/spec/isolates.md` 2.6): an anonymous method's
/// function and the values of its captured cells, or a routine, or a class method of a class
/// (its function and the class). The cells are made again, not shared.
#[derive(Debug)]
pub struct PackedEntry {
    pub func: u32,
    pub kind: CallableKind,
    pub target: i64,
    /// Each cell: the kind of its value, where it was made (the function and the register), and
    /// the value.
    pub cells: Vec<(u8, u32, u16, Val)>,
}

/// A value copied out of an isolate's heap (`docs/spec/isolates.md` 7.1).
#[derive(Debug)]
pub struct Packet {
    items: Vec<Item>,
    root: Val,
    size: usize,
    /// The number a frozen value was given when it was made (its identity; 0 for a packet that
    /// is not frozen).
    id: u64,
}

impl Packet {
    /// A packet whose value is the channel of `chan` (a proxy of class 0), for the tests of
    /// `channel.rs` (those that run on a thread: not on WASM).
    #[cfg(all(test, not(target_family = "wasm")))]
    pub(super) fn of_channel(chan: super::channel::ChannelRef) -> Packet {
        Packet {
            items: vec![Item::Channel {
                class: 0,
                capacity: 0,
                chan,
            }],
            root: Val::Item(0),
            size: 0,
            id: 0,
        }
    }

    /// The bytes the packet takes, which count toward the usage of the process, not of an
    /// isolate (`docs/spec/isolates.md` 3.3).
    pub fn size(&self) -> usize {
        self.size
    }

    /// The value (its blocks are [`Packet::items`]).
    pub fn root(&self) -> Val {
        self.root
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The identity of a frozen value ([`Packet::freeze`]).
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The packet as a frozen value numbered `id` (`docs/spec/isolates.md` 5.1).
    pub fn freeze(mut self, id: u64) -> Arc<Frozen> {
        self.id = id;
        Arc::new(self)
    }

    /// The string of item `n` (`None` when the item is not a string).
    pub fn str_item(&self, n: u32) -> Option<&PStr> {
        match self.items.get(n as usize)? {
            Item::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// A frozen value (`docs/spec/isolates.md` 7.2): a packet that is never changed again, shared by
/// its root (an `Arc`) between the blocks of `TShared<T>` and the strings borrowed from it, in
/// any isolate.
pub type Frozen = Packet;

/// Why [`pack`] fails.
#[derive(Debug, PartialEq, Eq)]
pub enum PackError {
    /// The packet would not fit the room given, or the allocator refused (`EOutOfMemory` where
    /// the value is sent; the value is left as it was).
    OutOfMemory,
    /// A value that cannot be passed between isolates, or a broken reference: the compiler
    /// checked the types (`docs/spec/isolates.md` 1.3), so this is an internal error (F0001).
    Bad(BadRef),
}

impl From<BadRef> for PackError {
    fn from(b: BadRef) -> Self {
        PackError::Bad(b)
    }
}

impl From<OutOfMemory> for PackError {
    fn from(_: OutOfMemory) -> Self {
        PackError::OutOfMemory
    }
}

/// Copies the value `v`, held in a slot of kind `kind`, into a packet of at most `room` bytes
/// (`docs/spec/isolates.md` 3.3: what is left of the process's limit less its reserve), not
/// counting the contents that move (below), which are allocated already.
///
/// `owned` says the caller hands over the value's reference (a temporary value given to the
/// place that sends; `docs/spec/isolates.md` 3.2): then the contents of a string or a dynamic
/// array of unmanaged elements that nothing else refers to move into the packet instead of
/// being copied, leaving the block empty, and the caller lets go of the value next. Not owned,
/// the value is only read. Either way nothing changes when the packing fails.
pub fn pack(
    heap: &mut Heap,
    v: i64,
    kind: u8,
    owned: bool,
    room: usize,
) -> Result<Packet, PackError> {
    pack_with_origin(heap, v, kind, owned, room).map(|(p, _)| p)
}

/// Where the contents of a packet came from ([`pack_with_origin`]).
#[derive(Debug, Default)]
pub(super) struct Origin {
    /// The items whose contents moved, each with the block they were in, left empty.
    moved: Vec<(u32, i64)>,
    /// Whether the contents of a string or a dynamic array of unmanaged elements were copied.
    pub copied: bool,
}

/// [`pack`], also saying where the contents came from, so that [`put_back`] can undo it while
/// the caller still holds the value.
pub(super) fn pack_with_origin(
    heap: &mut Heap,
    v: i64,
    kind: u8,
    owned: bool,
    room: usize,
) -> Result<(Packet, Origin), PackError> {
    let mut p = Packer {
        heap,
        items: Vec::new(),
        seen: HashMap::new(),
        work: Vec::new(),
        moving: Vec::new(),
        copied: false,
        exports: Vec::new(),
        size: 0,
        moved: 0,
        room,
    };
    let root = p.val(v, kind, owned)?;
    while let Some((n, r, owned)) = p.work.pop() {
        p.fill(n, r, owned)?;
    }
    let Packer {
        mut items,
        moving,
        exports,
        mut size,
        moved,
        copied,
        room,
        ..
    } = p;
    let left = room.saturating_sub(size - moved);
    size = size.saturating_add(export_channels(heap, &mut items, exports, left)?);
    // Nothing can fail from here on: the contents move
    for &(n, r) in &moving {
        items[n as usize] = match heap.take_contents(r)? {
            Taken::Str(s) => Item::Str(s),
            Taken::U8(b) => Item::U8(b),
            Taken::Packed(items) => Item::Packed {
                ty: heap.agg_type(r)?,
                items,
            },
            Taken::Slots(words) => Item::Words {
                ty: heap.agg_type(r)?,
                words,
            },
        };
    }
    let packet = Packet {
        items,
        root,
        size,
        id: 0,
    };
    let origin = Origin {
        moved: moving,
        copied,
    };
    Ok((packet, origin))
}

/// Undoes the packing of a value that was not sent: the contents that moved into `packet` go
/// back to the blocks they were in, which the caller still holds (`docs/spec/isolates.md` 3.2).
/// Nothing is allocated, so it does not run out of memory. What was copied is dropped.
#[cold]
pub(super) fn put_back(heap: &mut Heap, mut packet: Packet, origin: &Origin) -> Result<(), BadRef> {
    for &(n, r) in &origin.moved {
        let (_, taken) = packet
            .items
            .get_mut(n as usize)
            .and_then(take_leaf)
            .ok_or_else(|| BadRef {
                message: format!("item {n} of a packet has no contents to put back"),
            })?;
        heap.put_back_contents(r, taken)?;
    }
    Ok(())
}

/// Copies the entry of a new isolate, the procedural value `v` (an anonymous method, a routine or
/// a class method of a class; `docs/spec/isolates.md` 2.2), into a packet of at most `room`
/// bytes: the function, and the values its captured cells hold now, as one passing (2.6). The
/// value is only read.
pub fn pack_entry(heap: &mut Heap, v: i64, room: usize) -> Result<Packet, PackError> {
    let mut p = Packer {
        heap,
        items: Vec::new(),
        seen: HashMap::new(),
        work: Vec::new(),
        moving: Vec::new(),
        copied: false,
        exports: Vec::new(),
        size: 0,
        moved: 0,
        room,
    };
    let c = p.heap.callable(v)?;
    let mut cells = Vec::new();
    if c.kind == CallableKind::Closure {
        let caps = p.heap.closure_caps(v)?;
        try_reserve(&mut cells, caps.len())?;
        p.count(caps.len() * std::mem::size_of::<(u8, u32, u16, Val)>())?;
        for &cell in caps {
            let (kind, value, func, reg) = p.heap.cell_info(cell)?;
            let val = p.val(value, kind, false)?;
            cells.push((kind, func, reg, val));
        }
    } else if c.kind == CallableKind::Method {
        return Err(not_transferable("a method of an instance"));
    }
    let n = p.new_item(0)?;
    p.items[n as usize] = Item::Entry(Box::new(PackedEntry {
        func: c.func,
        kind: c.kind,
        target: c.target,
        cells,
    }));
    while let Some((n, r, owned)) = p.work.pop() {
        p.fill(n, r, owned)?;
    }
    let Packer {
        mut items,
        exports,
        mut size,
        room,
        ..
    } = p;
    // Nothing moves: the value is only read
    let left = room.saturating_sub(size);
    size = size.saturating_add(export_channels(heap, &mut items, exports, left)?);
    Ok(Packet {
        items,
        root: Val::Item(n),
        size,
        id: 0,
    })
}

/// Copies element `at` of the dynamic array `arr` into a packet of at most `room` bytes, as a
/// dynamic array of that one element (a value in the buffer of a channel moving out of the heap;
/// `docs/spec/isolates.md` 14.1). The array is only read.
pub(super) fn pack_element(
    heap: &mut Heap,
    arr: i64,
    at: usize,
    room: usize,
) -> Result<Packet, PackError> {
    let mut p = Packer {
        heap,
        items: Vec::new(),
        seen: HashMap::new(),
        work: Vec::new(),
        moving: Vec::new(),
        copied: false,
        exports: Vec::new(),
        size: 0,
        moved: 0,
        room,
    };
    let n = p.new_item(0)?;
    let h = p.heap;
    let item = match h.contents(arr)?.contents {
        Contents::Packed { ty, items } => {
            if at >= items.len() {
                return Err(PackError::Bad(BadRef {
                    message: format!("element {at} out of a channel's buffer"),
                }));
            }
            p.count(items.width())?;
            Item::Packed {
                ty,
                items: items.part(at, at + 1)?,
            }
        }
        Contents::Agg { ty, slots } => {
            let entry = h.type_entry(ty).ok_or_else(|| BadRef {
                message: format!("type {ty} out of range"),
            })?;
            let w = entry.elem_width();
            let elem = slots.get(at * w..(at + 1) * w).ok_or_else(|| BadRef {
                message: format!("element {at} out of a channel's buffer"),
            })?;
            if entry.refs.iter().all(|&k| k == SLOT_PLAIN) {
                p.count(std::mem::size_of_val(elem))?;
                Item::Words {
                    ty,
                    words: copy(elem)?,
                }
            } else {
                let slots = p.vals(ty, elem, false)?;
                Item::Slots { ty, slots }
            }
        }
        _ => {
            return Err(PackError::Bad(BadRef {
                message: "the buffer of a channel is not a dynamic array".into(),
            }));
        }
    };
    p.items[n as usize] = item;
    while let Some((n, r, owned)) = p.work.pop() {
        p.fill(n, r, owned)?;
    }
    let Packer {
        mut items,
        exports,
        mut size,
        room,
        ..
    } = p;
    // Nothing moves: the value is only read
    let left = room.saturating_sub(size);
    size = size.saturating_add(export_channels(heap, &mut items, exports, left)?);
    Ok(Packet {
        items,
        root: Val::Item(n),
        size,
        id: 0,
    })
}

/// Moves out of the heap the channels a walk met (`exports`: the item and the object), making
/// their items. Returns the bytes of the values in their buffers, at most `room`.
fn export_channels(
    heap: &mut Heap,
    items: &mut [Item],
    exports: Vec<(u32, i64)>,
    room: usize,
) -> Result<usize, PackError> {
    let mut size = 0usize;
    for (n, obj) in exports {
        let left = room.saturating_sub(size);
        let (chan, bytes) = super::channel::export(heap, obj, left)?;
        size = size.saturating_add(bytes);
        let (class, capacity) = {
            let (ty, _) = heap.any_slots(obj)?;
            let (capacity, _) = super::channel::moved(heap, obj)?.ok_or_else(|| BadRef {
                message: "a channel that did not move out of the heap".into(),
            })?;
            (ty, capacity)
        };
        items[n as usize] = Item::Channel {
            class,
            capacity,
            chan,
        };
    }
    Ok(size)
}

/// The state of one [`pack`].
struct Packer<'h> {
    heap: &'h Heap,
    items: Vec<Item>,
    /// The blocks with more than one reference already made items: reached again, they are the
    /// same item.
    seen: HashMap<i64, u32>,
    /// The items still to fill: (item, block, whether the packing owns the block).
    work: Vec<(u32, i64, bool)>,
    /// The items whose block's contents move, each with the block.
    moving: Vec<(u32, i64)>,
    /// Whether the contents of a string or a dynamic array of unmanaged elements are copied.
    copied: bool,
    /// The items of channels to move out of the heap (the item, the object), once the walk is
    /// done (`docs/spec/isolates.md` 14.1).
    exports: Vec<(u32, i64)>,
    /// The bytes of the packet, the contents that move included.
    size: usize,
    /// The bytes of `size` that move: allocated already, so not counted against `room`.
    moved: usize,
    room: usize,
}

impl Packer<'_> {
    /// Counts `bytes` more of the packet against the room.
    fn count(&mut self, bytes: usize) -> Result<(), PackError> {
        self.size = self.size.saturating_add(bytes);
        if self.size - self.moved > self.room {
            return Err(PackError::OutOfMemory);
        }
        Ok(())
    }

    /// Counts the `bytes` of the contents of item `n` (the block `r`), which move into the packet
    /// once the packing succeeds: nothing is allocated for them, so the room does not limit them
    /// (`docs/spec/isolates.md` 3.3).
    fn move_later(&mut self, n: u32, r: i64, bytes: usize) {
        self.size = self.size.saturating_add(bytes);
        self.moved = self.moved.saturating_add(bytes);
        self.moving.push((n, r));
    }

    /// A new item, filled later (or moved).
    fn new_item(&mut self, r: i64) -> Result<u32, PackError> {
        self.count(std::mem::size_of::<Item>())?;
        let n = u32::try_from(self.items.len()).map_err(|_| PackError::OutOfMemory)?;
        if self.items.len() == self.items.capacity() {
            let more = self.items.len().max(4);
            try_reserve(&mut self.items, more)?;
        }
        self.items.push(Item::Moving(r));
        Ok(n)
    }

    /// The packet's value of the value `v` of a slot of kind `kind`; `owned` says whether the
    /// packing owns the slot's reference.
    fn val(&mut self, v: i64, kind: u8, owned: bool) -> Result<Val, PackError> {
        if kind == SLOT_PLAIN || v == 0 {
            return Ok(Val::Plain(v));
        }
        if kind != SLOT_REF {
            return Err(not_transferable(
                "a value of type `TObject` or of an interface",
            ));
        }
        if let Some(&n) = self.seen.get(&v) {
            return Ok(Val::Item(n));
        }
        let seen = self.heap.contents(v)?;
        let n = self.new_item(v)?;
        if seen.rc >= 2 {
            self.seen.insert(v, n);
        }
        // Only a block the packing owns all of can give up its contents: its one reference is
        // the owned slot's
        let owned = owned && seen.rc == 1 && !seen.lent;
        if self.work.len() == self.work.capacity() {
            let more = self.work.len().max(4);
            try_reserve(&mut self.work, more)?;
        }
        self.work.push((n, v, owned));
        Ok(Val::Item(n))
    }

    /// The packet's values of `slots` of a block of type `ty` (`owned`: the packing owns the
    /// block).
    fn vals(&mut self, ty: u32, slots: &[i64], owned: bool) -> Result<Vec<Val>, PackError> {
        let heap = self.heap;
        self.vals_by(slots, |i| heap.slot_kind(ty, i), owned)
    }

    /// The packet's values of `slots`, slot `i` being of kind `kind(i)`.
    fn vals_by(
        &mut self,
        slots: &[i64],
        kind: impl Fn(usize) -> u8,
        owned: bool,
    ) -> Result<Vec<Val>, PackError> {
        // One `Val` per slot, what the packet allocates
        self.count(slots.len().saturating_mul(std::mem::size_of::<Val>()))?;
        let mut out = Vec::new();
        try_reserve(&mut out, slots.len())?;
        for (i, &s) in slots.iter().enumerate() {
            out.push(self.val(s, kind(i), owned)?);
        }
        Ok(out)
    }

    /// Fills item `n` with the block `r`.
    fn fill(&mut self, n: u32, r: i64, owned: bool) -> Result<(), PackError> {
        let heap = self.heap;
        let item = match heap.contents(r)?.contents {
            Contents::Str(s) => {
                // A borrowed string is copied into a buffer of its own (3.4)
                if owned && !s.is_borrowed() {
                    self.move_later(n, r, text_size(s));
                    return Ok(());
                }
                self.count(text_size(s))?;
                self.copied |= !s.is_empty();
                Item::Str(copy_str(s)?)
            }
            Contents::U8(b) => {
                if owned {
                    self.move_later(n, r, b.len());
                    return Ok(());
                }
                self.count(b.len())?;
                self.copied |= !b.is_empty();
                Item::U8(copy(b)?)
            }
            Contents::Packed { ty, items } => {
                let size = items.len() * items.width();
                if owned {
                    self.move_later(n, r, size);
                    return Ok(());
                }
                self.count(size)?;
                self.copied |= size > 0;
                Item::Packed {
                    ty,
                    items: items.part(0, items.len())?,
                }
            }
            Contents::Agg { ty, slots } => {
                let entry = heap.type_entry(ty).ok_or_else(|| BadRef {
                    message: format!("type {ty} out of range"),
                })?;
                if entry.refs.iter().all(|&k| k == SLOT_PLAIN) {
                    // The elements of a dynamic array move; a record's or a static array's few
                    // slots are copied (`docs/spec/isolates.md` 3.2)
                    if owned && entry.kind == TYPE_DYNARRAY {
                        self.move_later(n, r, std::mem::size_of_val(slots));
                        return Ok(());
                    }
                    self.count(std::mem::size_of_val(slots))?;
                    self.copied |= entry.kind == TYPE_DYNARRAY && !slots.is_empty();
                    Item::Words {
                        ty,
                        words: copy(slots)?,
                    }
                } else {
                    let slots = self.vals(ty, slots, owned)?;
                    Item::Slots { ty, slots }
                }
            }
            Contents::Obj {
                ty,
                slots,
                trace,
                suppressed,
                values,
                ext,
            } => {
                if heap.is_channel_class(ty) {
                    // Moved out of the heap once the walk is done (it changes the object)
                    let _ = slots;
                    if self.exports.len() == self.exports.capacity() {
                        let more = self.exports.len().max(4);
                        try_reserve(&mut self.exports, more)?;
                    }
                    self.exports.push((n, r));
                    return Ok(());
                }
                if !heap.class_is(ty, exc::EXCEPTION) {
                    return Err(not_transferable(heap.type_name(ty)));
                }
                // What an exception object holds is never moved: the object stays with its
                // references, and its destructor may still read them
                let trace = match trace {
                    Some(t) => {
                        self.count(std::mem::size_of_val(&t.frames[..]))?;
                        if let Some(v) = &t.vars {
                            self.count(v.size())?;
                        }
                        Some(Trace {
                            frames: copy(&t.frames)?,
                            omitted: t.omitted,
                            vars: t.vars.as_ref().map(|v| {
                                Box::new(super::heap::TraceVars {
                                    frames: v.frames.clone(),
                                    keeper: None,
                                })
                            }),
                        })
                    }
                    None => None,
                };
                let suppressed = self.vals_by(suppressed, |_| SLOT_REF, false)?;
                let transferable = heap
                    .type_entry(ty)
                    .is_some_and(|e| e.flags & CLASS_TRANSFERABLE != 0)
                    && !ext;
                let exception = if transferable {
                    let mut kept = Vec::new();
                    try_reserve(&mut kept, values.len())?;
                    for (e, v) in values {
                        self.count(e.len() + v.len())?;
                        kept.push((copy_string(e)?, copy_string(v)?));
                    }
                    PackedException {
                        class: ty,
                        slots: self.vals(ty, slots, false)?,
                        trace,
                        suppressed,
                        values: kept,
                    }
                } else {
                    self.isolate_error(ty, slots, trace, suppressed)?
                };
                self.count(std::mem::size_of::<PackedException>())?;
                Item::Exception(Box::new(exception))
            }
            Contents::Frozen(f) => Item::Frozen(f.clone()),
            Contents::Other => {
                return Err(not_transferable("a procedural value"));
            }
        };
        self.items[n as usize] = item;
        Ok(())
    }

    /// The `EIsolateError` an exception of the class `ty`, which cannot be passed between
    /// isolates, becomes (`docs/spec/isolates.md` 4.3): the class name, the message, the stack
    /// trace, `InnerException` and `Suppressed` (each converted alike).
    fn isolate_error(
        &mut self,
        ty: u32,
        slots: &[i64],
        trace: Option<Trace>,
        suppressed: Vec<Val>,
    ) -> Result<PackedException, PackError> {
        let heap = self.heap;
        let class_name = STDLIB_EXCEPTIONS[ISOLATE_ERROR_INDEX];
        let class = heap
            .stdlib_exception(ISOLATE_ERROR_INDEX)
            .ok_or_else(|| BadRef {
                message: format!("`{class_name}` is not in the module's type section"),
            })?;
        let n = heap.type_entry(class).map_or(0, |e| e.slots as usize);
        let name_slot = n.wrapping_sub(1);
        if n <= EXC_SLOT_INNER as usize + 1 || heap.slot_kind(class, name_slot) != SLOT_REF {
            return Err(PackError::Bad(BadRef {
                message: format!("`{class_name}` does not end with its class name field"),
            }));
        }
        let field = |i: u32| slots.get(i as usize).copied().unwrap_or(0);
        let mut out = Vec::new();
        try_reserve(&mut out, n)?;
        out.resize(n, Val::Plain(0));
        self.count(n * std::mem::size_of::<Val>())?;
        out[EXC_SLOT_MESSAGE as usize] = self.val(field(EXC_SLOT_MESSAGE), SLOT_REF, false)?;
        out[EXC_SLOT_INNER as usize] = self.val(field(EXC_SLOT_INNER), SLOT_REF, false)?;
        let name = PStr::from_text(super::class_decl_name(heap.type_name(ty)))?;
        self.count(text_size(&name))?;
        let k = self.new_item(0)?;
        self.items[k as usize] = Item::Str(name);
        out[name_slot] = Val::Item(k);
        Ok(PackedException {
            class,
            slots: out,
            trace,
            suppressed,
            values: Vec::new(),
        })
    }
}

/// The `OriginalClassName` of the exception `x` when it is an `EIsolateError` (its report shows
/// it; `docs/spec/isolates.md` 4.3), `None` for another class.
pub(super) fn original_class_name(heap: &Heap, x: i64) -> Result<Option<String>, BadRef> {
    let Some(class) = heap.stdlib_exception(ISOLATE_ERROR_INDEX) else {
        return Ok(None);
    };
    if !heap.class_is(heap.exc_type(x)?, class) {
        return Ok(None);
    }
    let slot = heap
        .type_entry(class)
        .map_or(0, |e| e.slots)
        .wrapping_sub(1);
    let name = heap.exc_slot(x, slot)?.unwrap_or(0);
    Ok(Some(heap.get(name)?.text()))
}

/// The bytes of the text of a string (as a packet holds it: a borrowed one is copied).
fn text_size(s: &PStr) -> usize {
    match s {
        PStr::Ascii(b) => b.len(),
        PStr::Utf16(u) => u.len() * 2,
        PStr::Short(_) => 0,
        PStr::Borrowed(_) => {
            let n = s.len();
            if s.iter_units().all(|u| u < 0x80) {
                n
            } else {
                n * 2
            }
        }
    }
}

/// A copy of a string, in the same form (a borrowed one in a buffer of its own).
fn copy_str(s: &PStr) -> Result<PStr, OutOfMemory> {
    Ok(match s {
        PStr::Ascii(b) => PStr::Ascii(copy(b)?),
        PStr::Utf16(u) => PStr::Utf16(copy(u)?),
        PStr::Short(x) => PStr::Short(*x),
        PStr::Borrowed(_) => s.to_owned_str()?,
    })
}

/// A copy of `items` in a buffer of its own.
fn copy<T: Copy>(items: &[T]) -> Result<Vec<T>, OutOfMemory> {
    let mut v = Vec::new();
    try_reserve(&mut v, items.len())?;
    v.extend_from_slice(items);
    Ok(v)
}

/// A copy of a Rust string.
fn copy_string(s: &str) -> Result<String, OutOfMemory> {
    Ok(String::from_utf8(copy(s.as_bytes())?).expect("a copy of a `str` is UTF-8"))
}

fn not_transferable(what: &str) -> PackError {
    PackError::Bad(BadRef {
        message: format!("{what} cannot be passed between isolates"),
    })
}

/// Makes the value of `packet` on `heap` (`docs/spec/isolates.md` 3.1, 4.1) and returns it,
/// holding its one reference (a slot's value of the kind it was packed from). The contents of
/// the packet become the blocks' (nothing is copied again); an exception is made without running
/// a constructor, and its stack trace gets the isolate boundary at its end (4.4).
///
/// When a block does not fit the heap's limit (`EOutOfMemory` where the value is received), the
/// blocks made so far are freed without running anything and the packet is given back as it was.
pub fn unpack(
    heap: &mut Heap,
    packet: Packet,
) -> Result<Result<i64, (Packet, OutOfMemory)>, BadRef> {
    let Packet {
        mut items,
        root,
        size,
        ..
    } = packet;
    // The blocks, and the number of references each gets
    let mut refs: Vec<i64> = Vec::new();
    let mut uses: Vec<u32> = Vec::new();
    if try_reserve(&mut refs, items.len()).is_err() || try_reserve(&mut uses, items.len()).is_err()
    {
        return Ok(Err((
            Packet {
                items,
                root,
                size,
                id: 0,
            },
            OutOfMemory,
        )));
    }
    uses.resize(items.len(), 0);
    for n in 0..items.len() {
        match make_block(heap, &mut items[n])? {
            Ok(r) => refs.push(r),
            Err(OutOfMemory) => {
                // Free what was made, the leaves giving their contents back
                for (k, r) in refs.into_iter().enumerate() {
                    if matches!(items[k], Item::Channel { .. }) {
                        super::channel::discard_proxy(heap, r);
                        continue;
                    }
                    if let Some(taken) = heap.discard_fresh(r) {
                        give_back(&mut items[k], taken);
                    }
                }
                return Ok(Err((
                    Packet {
                        items,
                        root,
                        size,
                        id: 0,
                    },
                    OutOfMemory,
                )));
            }
        }
    }
    let mut resolve = |v: Val| match v {
        Val::Plain(x) => x,
        Val::Item(k) => {
            uses[k as usize] += 1;
            refs[k as usize]
        }
    };
    let value = resolve(root);
    // Every slot is written before any count goes up: a record's slots are written while its
    // count is 1
    for (n, item) in items.into_iter().enumerate() {
        let r = refs[n];
        match item {
            Item::Slots { slots, .. } => {
                let dst = heap.any_slots_mut(r)?;
                for (d, v) in dst.iter_mut().zip(slots) {
                    *d = resolve(v);
                }
            }
            Item::Entry(e) => {
                let cells: Vec<i64> = heap
                    .closure_caps(r)
                    .map(<[i64]>::to_vec)
                    .unwrap_or_default();
                for (cell, (_, _, _, v)) in cells.into_iter().zip(e.cells) {
                    *heap.cell_mut(cell)? = resolve(v);
                }
            }
            Item::Exception(x) => {
                let PackedException {
                    slots,
                    trace,
                    suppressed,
                    values,
                    ..
                } = *x;
                let dst = heap.any_slots_mut(r)?;
                for (d, v) in dst.iter_mut().zip(slots) {
                    *d = resolve(v);
                }
                if let Some(mut t) = trace {
                    t.frames
                        .push(super::task::trace_boundary(ISOLATE_BOUNDARY, t.omitted));
                    if let Some(v) = &mut t.vars {
                        v.frames.push(None);
                    }
                    heap.set_exc_trace(r, t)?;
                }
                for s in suppressed {
                    let s = resolve(s);
                    heap.exc_push_suppressed(r, s)?;
                }
                for (e, v) in values {
                    heap.exc_push_value(r, e, v)?;
                }
            }
            _ => {}
        }
    }
    // A block was made holding its first reference; the others count it
    for (r, n) in refs.into_iter().zip(uses) {
        for _ in 1..n {
            heap.add_ref(r)?;
        }
    }
    Ok(Ok(value))
}

/// The block of item `item`: a leaf takes the item's contents (the item is left empty); a
/// record, an array with managed slots and an exception object are made with every slot 0.
fn make_block(heap: &mut Heap, item: &mut Item) -> Result<Result<i64, OutOfMemory>, BadRef> {
    if let Some((ty, taken)) = take_leaf(item) {
        return Ok(heap.place_contents(ty, taken).map_err(|(taken, oom)| {
            give_back(item, taken);
            oom
        }));
    }
    match item {
        Item::Str(_) | Item::U8(_) | Item::Words { .. } | Item::Packed { .. } => {
            unreachable!("`take_leaf` takes the contents of a leaf")
        }
        Item::Slots { ty, slots } => {
            let mut zero = Vec::new();
            if try_reserve(&mut zero, slots.len()).is_err() {
                return Ok(Err(OutOfMemory));
            }
            zero.resize(slots.len(), 0);
            Ok(heap.alloc_agg(*ty, zero))
        }
        Item::Exception(x) => {
            let h = heap.alloc_obj(x.class)?;
            if let Ok(h) = h {
                let n = heap.any_slots(h)?.1.len();
                if n != x.slots.len() {
                    return Err(BadRef {
                        message: format!("an exception of {n} slots packed with {}", x.slots.len()),
                    });
                }
            }
            Ok(h)
        }
        Item::Frozen(f) => Ok(heap.alloc_frozen(f.clone())),
        Item::Channel {
            class,
            capacity,
            chan,
        } => super::channel::make_proxy(heap, *class, *capacity, chan),
        Item::Entry(e) => {
            if e.kind != CallableKind::Closure {
                return Ok(heap.alloc_callable(Callable {
                    kind: e.kind,
                    func: e.func,
                    target: e.target,
                }));
            }
            let mut cells = Vec::new();
            if try_reserve(&mut cells, e.cells.len()).is_err() {
                return Ok(Err(OutOfMemory));
            }
            for &(kind, func, reg, _) in &e.cells {
                match heap.alloc_cell(kind, func, reg) {
                    Ok(c) => cells.push(c),
                    Err(OutOfMemory) => {
                        for c in cells {
                            heap.release(c)?;
                        }
                        return Ok(Err(OutOfMemory));
                    }
                }
            }
            let caps = match Caps::new(&cells) {
                Ok(caps) => caps,
                Err(OutOfMemory) => {
                    for c in cells {
                        heap.release(c)?;
                    }
                    return Ok(Err(OutOfMemory));
                }
            };
            match heap.alloc_closure(e.func, caps) {
                Ok(r) => Ok(Ok(r)),
                Err(OutOfMemory) => {
                    for c in cells {
                        heap.release(c)?;
                    }
                    Ok(Err(OutOfMemory))
                }
            }
        }
        Item::Moving(_) => Err(BadRef {
            message: "a packet with contents that did not move".to_string(),
        }),
    }
}

/// The contents of a leaf (a string, or an array of unmanaged elements) and its type, taken out
/// of the item, which is left empty. `None` for any other item.
fn take_leaf(item: &mut Item) -> Option<(u32, Taken)> {
    match item {
        Item::Str(s) => {
            let s = std::mem::replace(s, PStr::Ascii(Vec::new()));
            Some((0, Taken::Str(s)))
        }
        Item::U8(b) => Some((0, Taken::U8(std::mem::take(b)))),
        Item::Words { ty, words } => Some((*ty, Taken::Slots(std::mem::take(words)))),
        Item::Packed { ty, items } => Some((*ty, Taken::Packed(items.take()))),
        _ => None,
    }
}

/// Puts back into `item` the contents [`take_leaf`] took from it.
fn give_back(item: &mut Item, taken: Taken) {
    match (item, taken) {
        (Item::Str(s), Taken::Str(t)) => *s = t,
        (Item::U8(b), Taken::U8(t)) => *b = t,
        (Item::Words { words, .. }, Taken::Slots(t)) => *words = t,
        (Item::Packed { items, .. }, Taken::Packed(t)) => *items = t,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::Isolate;
    use super::super::heap::Elems;
    use super::super::tests::{global_of, report_of, run_between};
    use super::*;

    // The exception number used by the transfer path must still name Puy.Isolates.EIsolateError.
    #[test]
    fn isolate_error_number_matches_the_stdlib_exception_table() {
        assert_eq!(
            STDLIB_EXCEPTIONS[ISOLATE_ERROR_INDEX],
            "Puy.Isolates.EIsolateError"
        );
    }

    /// Copies the global variable `from` (`U.A`) into the global variable `to` through a packet:
    /// [`pack`] (handing over `from`'s reference when `owned`, which then lets go of it) and
    /// [`unpack`] on the same heap.
    fn copy_global(iso: &mut Isolate, from: &str, to: &str, owned: bool) -> Packet {
        let (f, kind) = global_of(iso, from);
        let (t, _) = global_of(iso, to);
        let v = iso.globals[f];
        let packet = pack(&mut iso.heap, v, kind, owned, usize::MAX).unwrap();
        if owned {
            iso.globals[f] = 0;
            iso.heap.release_kind(v, kind).unwrap();
        }
        let info = format!("{} items, {} bytes", packet.items().len(), packet.size());
        let r = unpack(&mut iso.heap, packet).unwrap().unwrap();
        let old = std::mem::replace(&mut iso.globals[t], r);
        iso.heap.release_kind(old, kind).unwrap();
        // A packet for the tests that look at it again
        let again = pack(&mut iso.heap, iso.globals[t], kind, false, usize::MAX).unwrap();
        assert!(again.size() > 0, "{info}");
        again
    }

    const VALUES_UNIT: &str = "unit U;
interface
type
  TColor = (Red, Green, Blue);
  TLine = record
    Name: string;
    Nums: TArray<Integer>;
  end;
  TBox = record
    I: Int64;
    D: Double;
    C: Char;
    B: Boolean;
    Col: TColor;
    Small: set of TColor;
    Big: set of Byte;
    Ascii, Wide, Long: string;
    U8: UTF8String;
    Fixed: array[0..2] of string;
    Lines: TArray<TLine>;
    Bytes: TArray<Byte>;
    X, Y: TArray<Integer>;
    Info: PTypeInfo;
  end;
var
  A, B: TBox;
implementation
finalization
  WriteLn(B.I, ' ', B.D:0:2, ' ', B.C, ' ', B.B, ' ', Ord(B.Col), ' ', TColor.Blue in B.Small,
    ' ', 200 in B.Big, ' ', 7 in B.Big);
  WriteLn(B.Ascii, ' ', B.Wide, ' ', Length(B.Long), ' ', B.U8, ' ', Length(B.U8));
  WriteLn(B.Fixed[0], B.Fixed[1], B.Fixed[2], ' ', Length(B.Lines), ' ', B.Lines[1].Name,
    ' ', B.Lines[1].Nums[2], ' ', Length(B.Bytes), ' ', B.Bytes[3]);
  WriteLn(B.Info = TypeInfo(TLine), ' ', B.Info = TypeInfo(TBox));
  // The two fields share one array in the copy too, and the copy is apart from the original
  B.X[0] := 99;
  WriteLn(B.Y[0], ' ', A.X[0], ' ', A.Y[0]);
  B.Lines[1].Nums[0] := 5;
  WriteLn(A.Lines[1].Nums[0]);
end.
";

    // Each kind of value that can be passed between isolates (scalars, strings in each form,
    // static and dynamic arrays, records, sets, `PTypeInfo`) comes out of a packet the same, with
    // two fields that refer to one dynamic array still sharing it, apart from the original, and
    // nothing leaked
    #[test]
    fn values_come_out_of_a_packet_the_same() {
        let src = "program T;
uses System.SysUtils, U;
var I: Integer;
begin
  A.I := -1234567890123; A.D := 2.5; A.C := 'z'; A.B := True; A.Col := TColor.Green;
  A.Small := [TColor.Red, TColor.Blue]; A.Big := [7, 200];
  A.Ascii := 'ab' + IntToStr(42); A.Wide := 'あい' + 'う'; A.Long := StringOfChar('x', 100);
  A.U8 := UTF8String('é' + IntToStr(1));
  A.Fixed[0] := 'p'; A.Fixed[1] := 'q' + 'r'; A.Fixed[2] := '';
  SetLength(A.Lines, 2);
  A.Lines[1].Name := 'second';
  A.Lines[1].Nums := [1, 2, 3];
  SetLength(A.Bytes, 4);
  for I := 0 to 3 do A.Bytes[I] := I * 10;
  A.X := [1, 2];
  A.Y := A.X;
  A.Info := TypeInfo(TLine);
end.
";
        let (out, status) = run_between(VALUES_UNIT, src, |iso| {
            copy_global(iso, "U.A", "U.B", false);
        });
        assert_eq!(
            out,
            "-1234567890123 2.50 z TRUE 1 TRUE TRUE TRUE\n\
             ab42 あいう 100 é1 3\n\
             pqr 2 second 3 4 30\n\
             TRUE FALSE\n\
             99 1 1\n\
             1\n"
        );
        assert_eq!(status.leaks, vec![]);
    }

    // A cycle (an array whose element refers to the array) comes out as a cycle of the copy:
    // the packing stops at the block it already took
    #[test]
    fn a_cycle_comes_out_as_a_cycle() {
        let unit = "unit U;
interface
type
  TNode = record
    Name: string;
    Kids: TArray<TNode>;
  end;
var
  A, B: TArray<TNode>;
implementation
finalization
  B[0].Kids[0].Name := 'changed';
  WriteLn(B[0].Name, ' ', A[0].Name, ' ', Length(B[0].Kids[0].Kids[0].Kids));
  // Cycles are never freed by counting
  A[0].Kids := nil;
  B[0].Kids := nil;
end.
";
        let src = "program T;
uses System.SysUtils, U;
begin
  SetLength(A, 1);
  A[0].Name := 'n' + IntToStr(0);
  A[0].Kids := A;
end.
";
        let (out, status) = run_between(unit, src, |iso| {
            let packet = copy_global(iso, "U.A", "U.B", false);
            // One array, one string: the cycle is one item
            assert_eq!(packet.items().len(), 2);
        });
        assert_eq!(out, "changed n0 1\n");
        assert_eq!(status.leaks, vec![]);
    }

    const MOVES_UNIT: &str = "unit U;
interface
type
  TRec = record
    Name: string;
    Nums: TArray<Int64>;
  end;
var
  S, S2, T: string;
  R, R2: TRec;
implementation
finalization
  WriteLn(S2, ' ', T, ' ', R2.Name, ' ', Length(R2.Nums), ' ', R2.Nums[999]);
end.
";

    const MOVES_PROGRAM: &str = "program T;
uses System.SysUtils, U;
var I: Integer;
begin
  S := StringOfChar('s', 50);
  T := S;
  R.Name := StringOfChar('n', 40);
  SetLength(R.Nums, 1000);
  for I := 0 to 999 do R.Nums[I] := I;
end.
";

    /// What a packet of `U.R` allocates besides the contents that can move: the items of the
    /// record, its string and its array, and the record's two slots.
    const MOVES_OWN: usize = 3 * std::mem::size_of::<Item>() + 2 * std::mem::size_of::<Val>();

    /// The address of the text of a string block.
    fn text_at(heap: &Heap, r: i64) -> usize {
        match heap.get(r).unwrap() {
            PStr::Ascii(b) => b.as_ptr() as usize,
            PStr::Utf16(u) => u.as_ptr() as usize,
            PStr::Short(_) | PStr::Borrowed(_) => panic!("the string has no buffer of its own"),
        }
    }

    // Packing a value whose reference it is given moves the text of a string and the elements of
    // a dynamic array of unmanaged elements that nothing else refers to: the packet and then the
    // new blocks hold the same buffers (`docs/spec/isolates.md` 3.2)
    #[test]
    fn owned_contents_move_without_copying() {
        let (out, status) = run_between(MOVES_UNIT, MOVES_PROGRAM, |iso| {
            let (r, _) = global_of(iso, "U.R");
            let rec = iso.globals[r];
            let slots = iso.heap.any_slots(rec).unwrap().1.to_vec();
            let (name_at, nums_at) = (
                text_at(&iso.heap, slots[0]),
                iso.heap.elems(slots[1]).unwrap().as_ptr() as usize,
            );
            let (r, kind) = global_of(iso, "U.R");
            let v = std::mem::take(&mut iso.globals[r]);
            let packet = pack(&mut iso.heap, v, kind, true, usize::MAX).unwrap();
            // The blocks are left empty and let go of
            assert_eq!(iso.heap.get(slots[0]).unwrap().len(), 0);
            assert_eq!(iso.heap.elems(slots[1]).unwrap().len(), 0);
            iso.heap.release_kind(v, kind).unwrap();
            let moved = |item: &Item| match item {
                Item::Str(PStr::Ascii(b)) => b.as_ptr() as usize,
                Item::Words { words, .. } => words.as_ptr() as usize,
                other => panic!("{other:?}"),
            };
            let Val::Item(root) = packet.root() else {
                panic!("a record is a block");
            };
            let Item::Slots { slots: fields, .. } = &packet.items()[root as usize] else {
                panic!("a record with managed fields");
            };
            let at = |v: Val| match v {
                Val::Item(n) => moved(&packet.items()[n as usize]),
                Val::Plain(_) => panic!("a block"),
            };
            assert_eq!((at(fields[0]), at(fields[1])), (name_at, nums_at));
            let (r2, _) = global_of(iso, "U.R2");
            let made = unpack(&mut iso.heap, packet).unwrap().unwrap();
            iso.globals[r2] = made;
            let slots = iso.heap.any_slots(made).unwrap().1.to_vec();
            assert_eq!(text_at(&iso.heap, slots[0]), name_at);
            assert_eq!(iso.heap.elems(slots[1]).unwrap().as_ptr() as usize, nums_at);
            // `S` has two references (`S` and `T`): copied, both left as they were
            let (s, kind) = global_of(iso, "U.S");
            let (s2, _) = global_of(iso, "U.S2");
            let v = iso.globals[s];
            let at = text_at(&iso.heap, v);
            let packet = pack(&mut iso.heap, v, kind, true, usize::MAX).unwrap();
            let Item::Str(PStr::Ascii(b)) = &packet.items()[0] else {
                panic!("a string");
            };
            assert_ne!(b.as_ptr() as usize, at);
            assert_eq!(text_at(&iso.heap, v), at);
            iso.globals[s2] = unpack(&mut iso.heap, packet).unwrap().unwrap();
        });
        assert_eq!(
            out,
            "ssssssssssssssssssssssssssssssssssssssssssssssssss ssssssssssssssssssssssssssssssssssssssssssssssssss nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn 1000 999\n"
        );
        assert_eq!(status.leaks, vec![]);
    }

    // The elements of a packed array move or are copied as those of slots: the packet and the new
    // block hold the same buffer when nothing else refers to it, and count it at the size of its
    // elements (`docs/spec/isolates.md` 3.2, 3.3)
    #[test]
    fn packed_elements_move_without_copying() {
        let unit = MOVES_UNIT.replace("TArray<Int64>", "TArray<Integer>");
        let (out, status) = run_between(&unit, MOVES_PROGRAM, |iso| {
            let at = |iso: &Isolate, rec: i64| {
                let nums = iso.heap.any_slots(rec).unwrap().1[1];
                match iso.heap.array_elems(nums).unwrap() {
                    Elems::Packed(Packed::I32(v)) => v.as_ptr() as usize,
                    _ => panic!("an array of `Integer`"),
                }
            };
            let (r, kind) = global_of(iso, "U.R");
            let (r2, _) = global_of(iso, "U.R2");
            let v = iso.globals[r];
            let nums_at = at(iso, v);
            let copied = pack(&mut iso.heap, v, kind, false, usize::MAX).unwrap();
            assert_eq!(copied.size(), MOVES_OWN + 40 + 4000);
            assert_eq!(at(iso, v), nums_at);
            iso.globals[r] = 0;
            let packet = pack(&mut iso.heap, v, kind, true, usize::MAX).unwrap();
            assert_eq!(packet.size(), MOVES_OWN + 40 + 4000);
            iso.heap.release_kind(v, kind).unwrap();
            let made = unpack(&mut iso.heap, packet).unwrap().unwrap();
            assert_eq!(at(iso, made), nums_at);
            iso.globals[r2] = made;
        });
        assert!(out.ends_with(" 1000 999\n"), "{out}");
        assert_eq!(status.leaks, vec![]);
    }

    // A value that moved into a packet and was not sent goes back to its blocks: the same buffers,
    // counted in the isolate's usage as before (`docs/spec/isolates.md` 3.2)
    #[test]
    fn put_back_undoes_a_move() {
        let (out, status) = run_between(MOVES_UNIT, MOVES_PROGRAM, |iso| {
            let (r, kind) = global_of(iso, "U.R");
            let v = iso.globals[r];
            let slots = iso.heap.any_slots(v).unwrap().1.to_vec();
            let at = |heap: &Heap| {
                (
                    text_at(heap, slots[0]),
                    heap.elems(slots[1]).unwrap().as_ptr() as usize,
                )
            };
            let (before, used) = (at(&iso.heap), iso.heap.used());
            let (packet, origin) =
                pack_with_origin(&mut iso.heap, v, kind, true, usize::MAX).unwrap();
            assert!(!origin.copied);
            assert_eq!(iso.heap.elems(slots[1]).unwrap().len(), 0);
            assert!(iso.heap.used() < used);
            put_back(&mut iso.heap, packet, &origin).unwrap();
            assert_eq!((at(&iso.heap), iso.heap.used()), (before, used));
            let (r2, _) = global_of(iso, "U.R2");
            iso.globals[r2] = std::mem::take(&mut iso.globals[r]);
            // `S` has two references: copied
            let (s, kind) = global_of(iso, "U.S");
            let v = iso.globals[s];
            let (_, origin) = pack_with_origin(&mut iso.heap, v, kind, true, usize::MAX).unwrap();
            assert!(origin.copied);
        });
        assert!(out.ends_with(" 1000 999\n"), "{out}");
        assert_eq!(status.leaks, vec![]);
    }

    // Packing a value whose reference it is not given copies everything, even what has one
    // reference: the value stays as it was
    #[test]
    fn borrowed_contents_are_copied() {
        let (out, status) = run_between(MOVES_UNIT, MOVES_PROGRAM, |iso| {
            let (r, kind) = global_of(iso, "U.R");
            let rec = iso.globals[r];
            let slots = iso.heap.any_slots(rec).unwrap().1.to_vec();
            let name_at = text_at(&iso.heap, slots[0]);
            let packet = pack(&mut iso.heap, rec, kind, false, usize::MAX).unwrap();
            assert_eq!(text_at(&iso.heap, slots[0]), name_at);
            assert_eq!(iso.heap.elems(slots[1]).unwrap().len(), 1000);
            let (r2, _) = global_of(iso, "U.R2");
            iso.globals[r2] = unpack(&mut iso.heap, packet).unwrap().unwrap();
            let made = iso.heap.any_slots(iso.globals[r2]).unwrap().1.to_vec();
            assert_ne!(text_at(&iso.heap, made[0]), name_at);
            let (s, _) = global_of(iso, "U.S");
            let (s2, _) = global_of(iso, "U.S2");
            iso.globals[s2] = iso.globals[s];
            iso.heap.add_ref(iso.globals[s]).unwrap();
        });
        assert!(out.ends_with(" 1000 999\n"), "{out}");
        assert_eq!(status.leaks, vec![]);
    }

    // A packet larger than the room is refused and the value is left as it was, even one whose
    // reference was handed over; a value that does not fit the receiving heap gives the packet
    // back whole, and nothing is left on that heap
    #[test]
    fn out_of_room_leaves_the_value_and_the_packet() {
        let (out, status) = run_between(MOVES_UNIT, MOVES_PROGRAM, |iso| {
            let (r, kind) = global_of(iso, "U.R");
            let rec = iso.globals[r];
            let slots = iso.heap.any_slots(rec).unwrap().1.to_vec();
            assert_eq!(
                pack(&mut iso.heap, rec, kind, true, MOVES_OWN - 1).unwrap_err(),
                PackError::OutOfMemory
            );
            assert_eq!(iso.heap.get(slots[0]).unwrap().len(), 40);
            assert_eq!(iso.heap.elems(slots[1]).unwrap().len(), 1000);
            let packet = pack(&mut iso.heap, rec, kind, false, usize::MAX).unwrap();
            // A heap with room for the record and its string, not for the array
            let mut small = Heap::new(Some(400), true, &iso.module.types);
            let (packet, _) = unpack(&mut small, packet).unwrap().unwrap_err();
            assert_eq!(small.used(), 0);
            let (r2, _) = global_of(iso, "U.R2");
            iso.globals[r2] = unpack(&mut iso.heap, packet).unwrap().unwrap();
        });
        assert!(out.ends_with(" 1000 999\n"), "{out}");
        assert_eq!(status.leaks, vec![]);
    }

    // The contents that move are allocated already, so they are not counted against the room, only
    // in the packet's size; what the packet allocates is (its items and the slots of a record
    // here), and a packing refused for that moves nothing (`docs/spec/isolates.md` 3.3)
    #[test]
    fn moved_contents_need_no_room() {
        let (out, status) = run_between(MOVES_UNIT, MOVES_PROGRAM, |iso| {
            let (r, kind) = global_of(iso, "U.R");
            let rec = iso.globals[r];
            let slots = iso.heap.any_slots(rec).unwrap().1.to_vec();
            let own = MOVES_OWN;
            assert_eq!(
                pack(&mut iso.heap, rec, kind, true, own - 1).unwrap_err(),
                PackError::OutOfMemory
            );
            assert_eq!(iso.heap.get(slots[0]).unwrap().len(), 40);
            assert_eq!(iso.heap.elems(slots[1]).unwrap().len(), 1000);
            let packet = pack(&mut iso.heap, rec, kind, true, own).unwrap();
            // 40 characters and 1000 elements of a slot each
            assert_eq!(packet.size(), own + 40 + 8000);
            assert_eq!(iso.heap.elems(slots[1]).unwrap().len(), 0);
            let (r2, _) = global_of(iso, "U.R2");
            iso.globals[r2] = unpack(&mut iso.heap, packet).unwrap().unwrap();
            // Copied, the same value needs the room of its contents too
            let made = iso.globals[r2];
            assert_eq!(
                pack(&mut iso.heap, made, kind, false, own + 8039).unwrap_err(),
                PackError::OutOfMemory
            );
            pack(&mut iso.heap, made, kind, false, own + 8040).unwrap();
        });
        assert!(out.ends_with(" 1000 999\n"), "{out}");
        assert_eq!(status.leaks, vec![]);
    }

    const EXCEPTIONS_UNIT: &str = "unit U;
interface
uses System.SysUtils, Puy.Isolates;
type
  EParse = class(Exception)
  public
    Line: Integer;
    Where: string;
  end;
  {$WARN non-transferable-exception OFF}
  EHeld = class(Exception)
  public
    Held: TObject;
  end;
var
  A, B: Exception;
implementation
finalization
  WriteLn(B.ClassName, ': ', B.Message);
  if B is EParse then
    WriteLn(EParse(B).Line, ' ', EParse(B).Where);
  if B is EIsolateError then
    WriteLn(EIsolateError(B).OriginalClassName);
  if B.InnerException <> nil then
    WriteLn('inner ', B.InnerException.ClassName, ': ', B.InnerException.Message);
  WriteLn(B = A, ' ', B.InnerException = A.InnerException);
end.
";

    /// The program that leaves in `A` the exception `raised` raised from a routine, with an
    /// `EConvertError` as its `InnerException`.
    fn exception_program(raised: &str) -> String {
        format!(
            "program T;
uses System.SysUtils, U;

procedure Fail;
begin
  try
    StrToInt('x');
  except
    Exception.RaiseOuterException({raised});
  end;
end;

begin
  try
    Fail;
  except
    on E: Exception do
      A := E;
  end;
end.
"
        )
    }

    // An exception whose class can be passed is made again with the same class and every field,
    // without running a constructor; its stack trace ends with the isolate boundary
    #[test]
    fn a_transferable_exception_keeps_its_class() {
        let src = exception_program("CreateParse");
        let src = src.replace(
            "procedure Fail;",
            "function CreateParse: EParse;
begin
  Result := EParse.Create('bad header');
  Result.Line := 12;
  Result.Where := 'head';
end;

procedure Fail;",
        );
        let (out, status) = run_between(EXCEPTIONS_UNIT, &src, |iso| {
            copy_global(iso, "U.A", "U.B", false);
            let (b, _) = global_of(iso, "U.B");
            let (text, json) = report_of(iso, iso.globals[b]);
            assert_eq!(
                text,
                "error: uncaught exception EParse: bad header\n  \
                 at T.Fail (t.pas:16)\n  \
                 at T.<main> (t.pas:22)\n  \
                 --- isolate boundary ---\n  \
                 caused by: EConvertError: 'x' is not a valid integer\n    \
                 at T.Fail (t.pas:14)\n    \
                 at T.<main> (t.pas:22)\n    \
                 --- isolate boundary ---\n"
            );
            assert!(json.contains("{\"boundary\":\"isolate\"}"), "{json}");
        });
        assert_eq!(
            out,
            "EParse: bad header\n12 head\ninner EConvertError: 'x' is not a valid integer\nFALSE FALSE\n"
        );
        assert_eq!(status.leaks, vec![]);
    }

    // An exception whose class has a field that cannot be passed becomes `EIsolateError` with
    // the class name, the message, the stack trace and the converted `InnerException`; the
    // report shows the original class name in its properties
    #[test]
    fn a_non_transferable_exception_becomes_isolate_error() {
        let src = exception_program("EHeld.Create('held')");
        let (out, status) = run_between(EXCEPTIONS_UNIT, &src, |iso| {
            copy_global(iso, "U.A", "U.B", false);
            let (b, _) = global_of(iso, "U.B");
            let (text, json) = report_of(iso, iso.globals[b]);
            assert!(
                text.starts_with(
                    "error: uncaught exception EIsolateError: held\n  \
                     at T.Fail (t.pas:9)\n  \
                     at T.<main> (t.pas:15)\n  \
                     --- isolate boundary ---\n"
                ),
                "{text}"
            );
            assert!(
                json.contains("\"properties\":{\"OriginalClassName\":\"EHeld\"}"),
                "{json}"
            );
        });
        assert_eq!(
            out,
            "EIsolateError: held\nEHeld\ninner EConvertError: 'x' is not a valid integer\nFALSE FALSE\n"
        );
        assert_eq!(status.leaks, vec![]);
    }

    // Loading Puy.Isolates is enough to make an EIsolateError when copying a non-transferable
    // exception, even if the Pascal source never refers to EIsolateError.
    #[test]
    fn copying_an_exception_keeps_eisolateerror_without_a_pascal_reference() {
        let unit = "unit U;
interface
uses Puy.Isolates;
type
  EHeld = class(Exception)
  public
    Held: TObject;
  end;
var
  A, B: Exception;
implementation
finalization
  WriteLn(B.ClassName, ': ', B.Message);
end.
";
        let src = exception_program("EHeld.Create('held')");
        let (out, status) = run_between(unit, &src, |iso| {
            copy_global(iso, "U.A", "U.B", false);
            let (b, _) = global_of(iso, "U.B");
            assert_eq!(
                original_class_name(&iso.heap, iso.globals[b]).unwrap(),
                Some("EHeld".to_string())
            );
        });
        assert_eq!(out, "EIsolateError: held\n");
        assert_eq!(status.leaks, vec![]);
    }

    // The exceptions in `Suppressed` come along, converted by the same rule, each with the
    // isolate boundary at the end of its stack trace
    #[test]
    fn suppressed_exceptions_come_along() {
        let src = "program T;
uses System.SysUtils, U;

procedure Fail;
begin
  try
    raise EHeld.Create('first');
  finally
    raise EConvertError.Create('second');
  end;
end;

begin
  try
    Fail;
  except
    on E: Exception do
      A := E;
  end;
end.
";
        let (out, status) = run_between(EXCEPTIONS_UNIT, src, |iso| {
            copy_global(iso, "U.A", "U.B", false);
            let (b, _) = global_of(iso, "U.B");
            let (text, _) = report_of(iso, iso.globals[b]);
            assert_eq!(
                text,
                "error: uncaught exception EConvertError: second\n  \
                 at T.Fail (t.pas:9)\n  \
                 at T.<main> (t.pas:15)\n  \
                 --- isolate boundary ---\n  \
                 suppressed: EIsolateError: first\n    \
                 at T.Fail (t.pas:7)\n    \
                 at T.<main> (t.pas:15)\n    \
                 --- isolate boundary ---\n"
            );
        });
        assert_eq!(out, "EConvertError: second\nFALSE TRUE\n");
        assert_eq!(status.leaks, vec![]);
    }

    // A packet holds nothing of the heap: it can go to another thread
    #[test]
    fn a_packet_can_go_to_another_thread() {
        fn sendable<T: Send>() {}
        sendable::<Packet>();
    }

    // A `TShared<T>` in a value is packed as its frozen value's root, counted and not copied, so
    // the copy reads the same frozen value; a string borrowed from a frozen value is packed as a
    // string of its own (`docs/spec/isolates.md` 3.4)
    #[test]
    fn frozen_values_are_counted_and_borrowed_strings_copied() {
        let unit = "unit U;
interface
uses Puy.Isolates;
type
  TLine = record
    Name: string;
    Nums: TArray<Integer>;
  end;
  TBox = record
    S: TShared<TLine>;
    Name: string;
  end;
var
  A, B: TBox;
implementation
finalization
  WriteLn(B.S.Value.Name, ' ', B.Name, ' ', B.S.Value.Nums[1]);
end.
";
        let src = "program T;
uses System.SysUtils, Puy.Isolates, U;
function Line: TLine;
begin
  Result := Default(TLine);
  Result.Name := 'line ' + IntToStr(1);
  Result.Nums := [4, 5];
end;
begin
  A.S := TShared<TLine>.Create(Line);
  A.Name := A.S.Value.Name;
end.
";
        let mut counts = Vec::new();
        let mut borrowed = Vec::new();
        let (out, status) = run_between(unit, src, |iso| {
            let packet = copy_global(iso, "U.A", "U.B", false);
            for item in packet.items() {
                match item {
                    Item::Frozen(f) => counts.push(Arc::strong_count(f)),
                    Item::Str(s) => borrowed.push(s.is_borrowed()),
                    _ => {}
                }
            }
        });
        assert_eq!(out, "line 1 line 1 5\n");
        // The blocks of `A.S` and `B.S`, the string `A.Name` borrowed from it, and the packet
        assert_eq!(counts, vec![4]);
        assert_eq!(borrowed, vec![false]);
        assert_eq!(status.leaks, vec![]);
    }
}
