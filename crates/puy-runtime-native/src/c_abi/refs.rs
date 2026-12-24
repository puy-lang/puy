//! The references a library has to instances and callable values (`docs/spec/c-abi.md` 5.1): the
//! numbers it knows them by, and the instances of its own classes.

use std::any::Any;
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

use puy_core::ext::{CallCtx, ForeignInstance, PasRef, Value};

use super::call::{Release, State};

/// The references of a library in one isolate. A number is the place in the table and how often it
/// was used before, so that one let go of is not taken for the next in its place.
#[derive(Default)]
pub(super) struct Table {
    entries: Vec<Entry>,
    free: Vec<u32>,
}

struct Entry {
    generation: u32,
    held: Option<Held>,
}

struct Held {
    reference: Rc<PasRef>,
    whose: Whose,
}

/// Why a library has a reference.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Whose {
    /// It is an argument of a function running.
    Argument,
    /// It is in a result the library read.
    Result,
    /// The library keeps it (`retain`).
    Library,
}

fn number(index: usize, generation: u32) -> u64 {
    (u64::from(generation) << 32) | (index as u64 + 1)
}

impl Table {
    fn entry(&mut self, r: u64) -> Option<(usize, &mut Entry)> {
        let index = (r as u32).checked_sub(1)? as usize;
        let e = self.entries.get_mut(index)?;
        (e.held.is_some() && u64::from(e.generation) == r >> 32).then_some((index, e))
    }

    fn add(&mut self, reference: Rc<PasRef>, whose: Whose) -> u64 {
        let held = Some(Held { reference, whose });
        if let Some(index) = self.free.pop() {
            let e = &mut self.entries[index as usize];
            e.held = held;
            return number(index as usize, e.generation);
        }
        self.entries.push(Entry {
            generation: 0,
            held,
        });
        number(self.entries.len() - 1, 0)
    }

    fn remove(&mut self, r: u64) -> Option<Held> {
        let (index, e) = self.entry(r)?;
        let held = e.held.take();
        e.generation = e.generation.wrapping_add(1);
        self.free.push(index as u32);
        held
    }

    /// How many arguments of functions running are the value `raw`.
    fn arguments(&self, raw: i64) -> u32 {
        let is = |h: &Held| h.whose == Whose::Argument && h.reference.raw().0 == raw;
        let found = self.entries.iter().filter_map(|e| e.held.as_ref());
        found.filter(|h| is(h)).count() as u32
    }
}

/// The references of the library in the isolate of a state.
pub(super) struct Refs<'a>(&'a State);

impl<'a> Refs<'a> {
    pub(super) fn new(state: &'a State) -> Refs<'a> {
        Refs(state)
    }

    fn table(&self) -> &'a RefCell<Table> {
        &self.0.refs
    }

    pub(super) fn add(&self, reference: Rc<PasRef>, whose: Whose) -> u64 {
        self.table().borrow_mut().add(reference, whose)
    }

    /// Takes out a reference `add` gave a number.
    pub(super) fn remove(&self, r: u64) {
        let held = self.table().borrow_mut().remove(r);
        debug_assert!(held.is_some(), "a number `add` gave is taken out once");
    }

    /// The value the library knows as `r`.
    pub(super) fn get(&self, r: u64) -> Option<Rc<PasRef>> {
        let mut table = self.table().borrow_mut();
        let held = table.entry(r)?.1.held.as_ref();
        held.map(|h| Rc::clone(&h.reference))
    }

    /// `retain`: a number of its own for another reference to the value.
    pub(super) fn retain(&self, ctx: &mut CallCtx<'_>, r: u64) -> Option<u64> {
        let kept = ctx.foreign().retain(&*self.get(r)?).ok()?;
        Some(self.add(Rc::new(kept), Whose::Library))
    }

    /// `release`: only of what `retain` gave.
    pub(super) fn release(&self, r: u64) -> Option<()> {
        let held = {
            let mut table = self.table().borrow_mut();
            let (_, e) = table.entry(r)?;
            e.held.as_ref().filter(|h| h.whose == Whose::Library)?;
            table.remove(r)
        };
        // The VM lets go of the value when it next can
        drop(held);
        Some(())
    }

    /// `ref_count`: without what the runtime counts for the arguments of the functions running.
    pub(super) fn count(&self, ctx: &mut CallCtx<'_>, r: u64) -> Option<u32> {
        let r = self.get(r)?;
        let count = ctx.reference_count(&r);
        let raw = r.raw().0;
        let arguments: u32 = ctx
            .foreign()
            .states()
            .iter()
            .map(|s| {
                let s = Rc::clone(s) as Rc<dyn Any>;
                let s = s.downcast::<State>();
                s.map_or(0, |s| s.refs.borrow().arguments(raw))
            })
            .sum();
        Some(count.saturating_sub(arguments))
    }

    /// The value a library gives as the reference `r`, counted for whom it is given to.
    pub(super) fn value(&self, r: u64) -> Result<Value, String> {
        let given = self.get(r).and_then(|r| {
            let kept = self.0.with_ctx(|ctx| ctx.foreign().retain(&r));
            kept?.ok()
        });
        given
            .map(Value::Ref)
            .ok_or_else(|| "a reference it does not have".to_string())
    }

    /// The isolate ends: what the library still keeps stays counted, as the leak it is.
    pub(super) fn leak(&self) {
        for e in std::mem::take(&mut *self.table().borrow_mut()).entries {
            if let Some(h) = e.held {
                std::mem::forget(h.reference);
            }
        }
    }
}

/// What an instance of a class of a library holds ([`ForeignInstance::value`]).
pub(super) struct Instance {
    pub(super) state: Rc<State>,
    pub(super) object: *mut c_void,
    pub(super) release: Release,
    pub(super) no_reentry: bool,
}

impl Instance {
    /// What `value`, which an instance holds, is if the library numbered `library` made it.
    pub(super) fn of(value: &dyn Any, library: usize) -> Option<&Instance> {
        let i = value.downcast_ref::<ForeignInstance>()?;
        let of_library = i.class.library == library;
        i.value.downcast_ref().filter(|_| of_library)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // Dropped where the heap frees a block: released once the isolate can be reached
        if let Some(release) = self.release {
            let object = self.object;
            self.state.later(move |isolate| {
                // SAFETY: the function of the registration table, called once for the pointer
                unsafe { release(isolate, object) };
            });
        }
    }
}
