//! Calling the functions of a shared library and polling their waits (`docs/spec/c-abi.md`
//! chapters 4 and 6), and the state of a library in an isolate (3.3).

use std::any::Any;
use std::cell::{Cell, RefCell, UnsafeCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

use puy_core::ext::{
    ArgView, CallCtx, ForeignCall, ForeignClass, ForeignInstance, ForeignOutcome, ForeignState,
    ForeignWait, PasError, PasRef, ReleaseQueue, Value,
};
use puy_ext_abi::*;

use super::refs::{Instance, Refs, Table, Whose};
use super::values::{self, Failure, Shown};

/// A library that was loaded, until the process ends.
pub(super) struct Library {
    /// Its number among those loaded, which keys its states.
    pub(super) number: usize,
    pub(super) start: Option<unsafe extern "C" fn(*mut PuyIsolate) -> *mut c_void>,
    pub(super) end: Option<unsafe extern "C" fn(*mut PuyIsolate)>,
    /// The classes of each of its units, once its registration table was checked.
    pub(super) classes: OnceLock<Vec<Vec<LibraryClass>>>,
}

/// A class of a library.
#[derive(Debug, Clone, Copy)]
pub(super) struct LibraryClass {
    pub(super) release: Release,
    pub(super) no_reentry: bool,
}

/// The function that frees the pointer of an instance.
pub(super) type Release = Option<unsafe extern "C" fn(*mut PuyIsolate, *mut c_void)>;

impl Library {
    /// The class numbered `class` (`PUY_CLASS`).
    fn class(&self, class: u64) -> Option<LibraryClass> {
        let unit = self.classes.get()?.get((class >> 32) as usize)?;
        unit.get(class as u32 as usize).copied()
    }
}

/// What a library has in one isolate. The library sees its first field, and gives its address
/// back to the runtime's functions. The isolate keeps it until it ends.
#[repr(C)]
pub(super) struct State {
    isolate: UnsafeCell<PuyIsolate>,
    library: &'static Library,
    /// The context of the function of the library running, for the functions of `core` it calls.
    ctx: Cell<Option<NonNull<CallCtx<'static>>>>,
    /// Whether the function running may call back into Pascal.
    may_call: Cell<bool>,
    /// The fatal error of a `call` of the function running, which ends the isolate.
    fatal: RefCell<Option<String>>,
    /// What was replaced or refused: dropped once the function running came back, since the
    /// functions of `core` do not call the extension.
    unused: RefCell<Vec<Unused>>,
    /// The references the library has (`refs.rs`).
    pub(super) refs: RefCell<Table>,
    /// The instances that are arguments of the functions running, of the classes no other call may
    /// have meanwhile (`PUY_NO_REENTRY`): their handles, as two may have the same pointer.
    active: RefCell<Vec<i64>>,
    /// Where what is dropped without the isolate waits for it.
    queue: Rc<ReleaseQueue>,
    /// `isolate_end` runs: no function comes back after it, so what is not used is dropped at once.
    ending: Cell<bool>,
}

/// What an extension gave the runtime and the runtime did not use.
enum Unused {
    Wait(PuyWait),
    Object(Release, *mut c_void),
}

impl Unused {
    /// # Safety
    ///
    /// It was given to the runtime, and is dropped here once.
    unsafe fn drop(self, isolate: *mut PuyIsolate) {
        // SAFETY: the caller's promise
        unsafe {
            match self {
                Unused::Wait(w) => drop_wait(&w, isolate),
                Unused::Object(Some(release), object) => release(isolate, object),
                Unused::Object(None, _) => {}
            }
        }
    }
}

impl State {
    /// The state of `library` in the isolate of `ctx`, started at its first call.
    fn of(library: &'static Library, ctx: &mut CallCtx<'_>) -> Rc<State> {
        if let Some(s) = ctx.foreign().states().get(library.number) {
            return (Rc::clone(s) as Rc<dyn Any>)
                .downcast()
                .expect("the numbers of the libraries key only their states");
        }
        let state = Rc::new(State {
            isolate: UnsafeCell::new(PuyIsolate {
                size: size_of::<PuyIsolate>() as u32,
                reserved: 0,
                data: std::ptr::null_mut(),
            }),
            library,
            ctx: Cell::new(None),
            may_call: Cell::new(false),
            fatal: RefCell::default(),
            unused: RefCell::default(),
            refs: RefCell::default(),
            active: RefCell::default(),
            queue: ctx.foreign().queue(),
            ending: Cell::new(false),
        });
        if let Some(start) = library.start {
            // SAFETY: the function of the registration table, called as the ABI says
            let data = state.scope(ctx, |ctx| {
                state.enter(ctx, false, |isolate| unsafe { start(isolate) })
            });
            // SAFETY: nothing reads the isolate now
            unsafe { (*state.isolate.get()).data = data };
        }
        ctx.foreign()
            .states()
            .insert(library.number, Rc::clone(&state) as Rc<dyn ForeignState>);
        state
    }

    /// The state behind the pointer the library was given.
    ///
    /// # Safety
    ///
    /// `isolate` is that pointer, and `isolate_end` has not returned.
    pub(super) unsafe fn from_ptr<'a>(isolate: *mut PuyIsolate) -> &'a State {
        // SAFETY: made of a pointer to the whole state (`isolate_ptr`)
        unsafe { &*isolate.cast::<State>() }
    }

    /// Runs `f`, which has to do with one call of the library, then drops what it did not use. What
    /// a function that called back does not use waits until that function is done.
    fn scope<R>(
        self: &Rc<State>,
        ctx: &mut CallCtx<'_>,
        f: impl FnOnce(&mut CallCtx<'_>) -> R,
    ) -> R {
        let outside = self.unused.take();
        let r = f(ctx);
        if !self.unused.borrow().is_empty() {
            self.drop_unused(ctx);
        }
        self.unused.replace(outside);
        r
    }

    #[inline(never)]
    fn drop_unused(self: &Rc<State>, ctx: &mut CallCtx<'_>) {
        while !self.unused.borrow().is_empty() {
            for u in self.unused.take() {
                // SAFETY: the unused is dropped here, once
                self.enter(ctx, false, |isolate| unsafe { u.drop(isolate) });
            }
        }
    }

    /// Runs `f`, which calls the library, with `ctx` there for the functions of `core`. `may_call`:
    /// it may call back into Pascal.
    fn enter<R>(
        self: &Rc<State>,
        ctx: &mut CallCtx<'_>,
        may_call: bool,
        f: impl FnOnce(*mut PuyIsolate) -> R,
    ) -> R {
        let outer = self.ctx.replace(Some(NonNull::from(ctx).cast()));
        let could_call = self.may_call.replace(may_call);
        let r = f(self.isolate_ptr());
        self.may_call.set(could_call);
        self.ctx.set(outer);
        r
    }

    /// The pointer the library knows the isolate by.
    fn isolate_ptr(self: &Rc<State>) -> *mut PuyIsolate {
        Rc::as_ptr(self).cast_mut().cast()
    }

    /// Runs `f`, which calls the library, once the isolate can be reached.
    pub(super) fn later(self: &Rc<State>, f: impl FnOnce(*mut PuyIsolate) + 'static) {
        if self.ending.get() {
            // Everything was let go of before `isolate_end`; no function is called after it
            return;
        }
        let state = Rc::clone(self);
        self.queue.push_foreign(Box::new(move |ctx| {
            state.scope(ctx, |ctx| state.enter(ctx, false, f));
        }));
    }

    pub(super) fn may_call(&self) -> bool {
        self.may_call.get()
    }

    /// The function running ends the isolate with the fatal error `e`, whatever it returns.
    pub(super) fn end_with(&self, e: &PasError) {
        if let PasError::Fatal { message } = e {
            self.fatal.borrow_mut().get_or_insert(message.clone());
        }
    }

    /// Runs `f` with the context of the function running, or `None` where there is none (inside
    /// `f` itself).
    pub(super) fn with_ctx<R>(&self, f: impl FnOnce(&mut CallCtx<'_>) -> R) -> Option<R> {
        // Taken meanwhile, so that there is one reference to it at a time
        let ctx = self.ctx.take()?;
        // SAFETY: set by `enter`, whose borrow of the context lasts until the library returns,
        // and which does not use it meanwhile
        let r = f(unsafe { ctx.cast::<CallCtx<'_>>().as_mut() });
        self.ctx.set(Some(ctx));
        Some(r)
    }

    /// `u` is not used: it is dropped later.
    fn unused(&self, u: Unused) {
        if self.ending.get() {
            let isolate = std::ptr::from_ref(self).cast_mut().cast();
            // SAFETY: it was given to the runtime, and is dropped here once
            unsafe { u.drop(isolate) };
        } else {
            self.unused.borrow_mut().push(u);
        }
    }
}

impl ForeignState for State {
    fn end(self: Rc<Self>, ctx: &mut CallCtx<'_>) {
        self.ending.set(true);
        if let Some(end) = self.library.end {
            // SAFETY: the function of the registration table, called once, after every other one
            self.enter(ctx, false, |isolate| unsafe { end(isolate) });
        }
        Refs::new(&self).leak();
    }
}

/// # Safety
///
/// `w` was put in a result, and was not dropped yet.
unsafe fn drop_wait(w: &PuyWait, isolate: *mut PuyIsolate) {
    if let Some(drop) = w.drop {
        // SAFETY: the caller's promise
        unsafe { drop(isolate, w.state) };
    }
}

/// What a result holds.
pub(super) enum Held {
    Empty,
    Value(Value),
    /// An instance or a callable value.
    Reference(Rc<PasRef>),
    /// A new instance of a class of the library.
    New(ForeignClass, LibraryClass, *mut c_void),
    /// A buffer the extension fills in: `PUY_ASCII`, `PUY_UTF8` or `PUY_BYTES`.
    Bytes(u32, Vec<u8>),
    /// A buffer of `PUY_UTF16`.
    Units(Vec<u16>),
    Error(Failure),
    Wait(PuyWait),
    /// What was put is wrong, whatever the function returns.
    Bad(String),
}

impl Held {
    pub(super) fn of(v: Value) -> Held {
        match v {
            Value::Ref(r) => Held::Reference(Rc::new(r)),
            v => Held::Value(v),
        }
    }
}

/// The `PuyResult` of the ABI.
pub(super) struct ResultSlot {
    state: NonNull<State>,
    /// Whether a wait may be put in it: not in that of a `poll`.
    takes_wait: bool,
    held: Held,
    /// What `result_read` gave, until the result changes.
    read: Option<Box<Read>>,
}

/// What `result_read` shows of a result.
struct Read {
    outcome: PuyOutcome,
    error: PuyError,
    /// What the value points at besides what the result holds.
    _shown: Shown,
    /// The number the library knows the reference by, until the result changes.
    reference: Option<u64>,
}

impl ResultSlot {
    pub(super) fn new(state: &State, takes_wait: bool) -> ResultSlot {
        ResultSlot {
            state: NonNull::from(state),
            takes_wait,
            held: Held::Empty,
            read: None,
        }
    }

    pub(super) fn state(&self) -> &State {
        // SAFETY: the state outlives the results of its isolate (`docs/spec/c-abi.md` 4.3)
        unsafe { self.state.as_ref() }
    }

    /// Takes out what the result holds, which the library does not see any more.
    fn take(&mut self) -> Held {
        if let Some(r) = self.read.take().and_then(|r| r.reference) {
            Refs::new(self.state()).remove(r);
        }
        std::mem::replace(&mut self.held, Held::Empty)
    }

    /// Replaces what the result holds.
    #[inline]
    pub(super) fn put(&mut self, held: Held) -> &mut Held {
        if self.holds() {
            self.clear();
        }
        self.held = held;
        &mut self.held
    }

    /// Whether there is anything to let go of: most results are put once, and read by nobody.
    #[inline]
    fn holds(&self) -> bool {
        self.read.is_some() || !matches!(self.held, Held::Empty)
    }

    /// Lets go of what the result holds.
    #[inline(never)]
    fn clear(&mut self) {
        match self.take() {
            Held::Wait(w) => self.state().unused(Unused::Wait(w)),
            Held::New(_, class, object) => {
                self.state().unused(Unused::Object(class.release, object))
            }
            _ => {}
        }
    }

    /// Puts the `PUY_NEW_OBJECT` `v`, whose pointer is the runtime's from here on.
    pub(super) fn put_new_object(&mut self, v: &PuyValue) {
        let library = self.state().library;
        // SAFETY: the field of the kind
        let object = unsafe { v.u.object };
        let held = match library.class(v.aux) {
            // Nobody knows how to free it
            None => Held::Bad(format!(
                "a new object of the class {:#x}, which it does not register",
                v.aux
            )),
            Some(class) if v.flags != 0 => {
                let bad = format!("a value with the unknown flags {:#x}", v.flags);
                self.state().unused(Unused::Object(class.release, object));
                Held::Bad(bad)
            }
            Some(class) => {
                let of = ForeignClass {
                    library: library.number,
                    class: v.aux,
                };
                Held::New(of, class, object)
            }
        };
        self.put(held);
    }

    pub(super) fn put_wait(&mut self, w: PuyWait) {
        let wrong = if !self.takes_wait {
            "a wait in the result of `poll`"
        } else if w.poll.is_none() {
            "a wait without `poll`"
        } else if w.drop.is_none() {
            "a wait without `drop`"
        } else if w.reserved != 0 {
            "a wait whose reserved field is not 0"
        } else {
            self.put(Held::Wait(w));
            return;
        };
        self.state().unused(Unused::Wait(w));
        self.put(Held::Bad(wrong.to_string()));
    }

    /// Puts a failure of the runtime, and returns the status that goes with it.
    pub(super) fn put_failure(&mut self, e: PasError) -> PuyStatus {
        let (status, failure) = match e {
            PasError::Raise {
                class,
                message,
                extra,
            } => (
                PUY_RAISE,
                Failure {
                    class: class.into_owned(),
                    message,
                    extra,
                },
            ),
            PasError::Fatal { message } => (
                PUY_FATAL,
                Failure {
                    class: String::new(),
                    message,
                    extra: puy_core::ext::ErrorExtra::None,
                },
            ),
            PasError::Pascal(r) => {
                self.put(Held::Reference(Rc::new(r)));
                return PUY_RERAISE;
            }
            PasError::Halt => {
                self.put(Held::Empty);
                return PUY_HALT;
            }
        };
        self.put(Held::Error(failure));
        status
    }

    /// What the result holds, as the ABI shows it.
    pub(super) fn read(&mut self) -> *const PuyOutcome {
        if self.read.is_none() {
            self.read = Some(self.show());
        }
        let read = self.read.as_ref().expect("made above");
        &raw const read.outcome
    }

    fn show(&self) -> Box<Read> {
        let mut shown = Shown::default();
        let mut reference = None;
        let value = match &self.held {
            Held::Value(v) => shown.value(v),
            Held::Reference(r) => {
                let state = self.state();
                let value = state.with_ctx(|ctx| ctx.foreign().instance_value(r));
                let number = Refs::new(state).add(Rc::clone(r), Whose::Result);
                reference = Some(number);
                values::reference(number, value.flatten().as_deref(), state.library.number)
            }
            Held::Bytes(kind, b) => values::bytes(*kind, b),
            Held::Units(u) => values::units(u),
            Held::Empty | Held::Error(_) | Held::Wait(_) | Held::New(..) | Held::Bad(_) => {
                values::empty(PUY_NOTHING)
            }
        };
        let error = match &self.held {
            Held::Error(e) => e.shown(),
            _ => Failure {
                class: String::new(),
                message: String::new(),
                extra: puy_core::ext::ErrorExtra::None,
            }
            .shown(),
        };
        let mut read = Box::new(Read {
            outcome: PuyOutcome {
                size: size_of::<PuyOutcome>() as u32,
                reserved: 0,
                value,
                error: std::ptr::null(),
            },
            error,
            _shown: shown,
            reference,
        });
        if matches!(self.held, Held::Error(_)) {
            read.outcome.error = &raw const read.error;
        }
        read
    }

    /// How a function that returned `status` ended: `None` when it waits, for the caller to take
    /// the wait.
    fn end(
        &mut self,
        state: &Rc<State>,
        status: PuyStatus,
        has_result: bool,
    ) -> Option<Result<Value, PasError>> {
        if status == PUY_OK
            && has_result
            && self.read.is_none()
            && let Held::Value(v @ (Value::Int(_) | Value::Float(_))) = &mut self.held
        {
            // The most common results, with nothing to check here
            let v = std::mem::replace(v, Value::Nothing);
            self.held = Held::Empty;
            return Some(Ok(v));
        }
        if let Held::Bad(what) = &self.held {
            return Some(Err(fatal(format!("the extension gave {what}"))));
        }
        let held = match status {
            PUY_PENDING => return None,
            PUY_HALT => return Some(Err(PasError::Halt)),
            PUY_OK | PUY_RAISE | PUY_FATAL | PUY_RERAISE => self.take(),
            PUY_REFUSED => {
                return Some(Err(fatal(
                    "the extension returned `PUY_REFUSED`, which is not for an extension to return"
                        .to_string(),
                )));
            }
            status => {
                return Some(Err(fatal(format!(
                    "the extension returned the unknown status {status}"
                ))));
            }
        };
        let without = |status: &str, what: &str| {
            Err(fatal(format!(
                "the extension returned `{status}` without {what} in the result"
            )))
        };
        Some(match (status, held) {
            (PUY_RAISE, Held::Error(e)) => Err(PasError::Raise {
                class: e.class.into(),
                message: e.message,
                extra: e.extra,
            }),
            (PUY_FATAL, Held::Error(e)) => Err(fatal(e.message)),
            (PUY_RERAISE, Held::Reference(r)) => Err(PasError::Pascal(only(r))),
            (PUY_RERAISE, held) => {
                self.put(held);
                without("PUY_RERAISE", "an exception object")
            }
            (PUY_RAISE, held) => {
                self.put(held);
                without("PUY_RAISE", "an error")
            }
            (PUY_FATAL, held) => {
                self.put(held);
                without("PUY_FATAL", "an error")
            }
            (_, held) => {
                let value = match held {
                    Held::Empty => Ok(Value::Nothing),
                    Held::Value(v) => Ok(v),
                    Held::Reference(r) => Ok(Value::Ref(only(r))),
                    Held::New(class, of, object) => Ok(Value::Object(Rc::new(ForeignInstance {
                        class,
                        value: Box::new(Instance {
                            state: Rc::clone(state),
                            object,
                            release: of.release,
                            no_reentry: of.no_reentry,
                        }),
                    }))),
                    Held::Bytes(kind, b) => values::bytes_value(kind, b)
                        .map_err(|what| fatal(format!("the extension gave {what}"))),
                    Held::Units(u) => Ok(Value::PasString(puy_core::ext::PasString::from_utf16(u))),
                    // A procedure may go on after a failure of the runtime that is in its result
                    Held::Error(_) if !has_result => Ok(Value::Nothing),
                    held @ (Held::Error(_) | Held::Wait(_) | Held::Bad(_)) => {
                        self.put(held);
                        return Some(without("PUY_OK", "a value"));
                    }
                };
                match value {
                    Ok(Value::Nothing) if has_result => without("PUY_OK", "a value"),
                    Ok(v) if !has_result && !matches!(v, Value::Nothing) => Err(fatal(
                        "the extension gave a value for a procedure".to_string(),
                    )),
                    value => value,
                }
            }
        })
    }
}

impl Drop for ResultSlot {
    #[inline]
    fn drop(&mut self) {
        if self.holds() {
            self.clear();
        }
    }
}

/// The reference of a result that was taken out: nothing else has it.
fn only(r: Rc<PasRef>) -> PasRef {
    Rc::into_inner(r).expect("the library does not see the result any more")
}

/// The fatal error of an extension: the VM adds the name of the function.
fn fatal(message: String) -> PasError {
    PasError::Fatal { message }
}

/// A function of a library.
pub(super) struct Function {
    pub(super) library: &'static Library,
    pub(super) call: PuyFunction,
    pub(super) suspends: bool,
    pub(super) calls_back: bool,
}

/// The references a call has as arguments, until its function returned.
struct Arguments<'a> {
    state: &'a State,
    numbers: Vec<u64>,
    /// What the instances of the library hold: alive until then, whatever a callback lets go of.
    values: Vec<Rc<dyn Any>>,
    /// How many of `State::active` are of the calls outside this one.
    outside: usize,
}

impl Arguments<'_> {
    /// Argument `i`, an instance or a callable value.
    fn take(&mut self, ctx: &mut CallCtx<'_>, i: usize) -> Result<PuyValue, PasError> {
        let Some(arg) = ctx.foreign().arg_reference(i)? else {
            return Ok(values::empty(PUY_NIL));
        };
        let library = self.state.library.number;
        let instance = arg.value.as_deref().and_then(|v| Instance::of(v, library));
        if instance.is_some_and(|i| i.no_reentry) {
            let handle = arg.reference.raw().0;
            let mut active = self.state.active.borrow_mut();
            if active[..self.outside].contains(&handle) {
                return Err(PasError::invalid_operation(puy_core::ext::REENTERED));
            }
            active.push(handle);
        }
        let number = Refs::new(self.state).add(Rc::new(arg.reference), Whose::Argument);
        self.numbers.push(number);
        let shown = values::reference(number, arg.value.as_deref(), library);
        self.values.extend(arg.value);
        Ok(shown)
    }
}

impl Drop for Arguments<'_> {
    fn drop(&mut self) {
        for r in &self.numbers {
            Refs::new(self.state).remove(*r);
        }
        self.state.active.borrow_mut().truncate(self.outside);
    }
}

/// The arguments kept on the stack; a function with more has them in a `Vec`.
const FEW_ARGS: usize = 8;

impl ForeignCall for Function {
    fn call(&self, ctx: &mut CallCtx<'_>) -> Result<ForeignOutcome, PasError> {
        let state = State::of(self.library, ctx);
        state.scope(ctx, |ctx| self.run(&state, ctx))
    }
}

impl Function {
    fn run(&self, state: &Rc<State>, ctx: &mut CallCtx<'_>) -> Result<ForeignOutcome, PasError> {
        let count = ctx.arg_count();
        let mut few = [values::empty(PUY_NOTHING); FEW_ARGS];
        let mut many;
        let args = if count <= FEW_ARGS {
            &mut few[..count]
        } else {
            many = vec![values::empty(PUY_NOTHING); count];
            &mut many[..]
        };
        let mut shown = Shown::default();
        let mut references = Arguments {
            state,
            numbers: Vec::new(),
            values: Vec::new(),
            outside: state.active.borrow().len(),
        };
        for (i, a) in args.iter_mut().enumerate() {
            let view = ctx.arg_view(i)?;
            *a = match (view, self.calls_back) {
                (ArgView::Reference, _) => references.take(ctx, i)?,
                // The heap of the VM may change under it
                (view, true) => shown.copied(view),
                (view, false) => shown.argument(view),
            };
        }
        let mut slot = ResultSlot::new(state, true);
        // SAFETY: the function of the registration table, called as the ABI says. The arguments
        // point at `shown`, at `references` and, when the function does not call back, at the VM's
        // values, which nothing changes before it returns: the other functions of `core` do not
        // touch the blocks of the heap
        let status = state.enter(ctx, self.calls_back, |isolate| unsafe {
            (self.call)(
                isolate,
                args.as_ptr(),
                count as u32,
                (&raw mut slot).cast::<PuyResult>(),
            )
        });
        drop(references);
        if let Some(message) = state.fatal.take() {
            return Err(PasError::Fatal { message });
        }
        let has_result = ctx.has_result();
        match slot.end(state, status, has_result) {
            Some(r) => r.map(ForeignOutcome::Done),
            None if !self.suspends => Err(fatal(
                "the extension returned `PUY_PENDING` from a function without `PUY_SUSPENDS`"
                    .to_string(),
            )),
            None => match slot.take() {
                Held::Wait(wait) => Ok(ForeignOutcome::Waits(Box::new(Wait {
                    poll: wait.poll.expect("checked when it was put"),
                    wait,
                    state: Rc::clone(state),
                    has_result,
                }))),
                held => {
                    slot.put(held);
                    Err(fatal(
                        "the extension returned `PUY_PENDING` without a wait in the result"
                            .to_string(),
                    ))
                }
            },
        }
    }
}

/// The wait of a function that suspends.
struct Wait {
    wait: PuyWait,
    poll: unsafe extern "C" fn(
        *mut PuyIsolate,
        *mut c_void,
        *const PuyWaker,
        *mut PuyResult,
    ) -> PuyStatus,
    state: Rc<State>,
    has_result: bool,
}

impl ForeignWait for Wait {
    fn poll(
        &mut self,
        ctx: &mut CallCtx<'_>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<Value, PasError>> {
        let waker = PuyWaker {
            data: std::ptr::from_ref(cx.waker()).cast_mut().cast(),
            functions: &WAKER_FUNCTIONS,
        };
        let state = &self.state;
        let end = state.scope(ctx, |ctx| {
            let mut slot = ResultSlot::new(state, false);
            // SAFETY: the wait's function, called on the isolate's thread before `drop`; the waker
            // and the result are there until it returns
            let status = state.enter(ctx, false, |isolate| unsafe {
                (self.poll)(
                    isolate,
                    self.wait.state,
                    &raw const waker,
                    (&raw mut slot).cast::<PuyResult>(),
                )
            });
            slot.end(state, status, self.has_result)
        });
        end.map_or(Poll::Pending, Poll::Ready)
    }

    fn abandoned(&mut self, ctx: &mut CallCtx<'_>) {
        if let Some(abandoned) = self.wait.abandoned {
            let state = &self.state;
            // SAFETY: the wait's function, called on the isolate's thread before `drop`
            state.scope(ctx, |ctx| {
                state.enter(ctx, false, |isolate| unsafe {
                    abandoned(isolate, self.wait.state)
                });
            });
        }
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        // Dropped anywhere: the extension is told once the isolate can be reached
        let wait = self.wait;
        self.state.later(move |isolate| {
            // SAFETY: the wait is dropped here, once
            unsafe { drop_wait(&wait, isolate) };
        });
    }
}

/// The functions of the wakers the runtime gives, whose data is a `Waker`: the one passed to
/// `poll` is the caller's, a copy is in a box of its own.
static WAKER_FUNCTIONS: PuyWakerFunctions = PuyWakerFunctions {
    size: size_of::<PuyWakerFunctions>() as u32,
    reserved: 0,
    clone: Some(waker_clone),
    wake: Some(waker_wake),
    drop: Some(waker_drop),
};

unsafe extern "C" fn waker_clone(data: *mut c_void) -> *mut c_void {
    // SAFETY: the data of a waker of the runtime, valid by the ABI
    let waker = unsafe { &*data.cast::<Waker>() };
    Box::into_raw(Box::new(waker.clone())).cast()
}

unsafe extern "C" fn waker_wake(data: *mut c_void) {
    // SAFETY: as in `waker_clone`
    unsafe { &*data.cast::<Waker>() }.wake_by_ref();
}

unsafe extern "C" fn waker_drop(data: *mut c_void) {
    // SAFETY: a copy `waker_clone` made, dropped once
    drop(unsafe { Box::from_raw(data.cast::<Waker>()) });
}
