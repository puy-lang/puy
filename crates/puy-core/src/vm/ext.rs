//! Calls of extension functions (`CallExt`; `docs/spec/extensions.md` 4, 5,
//! `docs/design/extensions.md` 3.3–3.9).
//!
//! The isolate binds each function of the module's extension section to the Rust function of the
//! same name when it is made ([`bind`]; F0007 when one is missing). `CallExt` lets the function
//! read its arguments through [`ExtCall`] (the VM's side of [`puy_ext::Vm`]), and makes the
//! [`Value`] it gives back the Pascal value of the declared kind. A suspendable function's future
//! waits in the task like a host call's (`host.rs`).
//!
//! A function may call a Pascal callable value back ([`Isolate::call_back`]): the VM pushes a
//! boundary frame ([`CALLBACK_FN`]) and runs its execution loop, nested on the Rust stack, until
//! the callback returns to the boundary. That is the one place Pascal runs inside a Rust call
//! (`docs/design/stackless-vm.md` 3.6): it cannot wait, and its depth is limited.
//!
//! A function may instead start a task that calls a callable value ([`Isolate::spawn_call`];
//! `docs/spec/extensions.md` 5.7): the task's boundary frame calls it with the arguments laid out
//! after its registers, and the result goes to the future the function holds when the task ends
//! (the `ext_task_*` functions, called at the task's boundary in `task.rs` and `mod.rs`).

use std::any::Any;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use puy_ext::Vm as _;
use puy_ext::{
    AbandonToken, ArgView, Body, CallCtx, CancelMode, Class, DroppedTask, ErrorExtra, ExtensionSet,
    ForeignBody, ForeignOutcome, ForeignStates, ForeignWait, HostSet, PasError, PasRef, PasStr,
    RefKind, ReferenceArg, ReleaseQueue, TaskCall, TaskShared, Value,
};

use super::heap::{self, PStr};
use super::host::{Deliver, WAIT_IN_CALLBACK};
use super::task::{Frame, HostCall, NumberHash, TASK_REGS, TaskId};
use super::{Extra, IsolateError, RtError, Slot, Step, Unwound, exc, oom, rt, slot_f32, slot_f64};
use super::{Isolate, f32_slot, f64_slot};
use crate::bytecode::MAX_STRING_LEN;
use crate::bytecode::{self, ExtEntry, ExtShape, ExtSig, Module, ext_kind};

/// The function of the boundary frame a callback from an extension runs above
/// (`docs/design/extensions.md` 3.9). Its `ret_reg` holds the number of its registers.
pub(super) const CALLBACK_FN: u32 = u32::MAX - 1;

/// The deepest nesting of callbacks (an extension calling Pascal calling an extension …):
/// each level takes Rust stack (`docs/spec/extensions.md` 5.2).
pub(super) const MAX_CALLBACK_DEPTH: u32 = 64;

/// The extension functions and classes of an isolate, and the state of its callbacks.
pub(super) struct ExtState {
    /// The body of each function of the module's extension section, its cancel mode
    /// (`docs/spec/tasks.md` 5.4), and whether the warning of a long operation watches its waits
    /// (5.5).
    fns: Vec<(Body, CancelMode, bool)>,
    /// Each extension class: its type index, and what its instances hold.
    classes: Vec<(u32, Class)>,
    /// The references Rust let go of, let go of by the VM when it can.
    pub(super) queue: Rc<ReleaseQueue>,
    /// The number of callbacks running.
    depth: u32,
    /// How the innermost callback ended when it did not return: its uncaught exception (whose
    /// reference this holds), or `Halt`.
    exit: Option<Exit>,
    /// A callback ran `Halt`: the extension function's call goes on with it once it returns.
    halting: bool,
    /// An internal error inside a call (a bad reference; F0001): the call ends with it. Set
    /// from the argument accessors that only borrow the isolate.
    fatal: RefCell<Option<String>>,
    /// The text of the fatal error an extension raised (`PasError::Fatal`), on its way to end
    /// the run as it is rather than as an internal error (`Isolate::vm_error`, which takes it).
    /// The paths that carry the text there must not change it.
    pub(super) raised_fatal: Option<String>,
    /// The tasks started with `spawn_call` / `spawn_detached` that have not finished
    /// (`docs/spec/extensions.md` 5.7).
    spawned: HashMap<TaskId, Spawned, NumberHash>,
    /// The states of the shared libraries whose functions the isolate called.
    pub(super) foreign: ForeignStates,
    /// The records of the log the extensions wrote (`ext_log.rs`).
    pub(super) log: super::ext_log::ExtLog,
}

/// The entry a wait of a foreign function is polled with: it reads no arguments
/// (`docs/spec/c-abi.md` 6).
static NO_ARGS: ExtEntry = ExtEntry {
    name: String::new(),
    unit: 0,
    params: Vec::new(),
    ret: ext_kind::NONE,
    ret_type: bytecode::NONE_INDEX,
    ret_range: bytecode::FULL_RANGE,
    sigs: Vec::new(),
    shapes: Vec::new(),
};

/// A task an extension started, until it finishes.
struct Spawned {
    /// What it shares with its future.
    shared: Rc<TaskShared>,
    /// The tag of the callable value it calls ([`callable_tag`]), which names its signature.
    tag: u32,
    /// The arguments, until they are laid out in the task's registers when it first runs.
    args: Vec<Slot>,
    /// The managed ones, which the task holds until it ends.
    owned: Vec<Slot>,
    /// How it ended when it did not return.
    exit: Option<Exit>,
}

enum Exit {
    Exception(Slot),
    Halt,
}

/// What a call of an extension function asked for its wait, kept by the task's [`Pending`] if
/// it waits.
#[derive(Default)]
pub(super) struct CallWait {
    pub(super) abandon: Option<AbandonToken>,
    pub(super) target: Option<String>,
    /// The call waits for a peer or an event, and the warning of a long operation does not watch
    /// it (`watch = false`; `docs/spec/tasks.md` 5.5).
    pub(super) unwatched: bool,
    /// The tasks the call started (`spawn_call` / `spawn_detached`), which its future may wait
    /// for ([`Isolate::note_awaited`]).
    pub(super) spawned: Vec<TaskId>,
    /// See [`HostWait::waker`](super::task::HostWait::waker).
    pub(super) waker: Option<Waker>,
}

/// The failure of turning a value of an extension into a Pascal value.
pub(super) enum ValueFail {
    Rt(RtError),
    Fatal(String),
}

/// Binds the module's extension units and functions to the runtime's extensions
/// (`docs/spec/extensions.md` 4): each unit is in `set` with the fingerprint the module was
/// compiled with, and each function and class is in its unit's table (F0007).
pub(super) fn bind(module: &Module, set: &ExtensionSet) -> Result<ExtState, IsolateError> {
    let mut exts = Vec::with_capacity(module.ext_units.len());
    let mut classes = Vec::new();
    for u in &module.ext_units {
        let Some(ext) = set.find(&u.name) else {
            return Err(IsolateError::Extension(format!(
                "extension unit `{}` is not in this runtime",
                u.name
            )));
        };
        if ext.fingerprint != u.fingerprint {
            return Err(IsolateError::Extension(format!(
                "extension unit `{}` differs from the one the program was compiled with",
                u.name
            )));
        }
        for (name, ty) in &u.classes {
            let Some(c) = ext
                .classes
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(name))
            else {
                return Err(IsolateError::Extension(format!(
                    "extension class `{}.{name}` is not in this runtime",
                    u.name
                )));
            };
            classes.push((*ty, *c));
        }
        exts.push(ext);
    }
    let mut fns = Vec::with_capacity(module.exts.len());
    for e in &module.exts {
        let ext = exts[e.unit as usize];
        let Some(f) = ext
            .functions
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(&e.name))
        else {
            return Err(IsolateError::Extension(format!(
                "extension function `{}.{}` is not in this runtime",
                ext.unit, e.name
            )));
        };
        fns.push((f.body, f.cancel, f.watch));
    }
    Ok(ExtState {
        fns,
        classes,
        queue: Rc::new(ReleaseQueue::default()),
        depth: 0,
        exit: None,
        halting: false,
        fatal: RefCell::new(None),
        raised_fatal: None,
        spawned: HashMap::default(),
        foreign: ForeignStates::default(),
        log: super::ext_log::ExtLog::default(),
    })
}

/// What an extension function sees of the VM while it runs: its arguments in the registers from
/// `base`, of the kinds of its entry.
struct ExtCall<'a> {
    iso: &'a mut Isolate,
    base: usize,
    /// The index of the function in the extension section.
    index: usize,
    entry: &'a ExtEntry,
}

impl ExtCall<'_> {
    /// The register of argument `i` if it is of one of the kinds `kinds`. Inlined, with the
    /// failure out of line: it is on the path of every argument (`notes/benchmark-m5e/M5-267.md`).
    #[inline]
    fn arg(&self, i: usize, kinds: &[u8], what: &str) -> Result<Slot, PasError> {
        match self.entry.params.get(i) {
            Some(k) if kinds.contains(k) => Ok(self.iso.task.regs[self.base + i]),
            _ => Err(self.arg_mismatch(i, what)),
        }
    }

    /// The failure of [`ExtCall::arg`]: argument `i` is not of the kind `what`, or there is none.
    #[cold]
    #[inline(never)]
    fn arg_mismatch(&self, i: usize, what: &str) -> PasError {
        let message = if i < self.entry.params.len() {
            format!(
                "argument {i} of `{}` is not {what} (the declaration and the extension disagree)",
                self.entry.name
            )
        } else {
            format!("`{}` has no argument {i}", self.entry.name)
        };
        PasError::new("EInvalidCast", message)
    }

    /// An internal error: the call ends with it.
    fn fatal(&self, message: String) -> PasError {
        self.iso.ext.fatal.borrow_mut().get_or_insert(message);
        PasError::Halt
    }

    /// A counted reference to the managed value `v` for Rust (`None` for `nil`).
    fn counted(&mut self, v: Slot, kind: RefKind, tag: u32) -> Result<Option<PasRef>, PasError> {
        if v == 0 {
            return Ok(None);
        }
        if let Err(e) = self.iso.heap.add_ref(v) {
            return Err(self.fatal(e.message));
        }
        Ok(Some(PasRef::from_raw(
            v,
            kind,
            tag,
            Rc::clone(&self.iso.ext.queue),
        )))
    }
}

impl puy_ext::Vm for ExtCall<'_> {
    fn arg_count(&self) -> usize {
        self.entry.params.len()
    }

    fn arg_int(&self, i: usize) -> Result<i64, PasError> {
        self.arg(i, &[ext_kind::INT], "an ordinal")
    }

    fn arg_float(&self, i: usize) -> Result<f64, PasError> {
        let v = self.arg(i, &[ext_kind::SINGLE, ext_kind::DOUBLE], "a real")?;
        Ok(if self.entry.params[i] == ext_kind::SINGLE {
            f64::from(slot_f32(v))
        } else {
            slot_f64(v)
        })
    }

    fn arg_str(&self, i: usize) -> Result<PasStr<'_>, PasError> {
        let v = self.arg(i, &[ext_kind::STRING], "a string")?;
        match self.iso.heap.get(v) {
            Ok(s) => Ok(s.ext_view()),
            Err(e) => Err(self.fatal(e.message)),
        }
    }

    fn arg_utf8(&self, i: usize) -> Result<Cow<'_, str>, PasError> {
        let v = self.arg(i, &[ext_kind::STRING, ext_kind::UTF8], "a string")?;
        if self.entry.params[i] == ext_kind::UTF8 {
            return match self.iso.heap.get_u8(v) {
                // A `UTF8String` holds valid UTF-8 (`docs/spec/types.md` 8.5)
                Ok(b) => Ok(Cow::Borrowed(
                    std::str::from_utf8(b).expect("a UTF8String is valid UTF-8"),
                )),
                Err(e) => Err(self.fatal(e.message)),
            };
        }
        match self.iso.heap.get(v) {
            Ok(s) => Ok(match s.ext_view().as_ascii() {
                Some(a) => Cow::Borrowed(a),
                None => Cow::Owned(s.text()),
            }),
            Err(e) => Err(self.fatal(e.message)),
        }
    }

    fn arg_bytes(&self, i: usize) -> Result<Cow<'_, [u8]>, PasError> {
        let v = self.arg(i, &[ext_kind::BYTES], "a TBytes")?;
        // One byte per element (`docs/spec/types.md` 9.1): borrowed as it is
        match self.iso.heap.bytes_of(v) {
            Ok(b) => Ok(Cow::Borrowed(b)),
            Err(e) => Err(self.fatal(e.message)),
        }
    }

    fn arg_value(&self, i: usize) -> Result<Value, PasError> {
        let v = self.arg(
            i,
            &[
                ext_kind::INT,
                ext_kind::SINGLE,
                ext_kind::DOUBLE,
                ext_kind::STRING,
                ext_kind::UTF8,
                ext_kind::BYTES,
                ext_kind::RECORD,
                ext_kind::ARRAY,
            ],
            "a value that is copied",
        )?;
        let k = self.entry.params[i];
        let leaf;
        let shape = match self.entry.param_shape(i).filter(|_| ext_kind::has_shape(k)) {
            Some(s) => s,
            None => {
                leaf = ExtShape::leaf(k, bytecode::NONE_INDEX, bytecode::FULL_RANGE);
                &leaf
            }
        };
        self.iso
            .ext_read(v, shape)
            .map_err(|e| self.fatal(e.message))
    }

    fn arg_object(&mut self, i: usize) -> Result<Option<puy_ext::ObjectArg>, PasError> {
        let v = self.arg(i, &[ext_kind::OBJECT], "an instance")?;
        if v == 0 {
            return Ok(None);
        }
        let value = match self.iso.heap.obj_ext(v) {
            Ok(Some(x)) => x,
            Ok(None) => {
                return Err(PasError::new(
                    "EInvalidCast",
                    "the instance holds no value of the extension",
                ));
            }
            Err(heap::BadHandle::Nil) => return Ok(None),
            Err(heap::BadHandle::Freed) => {
                return Err(PasError::new(
                    "EAccessViolation",
                    super::FREED_ACCESS.to_string(),
                ));
            }
            Err(heap::BadHandle::Fatal(m)) => return Err(self.fatal(m)),
        };
        let r = self.counted(v, RefKind::Object, 0)?;
        Ok(r.map(|r| (value, r)))
    }

    fn arg_ref(&mut self, i: usize) -> Result<Option<PasRef>, PasError> {
        let v = self.arg(
            i,
            &[
                ext_kind::STRING,
                ext_kind::UTF8,
                ext_kind::BYTES,
                ext_kind::OBJECT,
                ext_kind::CALLABLE,
            ],
            "a managed value",
        )?;
        let (kind, tag) = match self.entry.params[i] {
            ext_kind::OBJECT => (RefKind::Object, 0),
            ext_kind::CALLABLE => {
                // The signature: which of the function's callable arguments this is
                let k = self.entry.params[..i]
                    .iter()
                    .filter(|k| **k == ext_kind::CALLABLE)
                    .count();
                (RefKind::Block, callable_tag(self.index, k))
            }
            _ => (RefKind::Block, 0),
        };
        self.counted(v, kind, tag)
    }

    fn object_ref_count(&self, handle: i64) -> u32 {
        // A freed or invalid handle has no references to share (the extension holds a counted
        // reference, so this does not happen)
        self.iso.heap.obj_ref_count(handle).unwrap_or(0)
    }

    fn wall_clock(&mut self) -> Option<i64> {
        self.iso.clock.now(&mut self.iso.host).ok()
    }

    fn random_fill(&mut self, buf: &mut [u8]) -> Result<(), PasError> {
        let host = &mut self.iso.host;
        let absent = host.absent.random;
        let random = host
            .random
            .as_deref_mut()
            .ok_or_else(|| absent.error("the source of random numbers"))?;
        random.fill(buf).map_err(|e| PasError::Fatal {
            message: puy_host::random_failure(&e),
        })
    }

    fn env_var(&mut self, name: &str) -> Result<Option<String>, PasError> {
        self.iso
            .env
            .get(&mut self.iso.host, name)
            .map_err(PasError::from)
    }

    fn set_env_var(&mut self, name: &str, value: Option<&str>) -> Result<(), PasError> {
        self.iso.env.set(&self.iso.host, name, value)
    }

    fn env_vars(&mut self) -> Result<Vec<(String, String)>, PasError> {
        self.iso
            .env
            .vars(&mut self.iso.host)
            .map_err(PasError::from)
    }

    fn offload(&mut self, job: Box<dyn FnOnce() + Send>) -> puy_host::HostFuture<()> {
        match &self.iso.host.offload {
            Some(offload) => offload.run(job),
            None => {
                job();
                puy_host::ready(Ok(()))
            }
        }
    }

    fn lane(&mut self) -> Result<Box<dyn puy_host::Lane>, PasError> {
        match &self.iso.host.offload {
            Some(offload) => offload
                .lane()
                .map_err(|e| PasError::host(&e, e.to_string())),
            None => Ok(Box::new(puy_host::InlineLane)),
        }
    }

    fn log_enabled(&mut self, level: puy_ext::LogLevel, logger: &str) -> bool {
        self.iso.ext_log_enabled(level, logger)
    }

    fn log(&mut self, record: puy_ext::LogRecord) {
        self.iso.ext_log(record);
    }

    fn call(&mut self, f: &PasRef, args: Vec<Value>) -> Result<Value, PasError> {
        // Pascal can change the scheduler hint while the nested extension needs its inline
        // hint again as soon as control returns to Rust.
        self.iso.host_call(|iso| iso.call_back(f, args))
    }

    fn spawn_call(&mut self, f: &PasRef, args: Vec<Value>, detached: bool) -> TaskCall {
        // Starting a task can also change the scheduler hint before returning to Rust.
        self.iso
            .host_call(|iso| iso.spawn_call(f, args, detached))
            .unwrap_or_else(TaskCall::failed)
    }

    fn abandon_token(&mut self) -> AbandonToken {
        self.iso
            .sched
            .call_wait
            .abandon
            .get_or_insert_with(AbandonToken::new)
            .clone()
    }

    fn set_wait_target(&mut self, target: String) {
        self.iso.sched.call_wait.target = Some(target);
    }

    fn isolate(&mut self) -> &mut dyn puy_ext::IsolateVm {
        self
    }

    fn isolate_ref(&self) -> &dyn puy_ext::IsolateVm {
        self
    }

    fn foreign(&mut self) -> &mut dyn puy_ext::ForeignVm {
        self
    }
}

impl puy_ext::IsolateVm for ExtCall<'_> {
    fn arg_view(&self, i: usize) -> Result<ArgView<'_>, PasError> {
        let Some(&kind) = self.entry.params.get(i) else {
            return Err(self.arg_mismatch(i, "a value"));
        };
        let v = self.iso.task.regs[self.base + i];
        Ok(match kind {
            ext_kind::INT => ArgView::Int(v),
            ext_kind::SINGLE => ArgView::Float(f64::from(slot_f32(v))),
            ext_kind::DOUBLE => ArgView::Float(slot_f64(v)),
            ext_kind::STRING => ArgView::Str(self.arg_str(i)?),
            ext_kind::UTF8 => match self.arg_utf8(i)? {
                Cow::Borrowed(s) => ArgView::Utf8(s),
                Cow::Owned(s) => ArgView::Copied(Value::Str(s)),
            },
            ext_kind::BYTES => match self.arg_bytes(i)? {
                Cow::Borrowed(b) => ArgView::Bytes(b),
                Cow::Owned(b) => ArgView::Copied(Value::Bytes(b)),
            },
            ext_kind::RECORD | ext_kind::ARRAY => ArgView::Copied(self.arg_value(i)?),
            _ if v == 0 => ArgView::Nil,
            _ => ArgView::Reference,
        })
    }

    fn has_result(&self) -> bool {
        self.entry.ret != ext_kind::NONE
    }

    fn host(&mut self) -> &mut HostSet {
        &mut self.iso.host
    }

    fn runtime_warning(&mut self, warning: puy_ext::ExtWarning) {
        if let puy_ext::ExtWarning::TlsVerificationDisabled { server_name } = warning {
            self.iso.warn_tls_verification_disabled(server_name);
        }
    }

    fn isolate_memory(&self) -> puy_ext::IsolateMemory {
        puy_ext::IsolateMemory {
            used: self.iso.memory_used(),
            peak: self.iso.heap.peak(),
            limit: self.iso.heap.limit(),
        }
    }

    fn reset_isolate_peak(&mut self) {
        self.iso.heap.reset_peak();
    }

    fn isolate_live_types(&self) -> Vec<puy_ext::IsolateTypeUsage> {
        self.iso.live_type_usage()
    }

    fn isolate_live_block_count(&self) -> usize {
        self.iso.heap.live_block_count()
    }

    fn isolate_live_block_bytes(&self) -> usize {
        self.iso.heap.live_block_bytes()
    }

    fn frames(&self) -> Vec<puy_ext::Frame> {
        self.iso.ext_frames()
    }

    fn shutdown_grace(&self) -> std::time::Duration {
        self.iso.handle().shutdown_grace()
    }

    fn set_shutdown_grace(&mut self, grace: std::time::Duration) {
        self.iso.set_shutdown_grace(grace);
    }

    fn runtime_info(&mut self) -> puy_host::RuntimeInfo {
        self.iso.runtime_info()
    }

    fn runtime_info_json(&mut self) -> String {
        super::runtime_info_json(&self.iso.runtime_info())
    }

    fn build_info(&self) -> puy_host::BuildInfo {
        let Some(b) = &self.iso.module.build else {
            return puy_host::BuildInfo::default();
        };
        puy_host::BuildInfo {
            release: b.release,
            package: b.package.clone(),
            package_version: b.package_version.clone(),
            program: b.program.clone(),
            toolchain_version: b.toolchain_version.clone(),
            toolchain_commit: b.toolchain_commit.clone(),
            toolchain_dirty: b.toolchain_dirty,
        }
    }

    fn resources(&self) -> Option<std::sync::Arc<dyn puy_host::Resources>> {
        self.iso.resources()
    }

    fn caller_package(&self) -> u32 {
        self.iso.caller_package()
    }
}

impl puy_ext::ForeignVm for ExtCall<'_> {
    fn states(&mut self) -> &mut ForeignStates {
        &mut self.iso.ext.foreign
    }

    fn queue(&self) -> Rc<ReleaseQueue> {
        Rc::clone(&self.iso.ext.queue)
    }

    fn arg_reference(&mut self, i: usize) -> Result<Option<ReferenceArg>, PasError> {
        let v = self.arg(
            i,
            &[ext_kind::OBJECT, ext_kind::CALLABLE],
            "a managed value",
        )?;
        let value = if v != 0 && self.entry.params[i] == ext_kind::OBJECT {
            match self.iso.heap.obj_ext(v) {
                Ok(value) => value,
                Err(heap::BadHandle::Nil) => return Ok(None),
                Err(heap::BadHandle::Freed) => {
                    return Err(PasError::new(
                        "EAccessViolation",
                        super::FREED_ACCESS.to_string(),
                    ));
                }
                Err(heap::BadHandle::Fatal(m)) => return Err(self.fatal(m)),
            }
        } else {
            None
        };
        let r = puy_ext::Vm::arg_ref(self, i)?;
        Ok(r.map(|reference| ReferenceArg { reference, value }))
    }

    fn retain(&mut self, r: &PasRef) -> Result<PasRef, PasError> {
        let (raw, kind, tag) = r.raw();
        let kept = self.counted(raw, kind, tag)?;
        Ok(kept.expect("a reference is never to `nil`"))
    }

    fn instance_value(&self, r: &PasRef) -> Option<Rc<dyn Any>> {
        match r.raw() {
            (raw, RefKind::Object, _) => self.iso.heap.obj_ext(raw).ok().flatten(),
            _ => None,
        }
    }

    fn fatal_of_call(&self) -> Option<String> {
        self.iso.ext.fatal.borrow().clone()
    }
}

/// A short text of a value an extension gave, for the message of a value that does not fit its
/// declaration: its first characters, without writing out the whole of a large value.
fn value_text(v: &Value) -> String {
    use std::fmt::Write;
    /// Takes characters until it has `left` more, then stops the writing.
    struct Short {
        text: String,
        left: usize,
    }
    impl Write for Short {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            for c in s.chars() {
                if self.left == 0 {
                    self.text.push('…');
                    return Err(std::fmt::Error);
                }
                self.text.push(c);
                self.left -= 1;
            }
            Ok(())
        }
    }
    let mut out = Short {
        text: String::new(),
        left: 60,
    };
    // An error only stops the writing at the limit
    let _ = write!(out, "{v:?}");
    out.text
}

/// Calls a function of a shared library. Out of line, to leave the calls of the static
/// extensions as they are.
#[inline(never)]
fn call_foreign(
    f: &ForeignBody,
    ctx: &mut CallCtx<'_>,
) -> Result<Result<Value, HostCall>, PasError> {
    Ok(match f.0.call(ctx)? {
        ForeignOutcome::Done(v) => Ok(v),
        ForeignOutcome::Waits(w) => Err(HostCall::Foreign(w)),
    })
}

/// The tag of a callable value Rust holds: the function whose argument it was, and which of its
/// callable arguments, which name the signature it is called with.
fn callable_tag(index: usize, k: usize) -> u32 {
    ((index as u32) << 8) | k as u32
}

/// The signature of a callable value Rust holds, named by its tag ([`callable_tag`]).
fn callable_sig(module: &Module, tag: u32) -> Option<&ExtSig> {
    module
        .exts
        .get((tag >> 8) as usize)
        .and_then(|e| e.sigs.get((tag & 0xFF) as usize))
}

/// The tag of an exception a task an extension started ended with ([`PasRef::raw`]): raised
/// again, its stack trace shows the task, the boundary, and where it is raised again
/// (`docs/spec/extensions.md` 5.7).
const TASK_EXCEPTION_TAG: u32 = 1;

/// The message of a value that is not a callable argument of an extension function.
const NOT_CALLABLE_ARG: &str = "the value is not a callable argument of an extension function";

impl Isolate {
    /// `CallExt A Bx` (`docs/spec/extensions.md` 5.1): the extension function `index` with its
    /// arguments from register `ra` (absolute position). `pc` is the instruction, `next` the one
    /// after it; the frame goes on at `next` when the call is done (now, or when the task waited
    /// for it).
    /// `module` is the isolate's module (`self.module`), which the caller already holds: taking
    /// another count of it here cost a share of each call (`notes/benchmark-m5e/M5-267.md`).
    #[inline(never)]
    pub(super) fn call_ext(
        &mut self,
        module: &Module,
        index: usize,
        ra: u32,
        pc: u32,
        next: u32,
    ) -> Step {
        if !self.ext.queue.is_empty() {
            // What was let go of since the loop last looked (an instance the instruction before
            // freed): the function sees it gone. A destructor it runs, or the handler of a record,
            // comes before the call
            if let Err(e) = self.drain_ext_queue() {
                return Step::Fatal(e.message);
            }
            if self.heap.job_open() || !self.ext.queue.is_empty() {
                self.set_top_pc(pc);
                return Step::Entered;
            }
        }
        let entry = &module.exts[index];
        let (body, ..) = self.ext.fns[index];
        // While the function runs, the frame is at its return address, as a caller's frame is
        // during a call: a stack trace taken in a callback shows the line of the call
        // (`docs/spec/diagnostics.md` chapter 8). A failure is raised at the instruction.
        self.set_top_pc(next);
        // A call made from a callback of this one asks for its own wait
        let outer = std::mem::take(&mut self.sched.call_wait);
        let result = self.host_call(|iso| {
            let mut call = ExtCall {
                iso,
                base: ra as usize,
                index,
                entry,
            };
            let mut ctx = CallCtx::new(&mut call);
            match body {
                Body::Sync(f) => f(&mut ctx).map(Ok),
                Body::Async(f) => f(&mut ctx).map(|f| Err(HostCall::Future(f))),
                Body::Foreign(f) => call_foreign(f, &mut ctx),
            }
        });
        self.set_top_pc(pc);
        let step = self.ext_returned(module, result, index, ra, next);
        if self.ext.depth == 1 {
            // The call may have started a task. Restore the current scheduler hint at the
            // outermost callback level, where there is no enclosing inline extension call.
            self.sched.update_inline();
        }
        self.sched.call_wait = outer;
        // The references Rust let go of, the values it gave back included. The routine that writes
        // the records of the log runs first, if it does: the loop lets go of them then
        if !matches!(step, Step::Entered)
            && !self.ext.queue.is_empty()
            && let Err(e) = self.drain_ext_queue()
        {
            return Step::Fatal(e.message);
        }
        step
    }

    /// Polls a call that may wait, which the caller took out of the task: a foreign one sees the
    /// isolate.
    pub(super) fn poll_call(
        &mut self,
        call: &mut HostCall,
        cx: &mut Context<'_>,
    ) -> Poll<Result<Value, PasError>> {
        match call {
            HostCall::Future(f) => f.as_mut().poll(cx),
            HostCall::Foreign(w) => self.with_foreign(w, |w, ctx| w.poll(ctx, cx)),
        }
    }

    /// Runs `f` of the wait of a foreign function with the context it has outside its call.
    pub(super) fn with_foreign<R>(
        &mut self,
        wait: &mut Box<dyn ForeignWait>,
        f: impl FnOnce(&mut dyn ForeignWait, &mut CallCtx<'_>) -> R,
    ) -> R {
        self.with_context(|ctx| f(&mut **wait, ctx))
    }

    /// Runs `f` with the context a foreign extension has outside its calls: without arguments.
    fn with_context<R>(&mut self, f: impl FnOnce(&mut CallCtx<'_>) -> R) -> R {
        let mut call = ExtCall {
            iso: self,
            base: 0,
            index: 0,
            entry: &NO_ARGS,
        };
        f(&mut CallCtx::new(&mut call))
    }

    /// The end of the isolate for the shared libraries whose functions it called
    /// (`docs/spec/c-abi.md` 3.3): their waits are dropped, then the instances left (the leaked
    /// ones) let go of what they hold, then each library is told. Before the leaks are counted: a
    /// value held only by a reference a library lets go of when told is not one. No Pascal runs
    /// any more, so no destructor does. Nothing is left to do the second time.
    pub(super) fn end_foreign(&mut self) -> Result<(), heap::BadRef> {
        if self.ext.foreign.is_empty() {
            return Ok(());
        }
        let foreign = |call: &HostCall| matches!(call, HostCall::Foreign(_));
        self.task.pending.take_if(|p| foreign(&p.call));
        for id in self.sched.tasks_where(|_| true) {
            if id != self.sched.current {
                let task = self.sched.parked_mut(id);
                task.pending.take_if(|p| foreign(&p.call));
            }
        }
        self.sched.abandoned.retain(|c| !foreign(c));
        self.drop_held_logs();
        self.run_foreign_drops();
        drop(self.heap.take_foreign_instances());
        self.run_foreign_drops();
        // What the leaked instances held is a leak too, as with a static extension
        let _leaked = self.ext.queue.take();
        let states: Vec<_> = self.ext.foreign.iter().map(Rc::clone).collect();
        for state in states {
            self.with_context(|ctx| state.end(ctx));
        }
        self.ext.foreign = ForeignStates::default();
        // An instance freed here may let go of more in turn
        loop {
            let refs = self.ext.queue.take();
            if refs.is_empty() {
                return Ok(());
            }
            for (r, _) in refs {
                self.release_undestroyed(r)?;
            }
        }
    }

    /// Runs what waits for the isolate of the prebuilt extensions' waits and instances dropped.
    fn run_foreign_drops(&mut self) {
        loop {
            let dropped = self.ext.queue.take_foreign();
            if dropped.is_empty() {
                return;
            }
            for f in dropped {
                self.with_context(f);
            }
        }
    }

    /// Lets go of the reference `r` when no Pascal runs any more: an instance that loses its last
    /// one is freed without its destructor.
    fn release_undestroyed(&mut self, r: Slot) -> Result<(), heap::BadRef> {
        self.heap.release(r)?;
        if !self.heap.job_open() {
            return Ok(());
        }
        self.heap.stamp_job(heap::JobOrigin::Halt, 0);
        loop {
            match self.heap.run_job()? {
                heap::JobStep::Destroy(h) => {
                    if let Ok(remains) = self.heap.end_destroy(h) {
                        self.heap.job_push_fields(&remains);
                    }
                }
                heap::JobStep::Done => {
                    self.heap.pop_job();
                    return Ok(());
                }
            }
        }
    }

    fn set_top_pc(&mut self, pc: u32) {
        if let Some(fr) = self.task.frames.last_mut() {
            fr.pc = pc;
        }
    }

    /// The step after the extension function `index` returned `result` (a value, or the future
    /// of a suspendable function).
    fn ext_returned(
        &mut self,
        module: &Module,
        result: Result<Result<Value, HostCall>, PasError>,
        index: usize,
        ra: u32,
        next: u32,
    ) -> Step {
        if let Some(m) = self.ext.fatal.take() {
            return Step::Fatal(m);
        }
        if !self.ext.halting && self.ext.log.is_empty() {
            // The most common end, without moving the value through what follows
            // (`notes/benchmark-m7c/M7-46.md`)
            match result {
                Ok(Ok(v)) => return self.ext_done(module, v, index, ra, next),
                Err(e) => return self.ext_failure(e, Some(index)),
                waits => return self.ext_called(module, waits, index, ra, next),
            }
        }
        self.ext_called(module, result, index, ra, next)
    }

    /// [`Isolate::ext_returned`] of a call that may wait, ran `Halt` in a callback, or wrote records
    /// of the log.
    #[inline(never)]
    fn ext_called(
        &mut self,
        module: &Module,
        result: Result<Result<Value, HostCall>, PasError>,
        index: usize,
        ra: u32,
        next: u32,
    ) -> Step {
        let result = if std::mem::take(&mut self.ext.halting) {
            // A callback ran `Halt`: it goes on from this call, whatever the function returned
            Err(PasError::Halt)
        } else {
            match result {
                Err(e) => Err(e),
                Ok(Ok(v)) => Ok(v),
                Ok(Err(mut call)) => {
                    let own = self.new_call_waker(&call);
                    let waker = own.as_ref().unwrap_or(&self.task.cold.waker).clone();
                    let mut cx = Context::from_waker(&waker);
                    match self.host_call(|iso| iso.poll_call(&mut call, &mut cx)) {
                        Poll::Ready(r) => r,
                        Poll::Pending if self.ext.depth > 0 => {
                            Err(PasError::invalid_operation(WAIT_IN_CALLBACK))
                        }
                        Poll::Pending => {
                            self.sched.call_wait.waker = own;
                            self.ext_waits(module, call, index, ra, next);
                            return if self.ext.log.is_empty() || !self.hold_pending() {
                                Step::Waiting
                            } else {
                                Step::Entered
                            };
                        }
                    }
                }
            }
        };
        let result = if self.ext.log.is_empty() {
            result
        } else {
            // The records it wrote come before its result
            let deliver = Deliver::Ext {
                reg: ra,
                index: index as u32,
            };
            match self.hold_result(result, deliver, next) {
                None => return Step::Entered,
                Some(result) => result,
            }
        };
        match result {
            Ok(v) => self.ext_done(module, v, index, ra, next),
            Err(e) => self.ext_failure(e, Some(index)),
        }
    }

    /// The running task waits for the call `call` of the extension function `index`.
    fn ext_waits(&mut self, module: &Module, call: HostCall, index: usize, ra: u32, next: u32) {
        let mut wait = std::mem::take(&mut self.sched.call_wait);
        let (_, mode, watch) = self.ext.fns[index];
        wait.unwatched = !watch;
        self.set_pending(
            call,
            Deliver::Ext {
                reg: ra,
                index: index as u32,
            },
            next,
            mode,
            || {
                let e = &module.exts[index];
                format!("{}.{}", module.ext_units[e.unit as usize].name, e.name)
            },
            wait,
        );
    }

    /// An extension function `index` gave back `v`: it goes to register `ra` and the frame goes
    /// on at `next`.
    fn ext_done(&mut self, module: &Module, v: Value, index: usize, ra: u32, next: u32) -> Step {
        match self.deliver_ext(&module.exts[index], v, ra) {
            Ok(()) => {
                self.set_top_pc(next);
                Step::Continue
            }
            Err(ValueFail::Rt(e)) => Step::Error(e),
            Err(ValueFail::Fatal(m)) => Step::Fatal(m),
        }
    }

    /// Writes the result `v` of the extension function of the entry `e` to register `ra`, as
    /// `Ret` writes a result: the register's old value is the borrowed first argument, which is
    /// not let go of (`docs/spec/extensions.md` 5.1).
    pub(super) fn deliver_ext(&mut self, e: &ExtEntry, v: Value, ra: u32) -> Result<(), ValueFail> {
        if e.ret == ext_kind::NONE {
            return Ok(());
        }
        // An ordinal in its type's range, the most common result, without the general conversion
        // (whose size made it a large share of a call; `notes/benchmark-m5e/M5-267.md`)
        let v = match v {
            Value::Int(i)
                if e.ret == ext_kind::INT && (e.ret_range.0..=e.ret_range.1).contains(&i) =>
            {
                self.task.regs[ra as usize] = i;
                return Ok(());
            }
            v => v,
        };
        let slot = match e.ret_shape() {
            Some(shape) => self.ext_shape_slot(v, shape, &e.name)?,
            None => self.ext_value_slot(v, e.ret, e.ret_type, e.ret_range, &e.name)?,
        };
        self.task.regs[ra as usize] = slot;
        Ok(())
    }

    /// The Pascal value of the kind `kind` (of the type `ty` for a new object or a `TBytes`) of a
    /// value an extension gave, holding a reference of its own when managed.
    fn ext_value_slot(
        &mut self,
        v: Value,
        kind: u8,
        ty: u32,
        range: (i64, i64),
        name: &str,
    ) -> Result<Slot, ValueFail> {
        let mismatch = |v: &Value| {
            ValueFail::Fatal(format!(
                "extension function `{name}` gave {} for a value of kind `{}`",
                value_text(v),
                ext_kind::name(kind)
            ))
        };
        let oom = || ValueFail::Rt(oom());
        match (kind, v) {
            // A value outside the declared type cannot be made in Pascal (chapter 3)
            (ext_kind::INT, Value::Int(i)) if i < range.0 || i > range.1 => {
                Err(ValueFail::Fatal(format!(
                    "extension function `{name}` gave {i}, outside the range {}..{} of its type",
                    range.0, range.1
                )))
            }
            (ext_kind::INT, Value::Int(i)) => Ok(i),
            (ext_kind::SINGLE, Value::Float(f)) => Ok(f32_slot(f as f32)),
            (ext_kind::SINGLE, Value::Int(i)) => Ok(f32_slot(i as f32)),
            (ext_kind::DOUBLE, Value::Float(f)) => Ok(f64_slot(f)),
            (ext_kind::DOUBLE, Value::Int(i)) => Ok(f64_slot(i as f64)),
            (ext_kind::STRING | ext_kind::UTF8 | ext_kind::BYTES, Value::Nil) => Ok(0),
            (ext_kind::OBJECT | ext_kind::CALLABLE, Value::Nil) => Ok(0),
            (ext_kind::STRING, Value::Str(s)) => {
                if s.encode_utf16().count() > MAX_STRING_LEN {
                    return Err(oom());
                }
                let p = PStr::from_text(&s).map_err(|_| oom())?;
                self.heap.alloc_str(p).map_err(|_| oom())
            }
            (ext_kind::STRING, Value::PasString(s)) => {
                let p = match s.into_parts() {
                    // A `PasString` keeps its one-byte form only for text below U+0080
                    Ok(ascii) => PStr::from_ascii_string(ascii),
                    Err(units) => PStr::from_units(&units),
                }
                .map_err(|_| oom())?;
                self.heap.alloc_str(p).map_err(|_| oom())
            }
            (ext_kind::UTF8, Value::Str(s)) => {
                self.heap.alloc_u8(s.into_bytes()).map_err(|_| oom())
            }
            (ext_kind::UTF8, Value::PasString(s)) => self
                .heap
                .alloc_u8(s.as_pas_str().to_string().into_bytes())
                .map_err(|_| oom()),
            // The buffer becomes the array's, without a copy
            (ext_kind::BYTES, Value::Bytes(b)) => {
                self.heap.alloc_bytes_owned(ty, b).map_err(|_| oom())
            }
            (ext_kind::OBJECT, Value::Object(value)) => {
                let Some((_, want)) = self.ext.classes.iter().find(|(t, _)| *t == ty) else {
                    return Err(ValueFail::Fatal(format!(
                        "extension function `{name}` gave a new object for a result that is not an extension class"
                    )));
                };
                if !want.takes(&*value) {
                    return Err(ValueFail::Fatal(format!(
                        "extension function `{name}` gave an object of another type than its class holds"
                    )));
                }
                let h = match self.heap.alloc_obj(ty) {
                    Ok(Ok(h)) => h,
                    Ok(Err(_)) => return Err(oom()),
                    Err(e) => return Err(ValueFail::Fatal(e.message)),
                };
                self.heap
                    .set_obj_ext(h, value)
                    .map_err(|e| ValueFail::Fatal(format!("{e:?}")))?;
                Ok(h)
            }
            (ext_kind::STRING | ext_kind::UTF8 | ext_kind::BYTES, Value::Ref(r))
            | (ext_kind::OBJECT | ext_kind::CALLABLE, Value::Ref(r)) => {
                let (raw, rk, _) = r.raw();
                let want = if kind == ext_kind::OBJECT {
                    RefKind::Object
                } else {
                    RefKind::Block
                };
                // An instance of the declared class (or a descendant), and a block for any other
                // kind (chapter 3)
                let fits = rk == want
                    && (kind != ext_kind::OBJECT
                        || ty == bytecode::NONE_INDEX
                        || self
                            .heap
                            .obj_class(raw)
                            .is_ok_and(|c| self.heap.class_is(c, ty)));
                if !fits {
                    return Err(ValueFail::Fatal(format!(
                        "extension function `{name}` gave a value that is not of its declared type"
                    )));
                }
                self.heap
                    .add_ref(raw)
                    .map_err(|e| ValueFail::Fatal(e.message))?;
                Ok(raw)
            }
            (_, v) => Err(mismatch(&v)),
        }
    }

    /// The value of shape `s` in the slot `v`, copied for an extension (`docs/spec/extensions.md`
    /// 3): a record or a dynamic array with the values of its fields or elements, an ordinal, a
    /// real, a string (in the VM's form) or a `TBytes`. 0 reads as the default value.
    fn ext_read(&self, v: Slot, s: &ExtShape) -> Result<Value, heap::BadRef> {
        Ok(match s.kind {
            ext_kind::INT => Value::Int(v),
            ext_kind::SINGLE => Value::Float(f64::from(slot_f32(v))),
            ext_kind::DOUBLE => Value::Float(slot_f64(v)),
            ext_kind::STRING => Value::PasString(self.heap.get(v)?.ext_view().to_pas_string()),
            ext_kind::UTF8 if v == 0 => Value::Str(String::new()),
            // A `UTF8String` holds valid UTF-8 (`docs/spec/types.md` 8.5)
            ext_kind::UTF8 => {
                Value::Str(String::from_utf8_lossy(self.heap.get_u8(v)?).into_owned())
            }
            ext_kind::BYTES => Value::Bytes(self.heap.bytes_of(v)?.to_vec()),
            ext_kind::RECORD if v == 0 => {
                let n = self.heap.type_entry(s.ty).map_or(0, |t| t.slots as usize);
                self.ext_read_fields(&vec![0; n], 0, s)?
            }
            ext_kind::RECORD => {
                let (_, slots) = self.heap.any_slots(v)?;
                self.ext_read_fields(slots, 0, s)?
            }
            ext_kind::ARRAY => {
                let slots = self.heap.elems(v)?;
                let item = &s.items[0];
                let w = item.width(&self.module.types);
                let items = slots
                    .chunks_exact(w)
                    .map(|e| self.ext_read_in(e, 0, item))
                    .collect::<Result<Vec<_>, _>>()?;
                Value::Array(items)
            }
            _ => {
                return Err(heap::BadRef {
                    message: format!("a value of kind `{}` is not copied", ext_kind::name(s.kind)),
                });
            }
        })
    }

    /// The fields of the record of shape `s` laid out from slot `at` of `slots`.
    fn ext_read_fields(
        &self,
        slots: &[Slot],
        at: usize,
        s: &ExtShape,
    ) -> Result<Value, heap::BadRef> {
        let mut k = at;
        let mut fields = Vec::with_capacity(s.items.len());
        for item in &s.items {
            fields.push(self.ext_read_in(slots, k, item)?);
            k += item.width(&self.module.types);
        }
        Ok(Value::Record(fields))
    }

    /// The value of shape `s` at slot `at` of `slots` (a record laid out flat there, or the value
    /// of the slot).
    fn ext_read_in(&self, slots: &[Slot], at: usize, s: &ExtShape) -> Result<Value, heap::BadRef> {
        if s.flat_slots(&self.module.types).is_some() {
            return self.ext_read_fields(slots, at, s);
        }
        let v = *slots.get(at).ok_or_else(|| heap::BadRef {
            message: format!("slot {at} of a value for an extension is out of range"),
        })?;
        self.ext_read(v, s)
    }

    /// The Pascal value of shape `s` of a value an extension gave (a record or a dynamic array
    /// made of its fields or elements, or a value of another kind), holding a reference of its
    /// own when managed (`docs/spec/extensions.md` 3).
    fn ext_shape_slot(&mut self, v: Value, s: &ExtShape, name: &str) -> Result<Slot, ValueFail> {
        let oom = || ValueFail::Rt(oom());
        let mismatch = |what: &str| {
            ValueFail::Fatal(format!(
                "extension function `{name}` gave {what} for a value of kind `{}`",
                ext_kind::name(s.kind)
            ))
        };
        match (s.kind, v) {
            (ext_kind::RECORD, Value::Record(fields)) => {
                Self::ext_field_count(&fields, s, name)?;
                // The fields are written in the slots before they become a block, without
                // looking up the block for each field (`notes/benchmark-m5e/M5-286.md`)
                let mut slots = match self.heap.default_slots(s.ty) {
                    Ok(Ok(slots)) => slots,
                    Ok(Err(_)) => return Err(oom()),
                    Err(e) => return Err(ValueFail::Fatal(e.message)),
                };
                let r = self.ext_fill_fields(&mut slots, fields, s, name);
                self.release_on_failure(s.ty, &slots, r)?;
                match self.heap.alloc_filled(s.ty, slots) {
                    Ok(Ok(b)) => Ok(b),
                    Ok(Err(_)) => Err(oom()),
                    Err(e) => Err(ValueFail::Fatal(e.message)),
                }
            }
            (ext_kind::ARRAY, Value::Nil) => Ok(0),
            (ext_kind::ARRAY, Value::Array(items)) => {
                if items.is_empty() {
                    return Ok(0);
                }
                let b = self.heap.alloc_dyn(s.ty, items.len()).map_err(|_| oom())?;
                let item = &s.items[0];
                let w = item.width(&self.module.types);
                let flat = item.flat_slots(&self.module.types).is_some();
                let mut elem = [0; bytecode::MAX_FLAT_WIDTH as usize];
                let elem = &mut elem[..w];
                for (i, v) in items.into_iter().enumerate() {
                    let r = if flat {
                        // A record laid out flat: its fields are written in `elem` first
                        elem.fill(0);
                        let r = self.ext_fill(elem, v, item, name);
                        self.release_on_failure(s.ty, elem, r).and_then(|()| {
                            let slots = self
                                .heap
                                .any_slots_mut(b)
                                .map_err(|e| ValueFail::Fatal(e.message))?;
                            slots[i * w..(i + 1) * w].copy_from_slice(elem);
                            Ok(())
                        })
                    } else {
                        let slot = match Self::ext_scalar(item, &v) {
                            Some(slot) => Ok(slot),
                            None => self.ext_shape_slot(v, item, name),
                        };
                        slot.and_then(|slot| {
                            // The block is new: the element is in it, and holds 0
                            let p = self
                                .heap
                                .any_slot_mut(b, i)
                                .map_err(|e| ValueFail::Fatal(e.message))?;
                            *p = slot;
                            Ok(())
                        })
                    };
                    if r.is_err()
                        && let Err(e) = self.heap.release(b)
                    {
                        return Err(ValueFail::Fatal(e.message));
                    }
                    r?;
                }
                Ok(b)
            }
            // A `Vec<u8>` inside another value may come element by element
            (ext_kind::BYTES, Value::Array(items)) => {
                let bytes = items
                    .iter()
                    .map(|v| v.as_int().and_then(|i| u8::try_from(i).ok()))
                    .collect::<Option<Vec<u8>>>()
                    .ok_or_else(|| mismatch("a value that is not a byte"))?;
                self.ext_value_slot(Value::Bytes(bytes), s.kind, s.ty, s.range, name)
            }
            (ext_kind::RECORD | ext_kind::ARRAY, v) => Err(mismatch(&value_text(&v))),
            (k, v) => self.ext_value_slot(v, k, s.ty, s.range, name),
        }
    }

    /// `r`, the result of filling `slots`, the first slots of a value of type `ty` (of an
    /// element, for an array type): on a failure, lets go of what was written in them.
    fn release_on_failure(
        &mut self,
        ty: u32,
        slots: &[Slot],
        r: Result<(), ValueFail>,
    ) -> Result<(), ValueFail> {
        if r.is_err()
            && let Err(e) = self.heap.release_slots(ty, slots)
        {
            return Err(ValueFail::Fatal(e.message));
        }
        r
    }

    /// Whether an extension gave a record of as many fields as the shape `s` has.
    fn ext_field_count(fields: &[Value], s: &ExtShape, name: &str) -> Result<(), ValueFail> {
        if fields.len() == s.items.len() {
            return Ok(());
        }
        Err(ValueFail::Fatal(format!(
            "extension function `{name}` gave a record of {} fields for one of {}",
            fields.len(),
            s.items.len()
        )))
    }

    /// Writes the fields of a record of shape `s` in `out` (its slots, at their default value).
    fn ext_fill_fields(
        &mut self,
        out: &mut [Slot],
        fields: Vec<Value>,
        s: &ExtShape,
        name: &str,
    ) -> Result<(), ValueFail> {
        let mut k = 0;
        for (f, item) in fields.into_iter().zip(&s.items) {
            let w = item.width(&self.module.types);
            let place = out.get_mut(k..k + w).ok_or_else(|| {
                ValueFail::Fatal(format!(
                    "the fields of the record extension function `{name}` gave do not fit its type"
                ))
            })?;
            match f {
                // A field with no value (the value of a `Nullable<T>` without one) keeps its
                // default value
                Value::Nothing => {}
                f => match Self::ext_scalar(item, &f) {
                    Some(slot) => place[0] = slot,
                    None => self.ext_fill(place, f, item, name)?,
                },
            }
            k += w;
        }
        Ok(())
    }

    /// The slot of `v` when it is an ordinal in the range of the shape `s` or a real of a
    /// `Double` shape: the most common fields and elements, without the general conversion
    /// ([`Isolate::ext_shape_slot`]).
    #[inline(always)]
    fn ext_scalar(s: &ExtShape, v: &Value) -> Option<Slot> {
        match (s.kind, v) {
            (ext_kind::INT, Value::Int(i)) if (s.range.0..=s.range.1).contains(i) => Some(*i),
            (ext_kind::DOUBLE, Value::Float(f)) => Some(f64_slot(*f)),
            _ => None,
        }
    }

    /// Writes the value `v` of shape `s` in `out` (its slots, at their default value): the
    /// fields of a record laid out flat, or one slot holding a value of its own.
    fn ext_fill(
        &mut self,
        out: &mut [Slot],
        v: Value,
        s: &ExtShape,
        name: &str,
    ) -> Result<(), ValueFail> {
        let slot = match (s.kind, v) {
            (ext_kind::RECORD, v) if s.flat_slots(&self.module.types).is_some() => {
                let Value::Record(fields) = v else {
                    return Err(ValueFail::Fatal(format!(
                        "extension function `{name}` gave {} for a record",
                        value_text(&v)
                    )));
                };
                Self::ext_field_count(&fields, s, name)?;
                return self.ext_fill_fields(out, fields, s, name);
            }
            (_, v) => self.ext_shape_slot(v, s, name)?,
        };
        out[0] = slot;
        Ok(())
    }

    /// The failure `e` of the extension function `ext` (an index of the module's extension
    /// section; `None`: a host call) as the step that raises it (`docs/spec/extensions.md` 5.3).
    pub(super) fn ext_failure(&mut self, e: PasError, ext: Option<usize>) -> Step {
        match self.pas_error(e, ext) {
            Ok(Ok(rt)) => Step::Error(rt),
            Ok(Err(x)) => Step::Throw(x),
            Err(None) => Step::Halt(None),
            Err(Some(m)) => Step::Fatal(m),
        }
    }

    /// The exception of a failure of the extension function `ext` (`None`: a host call): a
    /// runtime error to raise (`Ok(Ok)`), an exception object to raise again with its reference
    /// (`Ok(Err)`), `Halt` (`Err(None)`), or a fatal error.
    pub(super) fn pas_error(
        &mut self,
        e: PasError,
        ext: Option<usize>,
    ) -> Result<Result<RtError, Slot>, Option<String>> {
        let unit = ext.map(|i| self.module.exts[i].unit);
        match e {
            PasError::Raise {
                class,
                message,
                extra,
            } => {
                let Some(ty) = self.exception_class(&class, unit) else {
                    return Err(Some(format!(
                        "an extension raised `{class}`, which is not an exception class it can see"
                    )));
                };
                let extra = match extra {
                    ErrorExtra::Int(n) if self.heap.class_is(ty, exc::IN_OUT_ERROR) => {
                        Extra::Int(n)
                    }
                    ErrorExtra::Str(s) if self.heap.class_is(ty, exc::CONVERT_ERROR) => {
                        Extra::Str(s)
                    }
                    ErrorExtra::Host { code, kind }
                        if self.heap.class_is(ty, exc::IN_OUT_ERROR)
                            || self.heap.class_is(ty, exc::NOT_SUPPORTED) =>
                    {
                        Extra::Host { code, kind }
                    }
                    _ => Extra::None,
                };
                Ok(Ok(RtError {
                    class: ty,
                    message,
                    extra,
                }))
            }
            PasError::Pascal(r) => {
                // Only an exception object is raised again (5.3)
                let (x, rk, _) = r.raw();
                let is_exception = rk == RefKind::Object
                    && self
                        .heap
                        .obj_class(x)
                        .is_ok_and(|c| self.heap.class_is(c, exc::EXCEPTION));
                if !is_exception {
                    return Err(Some(
                        "an extension raised a value that is not an exception object".into(),
                    ));
                }
                if r.raw().2 == TASK_EXCEPTION_TAG {
                    // Raised in a task an extension started: the trace goes on from here
                    self.rethrow_trace(x).map_err(|e| Some(e.message))?;
                }
                self.heap.add_ref(x).map_err(|e| Some(e.message))?;
                Ok(Err(x))
            }
            PasError::Halt => Err(None),
            PasError::Fatal { message } => {
                // The function's name after the message, as the unit declares it (5.3)
                let text = match ext {
                    Some(i) => {
                        let f = &self.module.exts[i];
                        let unit = &self.module.ext_units[f.unit as usize].name;
                        format!("{message} (in `{unit}.{}`)", f.name)
                    }
                    None => message,
                };
                self.ext.raised_fatal = Some(text.clone());
                Err(Some(text))
            }
        }
    }

    /// The exception class an extension names: a class of its unit, a built-in exception class,
    /// or a standard library exception the VM raises (`docs/spec/extensions.md` 5.3).
    fn exception_class(&self, name: &str, unit: Option<u32>) -> Option<u32> {
        let builtin = bytecode::builtin_types()
            .iter()
            .position(|t| t.kind == bytecode::TYPE_CLASS && t.name.eq_ignore_ascii_case(name))
            .map(|i| i as u32);
        let own = unit.and_then(|u| {
            let full = format!("{}.{name}", self.module.ext_units.get(u as usize)?.name);
            self.module
                .types
                .iter()
                .position(|t| t.kind == bytecode::TYPE_CLASS && t.name.eq_ignore_ascii_case(&full))
                .map(|i| bytecode::FIRST_TYPE_INDEX + i as u32)
        });
        // The classes of the standard library the VM raises, by their declared name
        // (`docs/spec/exceptions.md` 2.4)
        let stdlib = || {
            bytecode::STDLIB_EXCEPTIONS
                .iter()
                .position(|full| {
                    full.rsplit('.')
                        .next()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                })
                .and_then(|k| self.heap.stdlib_exception(k))
        };
        own.or(builtin)
            .or_else(stdlib)
            .filter(|ty| self.heap.class_is(*ty, exc::EXCEPTION))
    }

    /// Lets go of the references Rust let go of (`docs/design/extensions.md` 3.9).
    pub(super) fn drain_ext_queue(&mut self) -> Result<(), heap::BadRef> {
        while !self.ext.queue.is_taken() {
            // What a prebuilt extension let go of: it may let go of references in turn
            for f in self.ext.queue.take_foreign() {
                self.with_context(f);
            }
            // The futures first: the exceptions they never gave out are queued after them
            for t in self.ext.queue.take_tasks() {
                self.task_call_dropped(t)?;
            }
            for (r, _) in self.ext.queue.take() {
                self.heap.release(r)?;
            }
        }
        Ok(())
    }

    /// The future of a task an extension started was dropped (`docs/spec/extensions.md` 5.7):
    /// the task is canceled if it runs and `spawn_call` started it; if it finished, an exception
    /// the future never gave out is warned of (W0030). A task that finishes later is looked at
    /// when it does ([`Isolate::ext_task_end`]).
    fn task_call_dropped(&mut self, t: DroppedTask) -> Result<(), heap::BadRef> {
        if !t.done {
            if t.cancel {
                self.cancel_task(t.id);
            }
            return Ok(());
        }
        let x = self.unretrieved_of(t.unread)?;
        self.task_unretrieved(t.id, x)
    }

    /// The exception `x` a task ended with, if W0030 warns of it: not `nil`, and not an
    /// `ECanceledError` (`docs/spec/tasks.md` 10.2).
    fn unretrieved_of(&self, x: Slot) -> Result<Slot, heap::BadRef> {
        if x == 0 {
            return Ok(0);
        }
        let canceled = self.stdlib_class(exc::CANCELED)?;
        let class = self.heap.obj_class(x).map_err(|_| heap::BadRef {
            message: format!("the exception {x} of a task is not an object"),
        })?;
        Ok(if self.heap.class_is(class, canceled) {
            0
        } else {
            x
        })
    }

    /// `ctx.spawn_call` / `ctx.spawn_detached` (`docs/spec/extensions.md` 5.7): a task that
    /// calls `f` with `args`, under the running task's scope unless `detached`
    /// (`docs/spec/tasks.md` 5.1). The arguments are made Pascal values now, held by the task;
    /// they are laid out in its registers when it first runs ([`Isolate::ext_task_args`]).
    fn spawn_call(
        &mut self,
        f: &PasRef,
        args: Vec<Value>,
        detached: bool,
    ) -> Result<TaskCall, PasError> {
        if self.ext.halting {
            // A callback ran `Halt`: no task starts before the call returns (5.2)
            return Err(PasError::Halt);
        }
        let (v, _, tag) = f.raw();
        let module = Arc::clone(&self.module);
        let Some(sig) = callable_sig(&module, tag) else {
            return Err(PasError::invalid_operation(NOT_CALLABLE_ARG));
        };
        let (slots, owned) = self.callback_args(args, sig)?;
        let parent = if detached { 0 } else { -1 };
        // The release form of where the task was started (the function alone): the VM does not
        // know how the program was built (`docs/spec/tasks.md` 10.2)
        let id = match self.spawn_task(v, parent, false) {
            Ok(id) => id,
            Err(e) => {
                self.release_slots(&owned);
                return Err(self.rt_to_pas(e));
            }
        };
        let shared = TaskShared::new(id, Rc::clone(&self.ext.queue));
        self.ext.spawned.insert(
            id,
            Spawned {
                shared: Rc::clone(&shared),
                tag,
                args: slots,
                owned,
                exit: None,
            },
        );
        self.sched.call_wait.spawned.push(id);
        Ok(TaskCall::started(shared, !detached))
    }

    /// Whether a task an extension started has not finished.
    pub(super) fn ext_spawned_live(&self) -> bool {
        !self.ext.spawned.is_empty()
    }

    /// The running task's host call was polled and is not done: the tasks its call started that
    /// its future waits for now (polled with the task's `Waker`) are the tasks it waits for
    /// (`docs/spec/tasks.md` 9; [`HostWait::awaits`](super::task::HostWait)). While one of them
    /// runs, the call does not count as a wait for something outside the isolate.
    pub(super) fn note_awaited(&mut self) {
        let spawns = |w: &super::task::HostWait| !w.spawned.is_empty();
        if !self.task.cold.host_wait.as_deref().is_some_and(spawns) {
            return;
        }
        let waker = &self.waker_of_call();
        let spawned = &self.ext.spawned;
        let w = self.task.cold.host_wait.as_mut().expect("seen above");
        // The tasks that finished are let go of
        w.spawned.retain(|id| spawned.contains_key(id));
        w.awaits.clear();
        w.awaits.extend(
            w.spawned
                .iter()
                .copied()
                .filter(|id| spawned.get(id).is_some_and(|s| s.shared.awaited_by(waker))),
        );
    }

    /// The running task first runs: the number of arguments its procedure takes, laid out in its
    /// registers after the boundary's if an extension started it (0 otherwise; `task.rs`).
    pub(super) fn ext_task_args(&mut self) -> Result<usize, RtError> {
        if self.ext.spawned.is_empty() {
            return Ok(0);
        }
        let Some(s) = self.ext.spawned.get_mut(&self.sched.current) else {
            return Ok(0);
        };
        let args = std::mem::take(&mut s.args);
        let at = TASK_REGS as usize + 1;
        self.grow_regs(at + args.len())?;
        self.task.regs[at..at + args.len()].copy_from_slice(&args);
        Ok(args.len())
    }

    /// The exception `x` (whose reference this takes) reached the boundary frame of the running
    /// task: it goes to the future of a task an extension started, and is let go of otherwise
    /// (`docs/spec/tasks.md` 4).
    pub(super) fn ext_task_raised(&mut self, x: Slot) -> Result<(), heap::BadRef> {
        let Some(s) = self.ext.spawned.get_mut(&self.sched.current) else {
            return self.heap.release(x);
        };
        match s.exit.replace(Exit::Exception(x)) {
            Some(Exit::Exception(old)) => self.heap.release(old),
            _ => Ok(()),
        }
    }

    /// `Halt` reached the boundary frame of the running task: the future of a task an extension
    /// started gives out [`PasError::Halt`].
    pub(super) fn ext_task_halted(&mut self) {
        if let Some(s) = self.ext.spawned.get_mut(&self.sched.current) {
            s.exit.get_or_insert(Exit::Halt);
        }
    }

    /// The running task ends, its boundary frame taken off: the result of a task an extension
    /// started goes to its future (its return value, in the register after the boundary's, or how
    /// it ended otherwise), and the arguments it held are let go of. When the future was dropped,
    /// an exception never read is warned of (W0030).
    pub(super) fn ext_task_end(&mut self) -> Result<(), heap::BadRef> {
        if self.ext.spawned.is_empty() {
            return Ok(());
        }
        let id = self.sched.current;
        let Some(s) = self.ext.spawned.remove(&id) else {
            return Ok(());
        };
        let r = self
            .task
            .regs
            .get_mut(TASK_REGS as usize)
            .map_or(0, std::mem::take);
        self.release_slots(&s.owned);
        let result = match s.exit {
            Some(Exit::Exception(x)) => Err(PasError::Pascal(PasRef::from_raw(
                x,
                RefKind::Object,
                TASK_EXCEPTION_TAG,
                Rc::clone(&self.ext.queue),
            ))),
            Some(Exit::Halt) => Err(PasError::Halt),
            None => {
                let module = Arc::clone(&self.module);
                let sig = callable_sig(&module, s.tag).expect("checked when the task started");
                self.callback_result(r, sig)
            }
        };
        if let Some(m) = self.ext.fatal.take() {
            return Err(heap::BadRef { message: m });
        }
        if s.shared.is_dropped() {
            let unread = match &result {
                Err(PasError::Pascal(x)) => x.raw().0,
                _ => 0,
            };
            let x = self.unretrieved_of(unread)?;
            self.task_unretrieved(id, x)?;
            // Its references are let go of by the VM's next drain
            drop(result);
        } else {
            s.shared.complete(result);
        }
        Ok(())
    }

    /// The arguments `args` of a call of a callable value of the signature `sig`, made Pascal
    /// values: all of them, and the managed ones, which the caller holds and lets go of after
    /// the call.
    fn callback_args(
        &mut self,
        args: Vec<Value>,
        sig: &ExtSig,
    ) -> Result<(Vec<Slot>, Vec<Slot>), PasError> {
        if args.len() != sig.params.len() {
            return Err(PasError::argument(format!(
                "the callback takes {} arguments, {} given",
                sig.params.len(),
                args.len()
            )));
        }
        let mut slots = Vec::with_capacity(args.len());
        let mut owned = Vec::new();
        for ((a, k), r) in args.into_iter().zip(&sig.params).zip(&sig.ranges) {
            match self.ext_value_slot(a, *k, bytecode::NONE_INDEX, *r, "a callback") {
                Ok(s) => {
                    slots.push(s);
                    if matches!(*k, ext_kind::STRING | ext_kind::UTF8 | ext_kind::OBJECT) {
                        owned.push(s);
                    }
                }
                Err(e) => {
                    self.release_slots(&owned);
                    return Err(self.value_fail_to_pas(e));
                }
            }
        }
        Ok((slots, owned))
    }

    /// Calls the Pascal callable value `f` with `args` from inside an extension function
    /// (`docs/spec/extensions.md` 5.2): pushes a boundary frame, enters the callable above it,
    /// and runs the execution loop until it returns to the boundary.
    fn call_back(&mut self, f: &PasRef, args: Vec<Value>) -> Result<Value, PasError> {
        if self.ext.halting {
            // A callback ran `Halt`: no more Pascal runs before the call returns (5.2)
            return Err(PasError::Halt);
        }
        let (v, _, tag) = f.raw();
        let module = Arc::clone(&self.module);
        let Some(sig) = callable_sig(&module, tag) else {
            return Err(PasError::invalid_operation(NOT_CALLABLE_ARG));
        };
        if self.ext.depth >= MAX_CALLBACK_DEPTH {
            return Err(PasError::new(
                "EStackOverflow",
                format!("callbacks from extensions nested more than {MAX_CALLBACK_DEPTH} deep"),
            ));
        }
        if !self.ext.log.is_empty() {
            // Before the callback, as the function wrote them before it called
            self.write_logs_in_call();
            if self.ext.halting {
                return Err(PasError::Halt);
            }
        }
        let (slots, owned) = self.callback_args(args, sig)?;
        // The boundary frame after the top frame's registers: its first register takes the
        // result (and the closure or `Self`), the arguments follow
        let n = slots.len();
        let base = self.frame_top();
        if let Err(e) = self.grow_regs(base + 1 + n) {
            self.release_slots(&owned);
            return Err(self.rt_to_pas(e));
        }
        self.task.regs[base + 1..base + 1 + n].copy_from_slice(&slots);
        self.task.regs[base] = 0;
        let depth = self.task.frames.len();
        self.task.frames.push(Frame {
            func: CALLBACK_FN,
            base: base as u32,
            pc: 0,
            ret_reg: (1 + n) as u32,
        });
        self.ext.depth += 1;
        let entered = self.enter_callable(v, base, n);
        let ended = match entered {
            Step::Continue => self.run_nested(depth),
            step => self.nested_step(step, depth),
        };
        self.ext.depth -= 1;
        let result = std::mem::take(&mut self.task.regs[base]);
        // The boundary frame is on top again (or the run ended with an internal error)
        if self.task.frames.len() > depth {
            self.task.frames.truncate(depth);
        }
        self.release_slots(&owned);
        if let Err(m) = ended {
            self.ext.fatal.borrow_mut().get_or_insert(m);
            return Err(PasError::Halt);
        }
        match self.ext.exit.take() {
            Some(Exit::Exception(x)) => Err(PasError::Pascal(PasRef::from_raw(
                x,
                RefKind::Object,
                0,
                Rc::clone(&self.ext.queue),
            ))),
            Some(Exit::Halt) => {
                self.ext.halting = true;
                Err(PasError::Halt)
            }
            None => self.callback_result(result, sig),
        }
    }

    /// Runs the routine entered above the boundary frame at `depth` until it returns, as a callback
    /// without a result; how it ends goes with the function's call.
    pub(super) fn run_nested_call(&mut self, depth: usize) {
        self.ext.depth += 1;
        let ended = self.run_nested(depth);
        self.ext.depth -= 1;
        self.task.frames.truncate(depth);
        if let Err(m) = ended {
            self.ext.fatal.borrow_mut().get_or_insert(m);
            self.ext.halting = true;
        }
        match self.ext.exit.take() {
            // The routine keeps the exceptions of the handler
            Some(Exit::Exception(x)) => self.release_slots(&[x]),
            Some(Exit::Halt) => self.ext.halting = true,
            None => {}
        }
    }

    /// The number of callbacks from extensions running.
    pub(super) fn ext_depth(&self) -> u32 {
        self.ext.depth
    }

    /// The first register after the top frame's (`docs/design/vm.md` 3.14: past its window).
    pub(super) fn frame_top(&self) -> usize {
        self.task.frames.last().map_or(0, |fr| {
            let regs = self.frame_regs(fr);
            super::frame_end(fr.base as usize, regs)
        })
    }

    /// The number of registers of a frame: its function's, or those of the destruction
    /// procedure or of a callback's boundary.
    pub(super) fn frame_regs(&self, fr: &Frame) -> usize {
        match fr.func {
            super::DTOR_FN => super::destroy::DTOR_REGS,
            CALLBACK_FN | super::TASK_FN => fr.ret_reg as usize,
            f => self.module.funcs[f as usize].regs as usize,
        }
    }

    /// Lets go of the values a callback's boundary frame held.
    fn release_slots(&mut self, slots: &[Slot]) {
        for s in slots {
            if let Err(e) = self.heap.release(*s) {
                self.ext.fatal.borrow_mut().get_or_insert(e.message);
            }
        }
    }

    /// Enters the callable value `v` above the boundary frame at `base` with the `n` arguments
    /// from `base + 1` (as `CallClosure` does; `docs/spec/objects.md` 14.9).
    pub(super) fn enter_callable(&mut self, v: Slot, base: usize, n: usize) -> Step {
        if v == 0 {
            return Step::Error(rt(exc::ACCESS_VIOLATION, super::NIL_ACCESS));
        }
        let c = match self.heap.callable(v) {
            Ok(c) => c,
            Err(e) => return Step::Fatal(e.message),
        };
        let module = Arc::clone(&self.module);
        let params = |f: u32| module.funcs.get(f as usize).map(|f| f.params as usize);
        let mut budget = u32::MAX;
        let (args, counted) = match c.kind {
            heap::CallableKind::Closure => {
                self.task.regs[base] = v;
                (base, false)
            }
            heap::CallableKind::Routine => (base + 1, false),
            heap::CallableKind::Method | heap::CallableKind::ClassMethod => {
                if c.kind == heap::CallableKind::ClassMethod {
                    self.task.regs[base] = c.target;
                    (base, false)
                } else {
                    let h = match self.heap.weak_target(c.target) {
                        Ok(h) => h,
                        Err(e) => return super::RefError::from(e).into_step(),
                    };
                    if h == 0 {
                        return Step::Error(rt(exc::ACCESS_VIOLATION, super::FREED_ACCESS));
                    }
                    let counted = match self.heap.obj_counted(h) {
                        Ok(k) => k,
                        Err(e) => return super::RefError::from(e).into_step(),
                    };
                    if counted && let Err(e) = self.heap.add_ref(h) {
                        return Step::Fatal(e.message);
                    }
                    self.task.regs[base] = h;
                    (base, counted)
                }
            }
        };
        // The function takes the arguments laid out, after the closure or `Self` if it takes one
        let lead = usize::from(args == base);
        if c.func >= bytecode::VMT_BUILTIN || params(c.func) != Some(lead + n) {
            if counted {
                let s = std::mem::take(&mut self.task.regs[base]);
                if let Err(e) = self.heap.release(s) {
                    return Step::Fatal(e.message);
                }
            }
            return Step::Error(rt(
                exc::INVALID_OPERATION,
                "the callback does not take the arguments of its signature",
            ));
        }
        self.enter_call(c.func, args, base as u32, counted, 0, &mut budget)
    }

    /// Runs the execution loop of a callback until it returns to the boundary frame at frame
    /// depth `depth` (`Err`: an internal error).
    fn run_nested(&mut self, depth: usize) -> Result<(), String> {
        loop {
            // The budget does not apply inside a callback: it cannot give control back
            let mut budget = u32::MAX;
            let step = self.run_loop(&mut budget);
            match self.nested_step(step, depth) {
                Ok(()) if self.at_boundary(depth) => return Ok(()),
                Ok(()) => {}
                Err(m) => return Err(m),
            }
        }
    }

    /// Whether the boundary frame of the callback at `depth` is on top, with no job left for it.
    fn at_boundary(&self, depth: usize) -> bool {
        self.task.frames.len() == depth + 1
            && self
                .heap
                .top_job()
                .is_none_or(|(_, d)| (d as usize) < depth + 1)
    }

    /// Handles a step of a callback's loop as `run` does, the boundary taking the place of the
    /// end of the program.
    fn nested_step(&mut self, step: Step, depth: usize) -> Result<(), String> {
        let step = match step {
            Step::LogsWritten => self.logs_written(),
            step => step,
        };
        let done = match step {
            Step::Continue | Step::Boundary | Step::Entered => None,
            Step::LogsWritten => return Err("the routine of the log ended twice".into()),
            Step::Error(e) => match self.exception_of(e) {
                Ok(x) => self.throw_after_releases(x),
                Err(b) => return Err(b.message),
            },
            Step::Throw(x) => self.throw_after_releases(x),
            Step::Halt(from) => {
                if self.heap.job_open() {
                    let pc = self.task.frames.last().map_or(0, |f| f.pc);
                    self.stamp_instr(pc);
                }
                self.halt(from)
            }
            Step::Fatal(m) => return Err(m),
            Step::Waiting => return Err(WAIT_IN_CALLBACK.to_string()),
            Step::Finished(_) | Step::Done(_) => {
                return Err("the program ended inside a callback".to_string());
            }
        };
        match done {
            None => {}
            Some(super::RunOutcome::Fatal(e)) => return Err(e.message),
            Some(_) => return Err("the program ended inside a callback".to_string()),
        }
        if self.task.frames.len() <= depth {
            return Err("a callback left its boundary frame".to_string());
        }
        Ok(())
    }

    /// The boundary frame of a callback is reached by the unwinding of the exception `x`
    /// (`Unwound::Caught`: the callback's call fails with it).
    pub(super) fn callback_unwound(&mut self, x: Slot) -> Unwound {
        self.ext.exit = Some(Exit::Exception(x));
        Unwound::Caught
    }

    /// The boundary frame of a callback is reached by `Halt`: the extension function's call goes
    /// on with it once it returns.
    pub(super) fn callback_halted(&mut self) {
        self.ext.exit = Some(Exit::Halt);
    }

    /// The result of a callback in its register, as the value of its signature's kind (a
    /// managed value's reference moves to the value, or is let go of once copied).
    fn callback_result(&mut self, r: Slot, sig: &ExtSig) -> Result<Value, PasError> {
        let v = match sig.ret {
            ext_kind::NONE => Value::Nothing,
            ext_kind::INT => Value::Int(r),
            ext_kind::SINGLE => Value::Float(f64::from(slot_f32(r))),
            ext_kind::DOUBLE => Value::Float(slot_f64(r)),
            ext_kind::STRING => {
                let units = match self.heap.get(r).and_then(|s| {
                    s.units().map_err(|_| heap::BadRef {
                        message: "out of memory".into(),
                    })
                }) {
                    Ok(u) => u,
                    Err(e) => return Err(self.fatal_pas(e.message)),
                };
                self.release_slots(&[r]);
                Value::PasString(puy_ext::PasString::from_utf16(units))
            }
            ext_kind::UTF8 => {
                let text = match self.heap.get_u8(r) {
                    Ok(b) => String::from_utf8_lossy(b).into_owned(),
                    Err(e) => return Err(self.fatal_pas(e.message)),
                };
                self.release_slots(&[r]);
                Value::Str(text)
            }
            ext_kind::OBJECT if r == 0 => Value::Nil,
            ext_kind::OBJECT => Value::Ref(PasRef::from_raw(
                r,
                RefKind::Object,
                0,
                Rc::clone(&self.ext.queue),
            )),
            _ => return Err(self.fatal_pas("a callback of an unknown result kind".into())),
        };
        Ok(v)
    }

    /// An internal error inside an extension's call: the call ends with it.
    fn fatal_pas(&mut self, message: String) -> PasError {
        self.ext.fatal.borrow_mut().get_or_insert(message);
        PasError::Halt
    }

    /// A runtime error as the failure of a call back into Pascal: the exception object, made as
    /// the VM makes those it raises.
    fn rt_to_pas(&mut self, e: RtError) -> PasError {
        match self.exception_of(e) {
            Ok(x) => PasError::Pascal(PasRef::from_raw(
                x,
                RefKind::Object,
                0,
                Rc::clone(&self.ext.queue),
            )),
            Err(b) => self.fatal_pas(b.message),
        }
    }

    fn value_fail_to_pas(&mut self, e: ValueFail) -> PasError {
        match e {
            ValueFail::Rt(e) => self.rt_to_pas(e),
            ValueFail::Fatal(m) => self.fatal_pas(m),
        }
    }
}
