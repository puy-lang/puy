//! The API for writing Puy extensions in Rust: functions and classes whose bodies are Rust,
//! declared to Pascal in a unit (requirements §6; design: `docs/design/extensions.md`).
//!
//! An extension publishes one registration table, an [`Extension`]: the unit's Pascal
//! declarations (its `interface` part; routines marked `native` have their bodies here) and the
//! Rust functions that are those bodies. A runtime gathers the extensions it carries into an
//! [`ExtensionSet`] and hands it to the compiler (which reads the unit's declarations) and to the
//! isolate (which binds the functions by name).
//!
//! The VM's own types never show here: a function reads its arguments and calls back into Pascal
//! through [`CallCtx`], which the VM implements ([`Vm`]), and gives back an owned [`Value`] or a
//! [`PasError`]. Like `puy-host`, this crate does no I/O and builds for both wasm32 targets;
//! an extension that needs the OS goes through the isolate's [`HostSet`] ([`CallCtx::host`]).
//!
//! An extension's values are not `Send`: they live in the isolate that made them.
//!
//! An extension is not written against [`Extension`] by hand: the attributes of
//! `puy-ext-macros`, re-exported here ([`pascal_module`] and the attributes it reads inside the
//! module), generate both the registration table and the unit's declarations from the Rust
//! definitions (requirements §6, the direction of declarations; `docs/spec/extensions.md`
//! chapter 7).
//!
//! ```
//! #[puy_ext::pascal_module(unit = "Demo.Sums")]
//! mod sums {
//!     use puy_ext::prelude::*;
//!
//!     /// The sum of the bytes.
//!     #[pascal_function]
//!     pub fn byte_sum(data: &[u8]) -> i64 {
//!         data.iter().map(|&b| i64::from(b)).sum()
//!     }
//! }
//!
//! assert_eq!(sums::extension().unit, "Demo.Sums");
//! assert!(sums::SOURCE.contains("function ByteSum(const Data: TArray<Byte>): Int64; native;"));
//! ```

// The generated code names this crate `::puy_ext`, here as in an extension
extern crate self as puy_ext;

use std::any::{Any, TypeId};
use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub use puy_ext_macros::{
    pascal_callback, pascal_class, pascal_const, pascal_constructor, pascal_enum, pascal_exception,
    pascal_function, pascal_methods, pascal_module, pascal_record,
};
pub use puy_host::{
    Absent, BenchTimer, BorrowedOsHandle, ByteStream, CONTAINERS_UNSUPPORTED, CancelMode,
    Capability, Child, ClientVerification, Clock, Console, ContainerChange, EnterNamespaces,
    ExitStatus, File, FileTimes, FileType, HostError, HostErrorKind, HostFuture, HostSet, IdRange,
    IoBackend, KillHow, LinuxStart, LocalZone, MAX_UNIX_SOCKET_PATH, MemoryStats, MountTarget,
    NamedPipeListener, Namespace, NetworkInterface, OpenOptions, OpenedProcess, OsHandlePin,
    OsHandleSource, OwnedOsHandle, PipeNamespace, PollHandle, PollSets, PollSource, ProcessDetails,
    ProcessUnavailable, RawMode, Readiness, SeekFrom, ServerVerification, SharedBytes, Signal,
    SignalWatch, SilentSignalWatch, SocketOption, SocketOptionValue, SpawnSpec, SpawnUser,
    StdStream, StdioSpec, TcpListener, TcpStream, TestRunner, TlsFailure, TlsHost, TlsTrustInfo,
    TlsTrustReplace, TlsTrustSettings, TlsVerifyError, UdpSocket, UnixListener, UnixStream,
};
pub use puy_host::{DirReader, DirScope, FileLock, Metadata, ScopeLinks, TreeDeletion};
pub use puy_host::{
    IsolateSection, LoggingSection, ProcessSection, RUNTIME_INFO_SCHEMA_VERSION, RuntimeInfo,
    RuntimeSection, RuntimeSetting, RuntimeSettings, SHUTDOWN_GRACE_SETTING, SettingSource,
    TlsSection, byte_count, grace_millis,
};
pub use puy_host::{ResourceGzip, ResourceInfo, Resources, check_resource_name, hex};
// The host's own WebSocket client (the browser's; `docs/design/wasm.md` 4.7)
pub use puy_host::{WebSocketClient, WebSocketConnection, WebSocketEvent};

/// Runs the closure, whose allocations may be refused without ending the process
/// (`docs/design/host-interface.md` 3.8). For the standard library; not part of the extension
/// API (the mark of a shared library is not the one the runtime's allocator reads).
#[doc(hidden)]
pub use puy_host::alloc::fallible;

mod env;
pub use env::{EnvTable, check_env_var, is_env_name, same_env_name};

mod log;
pub use log::{LogField, LogFields, LogLevel, LogRecord, LogValue};

#[cfg(not(feature = "shared"))]
mod trace;
#[cfg(not(feature = "shared"))]
#[doc(hidden)]
pub use trace::{TraceKind, TraceRecord};

pub mod os_handle;
pub use os_handle::{OsHandle, OsHandleRef};

#[doc(hidden)]
pub mod copy;
mod numbers;
#[doc(hidden)]
pub use numbers::{Number, NumberSlice, Numbers};

#[doc(hidden)]
pub mod scan;

mod files;
#[doc(hidden)]
pub use files::{FILES_UNIT, FileOp, Request as FileRequest};
pub use files::{FileCall, FileEntry, FileInfo, FileKind, FileMode, FileTime, Files, OpenFile};

mod export;
#[doc(hidden)]
#[cfg(feature = "shared")]
pub mod shared;

/// What an extension module uses: `use puy_ext::prelude::*;`.
pub mod prelude {
    pub use crate::{
        AbandonToken, CallCtx, CancelMode, FileMode, Files, LogFields, LogLevel, LogRecord,
        OpenFile, PasChar, PasError, PasFn, PasObj, PasRef, PasStr, PasString, PascalException,
        TaskCall, Tasks, Utf8String, Value, pascal_callback, pascal_class, pascal_const,
        pascal_constructor, pascal_enum, pascal_exception, pascal_function, pascal_methods,
        pascal_module, pascal_record,
    };
}

// ---- The registration table ----

/// The registration table of an extension: one unit (`docs/design/extensions.md` 2, 3.2).
#[derive(Debug)]
pub struct Extension {
    /// The unit's name (`Puy.Zip`).
    pub unit: &'static str,
    /// The source of the unit: its heading, the `interface` part with the declarations, and an
    /// `implementation` part that writes no body for a `native` routine.
    pub source: &'static str,
    /// The fingerprint of `source` ([`fingerprint`]). The compiler writes it into the module, and
    /// the isolate refuses a module whose fingerprint differs (F0007).
    pub fingerprint: u64,
    /// The bodies of the unit's `native` routines.
    pub functions: &'static [Function],
    /// The classes whose instances hold a Rust value.
    pub classes: &'static [Class],
    /// The capabilities of the OS the extension uses directly, outside the host interface
    /// (requirements §6, the declaration of capabilities). Empty for one that only goes through
    /// [`HostSet`].
    pub capabilities: &'static [&'static str],
}

/// The body of a `native` routine.
#[derive(Debug, Clone, Copy)]
pub struct Function {
    /// The routine's name as the unit declares it: `Crc32`, or `TZipArchive.EntryCount` for a
    /// method (compared ignoring ASCII case, as Pascal names are).
    pub name: &'static str,
    pub body: Body,
    /// What a deadline or cancellation does to a suspendable call (recorded only, until M5c).
    pub cancel: CancelMode,
    /// Whether the warning of a long operation watches a wait of the call (W0029,
    /// `docs/spec/tasks.md` 5.5): `false` for a function that waits for a peer or an event, which
    /// may wait long as it should (`docs/spec/extensions.md` 7.5).
    pub watch: bool,
    /// The function of the C ABI that calls the body, and whether the body may call back into
    /// Pascal (`docs/spec/c-abi.md` 3.2): the attributes give it.
    #[cfg(feature = "shared")]
    #[doc(hidden)]
    pub shared: Option<(puy_ext_abi::PuyFunction, bool)>,
}

impl Function {
    /// A synchronous function.
    pub const fn sync(name: &'static str, f: SyncFn) -> Function {
        Function {
            name,
            body: Body::Sync(f),
            cancel: CancelMode::Drop,
            watch: true,
            #[cfg(feature = "shared")]
            shared: None,
        }
    }

    /// A suspendable function, cancelled as `cancel` says.
    pub const fn suspendable(name: &'static str, f: AsyncFn, cancel: CancelMode) -> Function {
        Function {
            name,
            body: Body::Async(f),
            cancel,
            watch: true,
            #[cfg(feature = "shared")]
            shared: None,
        }
    }

    /// The function with its waits left out of the warning of a long operation (`watch =
    /// false`).
    pub const fn unwatched(self) -> Function {
        Function {
            watch: false,
            ..self
        }
    }
}

/// How a `native` routine runs (requirements §4.3).
#[derive(Clone, Copy)]
pub enum Body {
    /// Synchronous: runs to its end in the call.
    Sync(SyncFn),
    /// Suspendable: reads its arguments in the call and gives back the work to wait for, which
    /// the task waits on when it is not done at once.
    Async(AsyncFn),
    /// A function of a prebuilt extension, which a runtime loaded from a shared library
    /// (`docs/spec/c-abi.md`): it carries which function that is. Not for an extension to use.
    #[doc(hidden)]
    Foreign(&'static ForeignBody),
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Body::Sync(_) => "Sync",
            Body::Async(_) => "Async",
            Body::Foreign(_) => "Foreign",
        })
    }
}

/// The body of a synchronous function.
pub type SyncFn = fn(&mut CallCtx<'_>) -> Result<Value, PasError>;
/// The start of a suspendable function: it takes what it needs of the arguments (the future
/// outlives the call, so it cannot borrow them) and returns the future.
pub type AsyncFn = fn(&mut CallCtx<'_>) -> Result<ExtFuture, PasError>;
/// The work a suspendable function gives back.
pub type ExtFuture = Pin<Box<dyn Future<Output = Result<Value, PasError>> + 'static>>;

/// The body of a function that is not Rust's ([`Body::Foreign`]). Behind a struct, so that the
/// reference to it is one word and a [`Body`] stays as small as with a function pointer.
#[doc(hidden)]
pub struct ForeignBody(pub Box<dyn ForeignCall>);

/// Calls a function on the other side of an ABI: the runtime that loaded the function implements
/// it, and the VM knows no more of it.
#[doc(hidden)]
pub trait ForeignCall: Send + Sync {
    fn call(&self, ctx: &mut CallCtx<'_>) -> Result<ForeignOutcome, PasError>;
}

/// How a foreign function came back, when it did not fail.
#[doc(hidden)]
pub enum ForeignOutcome {
    Done(Value),
    /// The task waits for this.
    Waits(Box<dyn ForeignWait>),
}

/// The work a foreign function waits for. Unlike an [`ExtFuture`], it sees the isolate when it is
/// polled (its clock, its environment variables); the context has no arguments then. Dropped
/// when it is done or given up.
#[doc(hidden)]
pub trait ForeignWait {
    fn poll(
        &mut self,
        ctx: &mut CallCtx<'_>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<Value, PasError>>;
    /// The call was abandoned (`docs/spec/tasks.md` 5.4): called once, and it is polled on.
    fn abandoned(&mut self, ctx: &mut CallCtx<'_>);
}

/// What the runtime keeps for one isolate of a library it loaded.
#[doc(hidden)]
pub trait ForeignState: Any {
    /// The isolate ends: called once, after the waits of the library were dropped and the
    /// instances of its classes released (`docs/spec/c-abi.md` 3.3).
    fn end(self: Rc<Self>, ctx: &mut CallCtx<'_>);
}

/// The states of the libraries whose functions an isolate called, by the library's number.
#[doc(hidden)]
#[derive(Default)]
pub struct ForeignStates(Vec<(usize, Rc<dyn ForeignState>)>);

impl ForeignStates {
    pub fn get(&self, library: usize) -> Option<&Rc<dyn ForeignState>> {
        self.0.iter().find(|(l, _)| *l == library).map(|(_, s)| s)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rc<dyn ForeignState>> {
        self.0.iter().map(|(_, s)| s)
    }

    pub fn insert(&mut self, library: usize, state: Rc<dyn ForeignState>) {
        debug_assert!(self.get(library).is_none(), "one state for a library");
        self.0.push((library, state));
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A class of a prebuilt extension: the number of its library, and its number there.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForeignClass {
    pub library: usize,
    pub class: u64,
}

/// What an instance of a class of a prebuilt extension holds, in the place of the `RefCell` of a
/// static one.
#[doc(hidden)]
pub struct ForeignInstance {
    pub class: ForeignClass,
    /// The runtime's own; dropped with the last reference to the instance.
    pub value: Box<dyn Any>,
}

/// Work that takes the isolate, of something dropped where the isolate could not be reached
/// ([`ReleaseQueue::push_foreign`]).
#[doc(hidden)]
pub type ForeignDrop = Box<dyn FnOnce(&mut CallCtx<'_>)>;

/// An instance or a callable value as a foreign function is given it
/// ([`CallCtx::arg_reference`]).
#[doc(hidden)]
pub struct ReferenceArg {
    pub reference: PasRef,
    /// What an instance of an extension class holds.
    pub value: Option<Rc<dyn Any>>,
}

/// An argument as a foreign function is given it ([`CallCtx::arg_view`]), by the kind of its
/// declaration (`docs/spec/extensions.md` 3).
#[doc(hidden)]
#[derive(Debug)]
pub enum ArgView<'a> {
    Int(i64),
    Float(f64),
    Str(PasStr<'a>),
    /// A `UTF8String`.
    Utf8(&'a str),
    Bytes(&'a [u8]),
    /// A dynamic array of numbers, as the VM holds it.
    Numbers(NumberSlice<'a>),
    /// A record or another dynamic array, copied. The arrays of numbers in it are
    /// [`Value::Numbers`].
    Copied(Value),
    /// An instance or a callable value that is `nil`.
    Nil,
    /// An instance or a callable value ([`CallCtx::arg_reference`]).
    Reference,
}

/// A class whose instances hold a Rust value of one type (`docs/design/extensions.md` 3.4).
#[derive(Debug, Clone, Copy)]
pub struct Class {
    /// The class's name as the unit declares it (`TZipArchive`).
    pub name: &'static str,
    /// What its instances hold.
    pub holds: ClassValue,
}

/// What the instances of a class hold.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub enum ClassValue {
    /// A Rust value, in the type this gives.
    Rust(fn() -> TypeId),
    /// A pointer of a prebuilt extension ([`ForeignInstance`]).
    Foreign(ForeignClass),
}

impl Class {
    /// The class `name` whose instances hold a `T`.
    pub const fn of<T: 'static>(name: &'static str) -> Class {
        Class {
            name,
            holds: ClassValue::Rust(cell_type_id::<T>),
        }
    }

    /// Whether `value` is what an instance of the class holds.
    #[doc(hidden)]
    pub fn takes(&self, value: &dyn Any) -> bool {
        match self.holds {
            ClassValue::Rust(type_id) => value.type_id() == type_id(),
            ClassValue::Foreign(class) => value
                .downcast_ref::<ForeignInstance>()
                .is_some_and(|i| i.class == class),
        }
    }
}

/// The type the instances of a class hold their value in ([`Value::object`]).
fn cell_type_id<T: 'static>() -> TypeId {
    TypeId::of::<RefCell<T>>()
}

/// The fingerprint of a unit's source (64-bit FNV-1a of its bytes): a `const fn`, so that the
/// registration table is a `static`.
pub const fn fingerprint(source: &str) -> u64 {
    let bytes = source.as_bytes();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}

/// The extensions a runtime carries (`docs/design/extensions.md` 2).
#[derive(Clone, Default)]
pub struct ExtensionSet {
    list: Vec<Registration>,
}

#[derive(Clone)]
struct Registration {
    extension: &'static Extension,
    internal: bool,
}

impl ExtensionSet {
    /// A set without extensions.
    pub fn new() -> ExtensionSet {
        ExtensionSet::default()
    }

    /// Adds an extension. A unit of the same name that is already in the set stays and the new
    /// one is not added (the first registration wins).
    pub fn add(&mut self, ext: &'static Extension) -> &mut ExtensionSet {
        self.register(ext, false)
    }

    /// Adds an internal extension. The compiler omits it from suggestions that add a `uses`.
    /// The first registration still wins.
    pub fn add_internal(&mut self, ext: &'static Extension) -> &mut ExtensionSet {
        self.register(ext, true)
    }

    fn register(&mut self, extension: &'static Extension, internal: bool) -> &mut ExtensionSet {
        if self.registration(extension.unit).is_none() {
            self.list.push(Registration {
                extension,
                internal,
            });
        }
        self
    }

    /// The set with `ext` added.
    pub fn with(mut self, ext: &'static Extension) -> ExtensionSet {
        self.add(ext);
        self
    }

    /// The extension of the unit `unit` (compared ignoring ASCII case).
    pub fn find(&self, unit: &str) -> Option<&'static Extension> {
        self.registration(unit).map(|entry| entry.extension)
    }

    /// Whether the unit was registered as internal (compared ignoring ASCII case).
    pub fn is_internal(&self, unit: &str) -> bool {
        self.registration(unit).is_some_and(|entry| entry.internal)
    }

    fn registration(&self, unit: &str) -> Option<&Registration> {
        self.list
            .iter()
            .find(|entry| entry.extension.unit.eq_ignore_ascii_case(unit))
    }

    pub fn iter(&self) -> impl Iterator<Item = &'static Extension> + '_ {
        self.list.iter().map(|entry| entry.extension)
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Adds the extensions of the application's extension crates after those already in the set
    /// (`docs/spec/build.md` 6.3), in the order of `crates` and of each crate's list. Returns the
    /// crate of each unit added. A crate that registers no extensions, or a unit already in the
    /// set (the standard library's or another crate's, compared ignoring ASCII case), is the
    /// message of the error; the set is then left as it was.
    pub fn add_crates(
        &mut self,
        crates: &[NativeCrate],
    ) -> Result<Vec<(&'static str, &'static str)>, String> {
        let mut set = self.clone();
        let mut owners: Vec<(&'static str, &'static str)> = Vec::new();
        for c in crates {
            if c.extensions.is_empty() {
                return Err(format!(
                    "the extension crate `{}` registers no extensions",
                    c.name
                ));
            }
            for ext in &c.extensions {
                if set.find(ext.unit).is_some() {
                    let other = match owners
                        .iter()
                        .find(|(unit, _)| unit.eq_ignore_ascii_case(ext.unit))
                    {
                        Some((_, owner)) if *owner == c.name => {
                            format!("the extension crate `{owner}` registers it twice")
                        }
                        Some((_, owner)) => {
                            format!("the extension crate `{owner}` registers it too")
                        }
                        None => "the standard library has a unit of that name".to_string(),
                    };
                    return Err(format!(
                        "the extension crate `{}` registers the unit `{}`, and {other}",
                        c.name, ext.unit
                    ));
                }
                set.add(ext);
                owners.push((ext.unit, c.name));
            }
        }
        *self = set;
        Ok(owners)
    }
}

/// An extension crate of the application, as a custom `puy` or runtime registers it
/// (`docs/spec/build.md` 6.3): its name in `[extensions]` and what its `extensions()` returns.
pub struct NativeCrate {
    pub name: &'static str,
    pub extensions: Vec<&'static Extension>,
}

impl fmt::Debug for ExtensionSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter().map(|e| e.unit)).finish()
    }
}

impl PartialEq for ExtensionSet {
    fn eq(&self, other: &Self) -> bool {
        self.list.len() == other.list.len()
            && self
                .list
                .iter()
                .zip(&other.list)
                .all(|(a, b)| a.internal == b.internal && std::ptr::eq(a.extension, b.extension))
    }
}

impl Eq for ExtensionSet {}

// ---- Strings ----

/// A Pascal `string` borrowed as the VM holds it (`docs/design/extensions.md` 3.5, D): one byte
/// per character when every character is below U+0080, UTF-16 code units otherwise. Lengths and
/// positions count UTF-16 code units, as Pascal's do.
///
/// The one-byte form is bytes, not `&str`: every byte is below 0x80, so it is valid UTF-8, but
/// handing out a `&str` would mean checking the whole string on every call (or `unsafe`).
/// [`PasStr::as_ascii`] gives the `&str` when one is needed, checking it then.
#[derive(Debug, Clone, Copy)]
pub enum PasStr<'a> {
    /// One byte per character, every byte below 0x80.
    Ascii(&'a [u8]),
    Utf16(&'a [u16]),
}

impl<'a> PasStr<'a> {
    /// The length in UTF-16 code units (`Length`).
    pub fn len(&self) -> usize {
        match self {
            PasStr::Ascii(s) => s.len(),
            PasStr::Utf16(u) => u.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The UTF-16 code unit at the 0-based position `i`.
    pub fn unit(&self, i: usize) -> Option<u16> {
        match self {
            PasStr::Ascii(s) => s.get(i).map(|&b| u16::from(b)),
            PasStr::Utf16(u) => u.get(i).copied(),
        }
    }

    /// The UTF-16 code units.
    pub fn units(&self) -> impl Iterator<Item = u16> + 'a {
        let (a, u): (&'a [u8], &'a [u16]) = match *self {
            PasStr::Ascii(s) => (s, &[]),
            PasStr::Utf16(u) => (&[], u),
        };
        a.iter().map(|&b| u16::from(b)).chain(u.iter().copied())
    }

    /// The characters; a lone surrogate reads as U+FFFD.
    pub fn chars(&self) -> impl Iterator<Item = char> + 'a {
        char::decode_utf16(self.units()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    /// The text without converting, when it is one byte per character. Reads the whole string
    /// to check it is UTF-8; one-byte text that is not ASCII is a broken [`PasStr::Ascii`] and
    /// panics.
    pub fn as_ascii(&self) -> Option<&'a str> {
        match *self {
            PasStr::Ascii(s) => Some(std::str::from_utf8(s).expect("a one-byte string is ASCII")),
            PasStr::Utf16(_) => None,
        }
    }

    /// The 0-based index of the first occurrence of `sub` that lies within the code units
    /// `start..end` (`end` cut to the length), compared in place without copying either string;
    /// `None` when `sub` is empty, the range is empty or `sub` does not occur in it.
    pub fn find_in(&self, sub: &PasStr<'_>, start: usize, end: usize) -> Option<usize> {
        let end = end.min(self.len());
        if start >= end {
            return None;
        }
        let found = match (*self, *sub) {
            (PasStr::Ascii(s), PasStr::Ascii(t)) => scan::find_units(&s[start..end], t),
            (PasStr::Ascii(s), PasStr::Utf16(t)) => scan::find_units(&s[start..end], t),
            (PasStr::Utf16(s), PasStr::Ascii(t)) => scan::find_units(&s[start..end], t),
            (PasStr::Utf16(s), PasStr::Utf16(t)) => scan::find_units(&s[start..end], t),
        };
        found.map(|i| start + i)
    }

    /// The string copied, in the same form.
    pub fn to_pas_string(&self) -> PasString {
        let Ok(copy) = self.copy_with(
            |s| Ok::<_, std::convert::Infallible>(s.to_string()),
            |u| Ok(u.to_vec()),
        );
        copy
    }

    /// [`PasStr::to_pas_string`], or `EOutOfMemory` when there is no memory for the copy.
    #[doc(hidden)]
    pub fn try_to_pas_string(&self) -> Result<PasString, PasError> {
        self.copy_with(copy::copied_str, copy::copied_slice)
    }

    /// The string in the same form, its text copied by `ascii` or its code units by `utf16`.
    fn copy_with<E>(
        &self,
        ascii: impl FnOnce(&str) -> Result<String, E>,
        utf16: impl FnOnce(&[u16]) -> Result<Vec<u16>, E>,
    ) -> Result<PasString, E> {
        Ok(PasString(match *self {
            PasStr::Ascii(_) => {
                PasStringRepr::Ascii(ascii(self.as_ascii().expect("the one-byte form"))?)
            }
            PasStr::Utf16(u) => PasStringRepr::Utf16(utf16(u)?),
        }))
    }
}

impl fmt::Display for PasStr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PasStr::Ascii(_) => f.write_str(self.as_ascii().expect("the one-byte form")),
            PasStr::Utf16(_) => self.chars().try_for_each(|c| fmt::Write::write_char(f, c)),
        }
    }
}

impl PartialEq<str> for PasStr<'_> {
    fn eq(&self, other: &str) -> bool {
        match self {
            PasStr::Ascii(s) => *s == other.as_bytes(),
            PasStr::Utf16(u) => u.iter().copied().eq(other.encode_utf16()),
        }
    }
}

/// An owned Pascal `string` in the VM's form, given back without conversion
/// (`docs/design/extensions.md` 3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasString(PasStringRepr);

#[derive(Debug, Clone, PartialEq, Eq)]
enum PasStringRepr {
    Ascii(String),
    Utf16(Vec<u16>),
}

impl PasString {
    /// The string of the UTF-16 code units `units` (lone surrogates are kept, as Pascal keeps
    /// them).
    pub fn from_utf16(units: Vec<u16>) -> PasString {
        match PasString::ascii_of_units(&units) {
            Some(string) => string,
            None => PasString(PasStringRepr::Utf16(units)),
        }
    }

    /// The string of the UTF-16 code units `units`, copied (one byte each when all are below
    /// U+0080, without a UTF-16 copy between).
    pub fn from_utf16_slice(units: &[u16]) -> PasString {
        PasString::ascii_of_units(units)
            .unwrap_or_else(|| PasString(PasStringRepr::Utf16(units.to_vec())))
    }

    /// [`PasString::from_utf16_slice`], or `EOutOfMemory` when there is no memory for the copy.
    #[cfg(feature = "shared")]
    fn try_from_utf16_slice(units: &[u16]) -> Result<PasString, PasError> {
        if !scan::is_ascii_units(units) {
            return PasStr::Utf16(units).try_to_pas_string();
        }
        let bytes = copy::copied(units.iter().map(|&u| u as u8))?;
        Ok(PasString::from_ascii(bytes).expect("units below U+0080 are ASCII"))
    }

    /// The one-byte string of `units` when all are below U+0080: the one place of the rule that
    /// keeps such text in the one-byte form.
    fn ascii_of_units(units: &[u16]) -> Option<PasString> {
        if !scan::is_ascii_units(units) {
            return None;
        }
        let bytes = units.iter().map(|&u| u as u8).collect();
        let s = String::from_utf8(bytes).expect("units below U+0080 are ASCII");
        Some(PasString(PasStringRepr::Ascii(s)))
    }

    /// The one-byte string of the bytes `bytes`, which must all be below 0x80 (ASCII); otherwise
    /// `bytes` is given back. The bytes are kept without a copy.
    pub fn from_ascii(bytes: Vec<u8>) -> Result<PasString, Vec<u8>> {
        if !bytes.is_ascii() {
            return Err(bytes);
        }
        let s = String::from_utf8(bytes).expect("ASCII bytes are UTF-8");
        Ok(PasString(PasStringRepr::Ascii(s)))
    }

    /// The one-byte text, or the UTF-16 code units.
    #[doc(hidden)]
    pub fn into_parts(self) -> Result<String, Vec<u16>> {
        match self.0 {
            PasStringRepr::Ascii(s) => Ok(s),
            PasStringRepr::Utf16(u) => Err(u),
        }
    }

    /// The string borrowed as a [`PasStr`].
    pub fn as_pas_str(&self) -> PasStr<'_> {
        match &self.0 {
            PasStringRepr::Ascii(s) => PasStr::Ascii(s.as_bytes()),
            PasStringRepr::Utf16(u) => PasStr::Utf16(u),
        }
    }
}

impl From<String> for PasString {
    fn from(s: String) -> PasString {
        if s.is_ascii() {
            PasString(PasStringRepr::Ascii(s))
        } else {
            PasString(PasStringRepr::Utf16(s.encode_utf16().collect()))
        }
    }
}

impl From<&str> for PasString {
    fn from(s: &str) -> PasString {
        PasString::from(s.to_string())
    }
}

/// A Pascal `UTF8String`, owned (`docs/spec/extensions.md` 7.3): the Rust type of a
/// `UTF8String` argument or result.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Utf8String(pub String);

impl From<Utf8String> for Value {
    fn from(v: Utf8String) -> Value {
        Value::Str(v.0)
    }
}

/// A Pascal `Char`: one UTF-16 code unit, which may be half of a surrogate pair
/// (`docs/spec/extensions.md` 7.3). Rust's `char` is a Unicode scalar value and stands for
/// `UCS4Char` instead (requirements §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct PasChar(pub u16);

impl PasChar {
    /// The character, or `None` for half of a surrogate pair.
    pub fn to_char(self) -> Option<char> {
        char::from_u32(u32::from(self.0))
    }

    /// The `Char` of `c`, or `None` past U+FFFF (two code units).
    pub fn from_char(c: char) -> Option<PasChar> {
        u16::try_from(u32::from(c)).ok().map(PasChar)
    }
}

impl From<PasChar> for Value {
    fn from(v: PasChar) -> Value {
        Value::Int(i64::from(v.0))
    }
}

/// A `UCS4Char` (requirements §6).
impl From<char> for Value {
    fn from(v: char) -> Value {
        Value::Int(i64::from(u32::from(v)))
    }
}

// ---- Values ----

/// An owned value a function gives back, or passes to a Pascal callback
/// (`docs/design/extensions.md` 3.5). The VM makes it the Pascal value of the declared type.
pub enum Value {
    /// No value (a procedure). As a field of a record, the field's default value.
    Nothing,
    /// An ordinal: an integer, `Boolean` (0 or 1), `Char` (a UTF-16 code unit), an enumeration's
    /// ordinal. `UInt64` is held by its bits.
    Int(i64),
    /// `Single` or `Double`.
    Float(f64),
    /// A `string` or `UTF8String` from UTF-8.
    Str(String),
    /// A `string` in the VM's form.
    PasString(PasString),
    /// A `TBytes`.
    Bytes(Vec<u8>),
    /// A record: the values of its fields, in the order they are declared
    /// (`docs/spec/extensions.md` 3; copied each time it is passed).
    Record(Vec<Value>),
    /// A dynamic array other than `TBytes`: the values of its elements (copied each time it is
    /// passed).
    Array(Vec<Value>),
    /// A dynamic array of numbers a function gives back, as a whole: what a `Vec` of integers or
    /// reals becomes. An argument an extension reads never is one ([`CallCtx::value`] gives
    /// [`Value::Array`]).
    #[doc(hidden)]
    Numbers(Box<Numbers>),
    /// A new instance of an extension class holding this value ([`Value::object`]).
    Object(Rc<dyn Any>),
    /// A Pascal value the extension holds (an instance, a callable value, …): the result takes a
    /// reference of its own.
    Ref(PasRef),
    /// `nil`.
    Nil,
}

impl Value {
    /// A new instance of the extension class whose instances hold a `T`.
    pub fn object<T: 'static>(value: T) -> Value {
        Value::Object(Rc::new(RefCell::new(value)))
    }

    /// The ordinal of an [`Value::Int`].
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// The number of a [`Value::Float`].
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// The text of a [`Value::Str`] or [`Value::PasString`] (lone surrogates become U+FFFD).
    pub fn into_string(self) -> Option<String> {
        match self {
            Value::Str(s) => Some(s),
            Value::PasString(s) => match s.into_parts() {
                Ok(s) => Some(s),
                Err(units) => Some(PasStr::Utf16(&units).to_string()),
            },
            _ => None,
        }
    }

    /// A `Char` (`ERangeError` past U+FFFF, which takes two code units).
    pub fn char(c: char) -> Result<Value, PasError> {
        let mut buf = [0u16; 2];
        match c.encode_utf16(&mut buf) {
            [u] => Ok(Value::Int(i64::from(*u))),
            _ => Err(PasError::range_error(format!(
                "U+{:04X} does not fit in a Char",
                c as u32
            ))),
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nothing => f.write_str("Nothing"),
            Value::Int(v) => write!(f, "Int({v})"),
            Value::Float(v) => write!(f, "Float({v})"),
            Value::Str(s) => write!(f, "Str({s:?})"),
            Value::PasString(s) => write!(f, "PasString({s:?})"),
            Value::Bytes(b) => write!(f, "Bytes({b:?})"),
            Value::Record(v) => f.debug_tuple("Record").field(v).finish(),
            Value::Array(v) => f.debug_tuple("Array").field(v).finish(),
            Value::Numbers(n) => write!(f, "{n:?}"),
            Value::Object(_) => f.write_str("Object"),
            Value::Ref(r) => write!(f, "Ref({})", r.raw),
            Value::Nil => f.write_str("Nil"),
        }
    }
}

impl From<()> for Value {
    fn from((): ()) -> Value {
        Value::Nothing
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Value {
        Value::Int(i64::from(v))
    }
}

macro_rules! int_value {
    ($($t:ty),*) => {$(
        impl From<$t> for Value {
            fn from(v: $t) -> Value {
                Value::Int(v as i64)
            }
        }
    )*};
}
int_value!(i8, i16, i32, i64, u8, u16, u32, u64);

impl From<f64> for Value {
    fn from(v: f64) -> Value {
        Value::Float(v)
    }
}

impl From<f32> for Value {
    fn from(v: f32) -> Value {
        Value::Float(f64::from(v))
    }
}

impl From<String> for Value {
    fn from(v: String) -> Value {
        Value::Str(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Value {
        Value::Str(v.to_string())
    }
}

impl From<PasString> for Value {
    fn from(v: PasString) -> Value {
        Value::PasString(v)
    }
}

impl From<Vec<u8>> for Value {
    fn from(v: Vec<u8>) -> Value {
        Value::Bytes(v)
    }
}

impl From<PasRef> for Value {
    fn from(v: PasRef) -> Value {
        Value::Ref(v)
    }
}

impl<T> From<PasObj<T>> for Value {
    fn from(v: PasObj<T>) -> Value {
        Value::Ref(v.handle)
    }
}

impl<S> From<PasFn<S>> for Value {
    fn from(v: PasFn<S>) -> Value {
        Value::Ref(v.handle)
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Value {
        v.map_or(Value::Nil, Into::into)
    }
}

// ---- Errors ----

/// The failure of a function: the exception the VM raises at the call
/// (`docs/design/extensions.md` 3.8).
pub enum PasError {
    /// A new exception of the class `class` (a class of the extension's unit, or one of
    /// `System` / `System.SysUtils`, by its declared name).
    Raise {
        class: Cow<'static, str>,
        message: String,
        extra: ErrorExtra,
    },
    /// An exception object a Pascal callback raised: raised again as it is (its class and stack
    /// trace kept).
    Pascal(PasRef),
    /// A callback ran `Halt`: the VM goes on with it once the function returns, whatever the
    /// function does with this error.
    Halt,
    /// A fatal error (F0001; `docs/spec/extensions.md` 5.3): the isolate ends at once, running
    /// no `except` or `finally`. Only for a failure after which going on is not safe (the
    /// source of random numbers failed). The VM shows `message` with the function's name after
    /// it.
    Fatal { message: String },
}

/// The value of the property a built-in exception class adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorExtra {
    None,
    /// `EInOutError.ErrorCode` (its `ErrorKind` is `ekNone`).
    Int(i64),
    /// `EConvertError.Value`.
    Str(String),
    /// The error of the host: `EInOutError.ErrorCode` and `ErrorKind`, or the `ErrorKind` of
    /// `ENotSupportedException` (`code` unused). `kind` is an ordinal of `TIOErrorKind`
    /// ([`io_error_kind`]).
    Host {
        code: i64,
        kind: i64,
    },
}

/// The values of `TIOErrorKind` (`System.SysUtils`; `docs/spec/exceptions.md` 2.2), in ordinal
/// order: the kind of a host error that `EInOutError` and `ENotSupportedException` carry. A new value
/// goes last: extensions built before give the ordinals (`docs/spec/c-abi.md` 4.4).
pub const IO_ERROR_KINDS: [&str; 21] = [
    "ekNone",
    "ekNotFound",
    "ekPermissionDenied",
    "ekIsDirectory",
    "ekAlreadyExists",
    "ekUnsupported",
    "ekNoPermission",
    "ekInterrupted",
    "ekOther",
    "ekConnectionRefused",
    "ekConnectionReset",
    "ekConnectionAborted",
    "ekNotConnected",
    "ekAddrInUse",
    "ekAddrNotAvailable",
    "ekBrokenPipe",
    "ekTimedOut",
    "ekHostNotFound",
    "ekNetworkUnreachable",
    "ekHostUnreachable",
    "ekPathEscapes",
];

/// What the exception of a host error carries (`docs/spec/bytecode.md` chapter 4): whether it
/// is `ENotSupportedException` (a missing capability: `Unsupported`, `NoPermission`) rather than
/// `EInOutError`, its `ErrorCode` (the OS code, 0 when there is none) and its `ErrorKind`; `None`
/// when it is `EOutOfMemory`, which carries nothing. The one mapping, shared by
/// [`PasError::host`] and the VM's own host calls.
pub fn host_exception(e: &HostError) -> Option<(bool, i64, i64)> {
    if e.kind == HostErrorKind::OutOfMemory {
        return None;
    }
    let not_supported = matches!(
        e.kind,
        HostErrorKind::Unsupported | HostErrorKind::NoPermission
    );
    Some((
        not_supported,
        i64::from(e.os_code.unwrap_or(0)),
        io_error_kind(e.kind),
    ))
}

/// The ordinal of `TIOErrorKind` (an index of [`IO_ERROR_KINDS`]) for a host error's kind.
pub fn io_error_kind(kind: HostErrorKind) -> i64 {
    match kind {
        HostErrorKind::NotFound => 1,
        HostErrorKind::PermissionDenied => 2,
        HostErrorKind::IsDirectory => 3,
        HostErrorKind::AlreadyExists => 4,
        HostErrorKind::Unsupported => 5,
        HostErrorKind::NoPermission => 6,
        HostErrorKind::Interrupted => 7,
        // `OutOfMemory` raises `EOutOfMemory`, which has no kind ([`host_exception`])
        HostErrorKind::Other
        | HostErrorKind::InvalidInput
        | HostErrorKind::InvalidOperation
        | HostErrorKind::OutOfMemory => 8,
        HostErrorKind::ConnectionRefused => 9,
        HostErrorKind::ConnectionReset => 10,
        HostErrorKind::ConnectionAborted => 11,
        HostErrorKind::NotConnected => 12,
        HostErrorKind::AddrInUse => 13,
        HostErrorKind::AddrNotAvailable => 14,
        HostErrorKind::BrokenPipe => 15,
        HostErrorKind::TimedOut => 16,
        HostErrorKind::HostNotFound => 17,
        HostErrorKind::NetworkUnreachable => 18,
        HostErrorKind::HostUnreachable => 19,
        HostErrorKind::PathEscapes => 20,
    }
}

/// The kinds that are a value of `TIOErrorKind` each.
const HOST_KINDS: [HostErrorKind; 20] = [
    HostErrorKind::NotFound,
    HostErrorKind::PermissionDenied,
    HostErrorKind::IsDirectory,
    HostErrorKind::AlreadyExists,
    HostErrorKind::Unsupported,
    HostErrorKind::NoPermission,
    HostErrorKind::Interrupted,
    HostErrorKind::Other,
    HostErrorKind::ConnectionRefused,
    HostErrorKind::ConnectionReset,
    HostErrorKind::ConnectionAborted,
    HostErrorKind::NotConnected,
    HostErrorKind::AddrInUse,
    HostErrorKind::AddrNotAvailable,
    HostErrorKind::BrokenPipe,
    HostErrorKind::TimedOut,
    HostErrorKind::HostNotFound,
    HostErrorKind::NetworkUnreachable,
    HostErrorKind::HostUnreachable,
    HostErrorKind::PathEscapes,
];

impl PasError {
    /// The kind of an error of the host or of a file system (`ErrorKind` of its exception), such
    /// as that of an operation of [`Files`]. `None` for any other failure, and for an exception of
    /// Pascal's ([`PasError::Pascal`]).
    pub fn host_kind(&self) -> Option<HostErrorKind> {
        let PasError::Raise {
            extra: ErrorExtra::Host { kind, .. },
            ..
        } = self
        else {
            return None;
        };
        HOST_KINDS.into_iter().find(|k| io_error_kind(*k) == *kind)
    }

    /// A new exception of the class `class` with the message `message`.
    pub fn new(class: impl Into<Cow<'static, str>>, message: impl Into<String>) -> PasError {
        PasError::Raise {
            class: class.into(),
            message: message.into(),
            extra: ErrorExtra::None,
        }
    }

    /// `ERangeError`.
    pub fn range_error(message: impl Into<String>) -> PasError {
        PasError::new("ERangeError", message)
    }

    /// `EArgumentException`.
    pub fn argument(message: impl Into<String>) -> PasError {
        PasError::new("EArgumentException", message)
    }

    /// `EInvalidOperation`.
    pub fn invalid_operation(message: impl Into<String>) -> PasError {
        PasError::new("EInvalidOperation", message)
    }

    /// `EAccessViolation` of a `nil` reference.
    pub fn nil_access() -> PasError {
        PasError::new("EAccessViolation", "access to a nil reference")
    }

    /// `EInOutError` with its `ErrorCode`.
    pub fn in_out(message: impl Into<String>, code: i64) -> PasError {
        PasError::Raise {
            class: Cow::Borrowed("EInOutError"),
            message: message.into(),
            extra: ErrorExtra::Int(code),
        }
    }
}

/// An exception class an extension declares with `#[pascal_exception]`: its marker type names
/// the class.
pub trait PascalException {
    /// The class's name as the unit declares it (`EZipError`).
    const NAME: &'static str;

    /// A new exception of the class with the message `message`.
    fn error(message: impl Into<String>) -> PasError {
        PasError::new(Self::NAME, message)
    }
}

impl fmt::Debug for PasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PasError::Raise { class, message, .. } => write!(f, "{class}: {message}"),
            PasError::Pascal(r) => write!(f, "Pascal({})", r.raw),
            PasError::Halt => f.write_str("Halt"),
            PasError::Fatal { message } => write!(f, "Fatal: {message}"),
        }
    }
}

/// The exception of a host error (`docs/spec/bytecode.md` chapter 4): the one mapping, shared by
/// the VM's own host calls and the extensions'.
impl From<HostError> for PasError {
    fn from(e: HostError) -> PasError {
        PasError::host(&e, e.message.clone())
    }
}

impl PasError {
    /// The exception of a host error with the message `message`: `ENotSupportedException` for a
    /// missing capability (`Unsupported`, `NoPermission`), `EInOutError` for the rest, with the
    /// error's kind (`ErrorKind`) and OS code (`ErrorCode`) (`docs/spec/bytecode.md` chapter 4).
    /// A host without memory for the data (`OutOfMemory`) is `EOutOfMemory` with its own message.
    pub fn host(e: &HostError, message: impl Into<String>) -> PasError {
        Self::of_host(e, message.into())
    }

    /// [`PasError::host`], out of line: copied into each of its many callers it made the runtime
    /// 1% larger (`docs/notes/benchmark-m7c/M7-158.md`).
    #[inline(never)]
    fn of_host(e: &HostError, message: String) -> PasError {
        let Some((not_supported, code, kind)) = host_exception(e) else {
            return PasError::new("EOutOfMemory", e.fixed_text().to_string());
        };
        let class = if not_supported {
            "ENotSupportedException"
        } else {
            "EInOutError"
        };
        PasError::Raise {
            class: Cow::Borrowed(class),
            message,
            extra: ErrorExtra::Host { code, kind },
        }
    }
}

// ---- References the extension holds ----

/// What a reference held by Rust points at: a heap block (a string, an array, a closure, …) or
/// an instance's handle.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Block,
    Object,
}

/// The references Rust let go of, which the VM lets go of when it next can
/// (`docs/design/extensions.md` 3.9): dropping a [`PasRef`] cannot touch the heap. The futures of
/// the tasks an extension started ([`TaskCall`]) are queued here too when dropped, for the VM to
/// cancel their task or to warn of an exception never read (`docs/spec/extensions.md` 5.7).
#[doc(hidden)]
#[derive(Default)]
pub struct ReleaseQueue {
    refs: RefCell<Vec<(i64, RefKind)>>,
    #[cfg(not(feature = "shared"))]
    starts: RefCell<Vec<TaskStart>>,
    tasks: RefCell<Vec<DroppedTask>>,
    foreign: RefCell<Vec<ForeignDrop>>,
    logs: Cell<bool>,
    #[cfg(not(feature = "shared"))]
    pub(crate) files: files::Board,
    /// Whether anything was queued since it was last found empty: one look for all of the above.
    marked: Cell<bool>,
    /// In a shared library there is no queue: the references are the runtime's.
    #[cfg(feature = "shared")]
    pub(crate) link: shared::Link,
}

impl fmt::Debug for ReleaseQueue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReleaseQueue")
            .field("refs", &self.refs)
            .field("tasks", &self.tasks)
            .finish_non_exhaustive()
    }
}

/// A task to start, asked for while there was no VM to ask ([`Tasks`]).
#[cfg(not(feature = "shared"))]
#[doc(hidden)]
pub struct TaskStart {
    /// The callable value as [`PasRef::raw`] gives it: alive until the VM takes this, since it lets
    /// go of no reference before.
    pub callable: (i64, RefKind, u32),
    pub args: Vec<Value>,
    pub detached: bool,
    pub shared: Rc<TaskShared>,
}

/// The future of a task an extension started, dropped ([`ReleaseQueue::take_tasks`]).
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DroppedTask {
    /// The task's number.
    pub id: i64,
    /// Whether the task is to be canceled (the future of `spawn_call`, dropped before the task
    /// finished).
    pub cancel: bool,
    /// Whether the task had finished (its result was given to the future).
    pub done: bool,
    /// The exception the task ended with, if the future never gave it out (0: none). Its
    /// reference was queued after this, so it lives until the VM handles this.
    pub unread: i64,
}

impl ReleaseQueue {
    /// Takes the references queued so far.
    pub fn take(&self) -> Vec<(i64, RefKind)> {
        std::mem::take(&mut self.refs.borrow_mut())
    }

    /// The isolate goes away: nothing is to keep the queue any more.
    #[cfg(not(feature = "shared"))]
    pub fn end_files(&self) {
        self.files.clear();
    }

    /// Whether there are tasks to start.
    #[cfg(not(feature = "shared"))]
    pub fn has_starts(&self) -> bool {
        self.marked.get() && !self.starts.borrow().is_empty()
    }

    /// Takes the tasks to start, in the order they were asked for.
    #[cfg(not(feature = "shared"))]
    pub fn take_starts(&self) -> Vec<TaskStart> {
        std::mem::take(&mut self.starts.borrow_mut())
    }

    /// Takes the futures of tasks dropped so far.
    pub fn take_tasks(&self) -> Vec<DroppedTask> {
        std::mem::take(&mut self.tasks.borrow_mut())
    }

    /// Takes the work of what was dropped without the isolate, in the order it was dropped.
    pub fn take_foreign(&self) -> Vec<ForeignDrop> {
        std::mem::take(&mut self.foreign.borrow_mut())
    }

    /// Queues work that takes the isolate: the release of a pointer or of a wait of a prebuilt
    /// extension.
    pub fn push_foreign(&self, f: ForeignDrop) {
        self.foreign.borrow_mut().push(f);
        self.mark();
    }

    fn mark(&self) {
        self.marked.set(true);
    }

    /// Whether the VM has records of the log to write when it next can: not empty until told that
    /// it has none.
    pub fn set_logs(&self, logs: bool) {
        self.logs.set(logs);
        if logs {
            self.mark();
        }
    }

    /// Whether there is nothing for the VM to do.
    #[inline]
    pub fn is_empty(&self) -> bool {
        !self.marked.get() || self.look()
    }

    /// Whether nothing is queued, the records of the log aside.
    pub fn is_taken(&self) -> bool {
        #[cfg(not(feature = "shared"))]
        if !self.starts.borrow().is_empty() {
            return false;
        }
        self.refs.borrow().is_empty()
            && self.tasks.borrow().is_empty()
            && self.foreign.borrow().is_empty()
    }

    #[cold]
    fn look(&self) -> bool {
        let empty = self.is_taken() && !self.logs.get();
        self.marked.set(!empty);
        empty
    }

    fn release(&self, raw: i64, kind: RefKind) {
        #[cfg(feature = "shared")]
        if self.link.release(raw) {
            return;
        }
        self.refs.borrow_mut().push((raw, kind));
        self.mark();
    }
}

/// A Pascal value held by Rust: it counts as one reference while Rust holds it, so the value
/// lives on, and the leak report counts it (requirements §6, `PasRef<T>`). Dropped, it is let go
/// of once the VM gets control back.
pub struct PasRef {
    raw: i64,
    kind: RefKind,
    /// What the VM needs to know of the value besides itself (the signature of a callable).
    tag: u32,
    queue: Rc<ReleaseQueue>,
}

impl PasRef {
    /// A reference the VM counted for Rust.
    #[doc(hidden)]
    pub fn from_raw(raw: i64, kind: RefKind, tag: u32, queue: Rc<ReleaseQueue>) -> PasRef {
        PasRef {
            raw,
            kind,
            tag,
            queue,
        }
    }

    /// The value and its tag, without giving up the reference.
    #[doc(hidden)]
    pub fn raw(&self) -> (i64, RefKind, u32) {
        (self.raw, self.kind, self.tag)
    }
}

impl fmt::Debug for PasRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PasRef({})", self.raw)
    }
}

impl Drop for PasRef {
    fn drop(&mut self) {
        self.queue.release(self.raw, self.kind);
    }
}

/// A Pascal callable value (an anonymous method, a procedure reference, a method of an
/// instance) held by Rust, to be called with [`CallCtx::call`]. `S` names its signature for the
/// attributes: a type declared with `#[pascal_callback]` (`PasFn<IntFunc>`); the VM knows the
/// signature from the declaration, so `S` does not change what a call does.
pub struct PasFn<S = ()> {
    handle: PasRef,
    sig: PhantomData<fn() -> S>,
}

impl<S> PasFn<S> {
    fn new(handle: PasRef) -> PasFn<S> {
        PasFn {
            handle,
            sig: PhantomData,
        }
    }
}

/// An instance of an extension class whose value is a `T`, held by Rust: it keeps the instance
/// alive (`docs/design/extensions.md` 3.4).
pub struct PasObj<T> {
    cell: Rc<dyn Any>,
    handle: PasRef,
    ty: PhantomData<T>,
}

impl<T: 'static> PasObj<T> {
    fn cell(&self) -> &RefCell<T> {
        self.cell
            .downcast_ref::<RefCell<T>>()
            .expect("checked when the object was taken")
    }

    /// The value, shared: `EInvalidOperation` while a call has it mutably (a callback that
    /// re-enters the instance; requirements §6).
    pub fn borrow(&self) -> Result<Ref<'_, T>, PasError> {
        self.cell()
            .try_borrow()
            .map_err(|_| PasError::invalid_operation(REENTERED))
    }

    /// The value, mutably: `EInvalidOperation` while another call has it.
    pub fn borrow_mut(&self) -> Result<RefMut<'_, T>, PasError> {
        self.cell()
            .try_borrow_mut()
            .map_err(|_| PasError::invalid_operation(REENTERED))
    }

    /// Whether the instance has exactly one reference besides the one this `PasObj` holds: the
    /// Pascal variable the caller passed it from, when no other variable, field or element holds
    /// it (copy on write; `docs/design/crypto.md` 4.3). It only reads the reference count, which
    /// no other task changes during the call. Other references Rust holds to the instance (another
    /// `PasObj`, one dropped but not yet let go of) count too, so the answer errs towards `false`.
    pub fn is_unique(&self, ctx: &CallCtx<'_>) -> bool {
        ctx.vm.object_ref_count(self.handle.raw) == 2
    }
}

/// The message of a re-entered instance.
#[doc(hidden)]
pub const REENTERED: &str = "the extension object is in use by a call in progress";

// ---- Tasks an extension starts ----

/// What a task an extension started ([`CallCtx::spawn_call`]) shares with its future: the
/// result once the task finished, and the `Waker` of the task awaiting it. The VM keeps one
/// side, the [`TaskCall`] the other.
#[doc(hidden)]
#[derive(Debug)]
pub struct TaskShared {
    /// 0 until the task started.
    id: Cell<i64>,
    queue: Rc<ReleaseQueue>,
    state: RefCell<TaskSharedState>,
}

#[derive(Debug, Default)]
struct TaskSharedState {
    /// The task finished, and `result` is its result (until the future gives it out).
    done: bool,
    result: Option<Result<Value, PasError>>,
    waker: Option<std::task::Waker>,
    /// The future was dropped.
    dropped: bool,
}

impl TaskShared {
    /// The state of the task numbered `id` (0: it did not start yet), whose future, once dropped,
    /// is queued in `queue`.
    pub fn new(id: i64, queue: Rc<ReleaseQueue>) -> Rc<TaskShared> {
        Rc::new(TaskShared {
            id: Cell::new(id),
            queue,
            state: RefCell::default(),
        })
    }

    /// The task started, with the number `id`.
    pub fn started(&self, id: i64) {
        self.id.set(id);
    }

    /// The task finished with `result`: the future gives it out, and the task awaiting it is
    /// woken.
    pub fn complete(&self, result: Result<Value, PasError>) {
        let waker = {
            let mut st = self.state.borrow_mut();
            st.done = true;
            st.result = Some(result);
            st.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }

    /// Whether the future was dropped.
    pub fn is_dropped(&self) -> bool {
        self.state.borrow().dropped
    }

    /// Whether the future, polled last with `waker` (the `Waker` of the task awaiting it), waits
    /// for the task: it was not done then, and has not been dropped or polled with another since.
    pub fn awaited_by(&self, waker: &std::task::Waker) -> bool {
        let st = self.state.borrow();
        !st.done && st.waker.as_ref().is_some_and(|w| w.will_wake(waker))
    }
}

/// The future of a task an extension started with [`CallCtx::spawn_call`] or
/// [`CallCtx::spawn_detached`]: done when the task is, with the result of the Pascal callable
/// value it called (its uncaught exception as [`PasError::Pascal`]; `Halt` as
/// [`PasError::Halt`]). It is `'static`: an `async` routine moves it into the future it returns.
/// Dropped before the task finished, it cancels the task if `spawn_call` started it
/// (`docs/spec/extensions.md` 5.7).
#[must_use = "dropping the future of `spawn_call` cancels the task"]
pub struct TaskCall {
    inner: TaskCallInner,
}

enum TaskCallInner {
    /// The task started.
    Started {
        shared: Rc<TaskShared>,
        /// Dropping the future cancels the task (`spawn_call`).
        cancel: bool,
    },
    /// The task could not start: the future gives out this failure.
    Failed(Option<PasError>),
    /// The runtime of a shared library has it.
    #[cfg(feature = "shared")]
    Runtime(shared::RuntimeWait),
}

impl TaskCall {
    /// The future of a task that started: dropped before the task finished, it cancels the task
    /// if `cancel`.
    #[doc(hidden)]
    pub fn started(shared: Rc<TaskShared>, cancel: bool) -> TaskCall {
        TaskCall {
            inner: TaskCallInner::Started { shared, cancel },
        }
    }

    /// The future of a task that could not start: it is done at once with `e`.
    #[doc(hidden)]
    pub fn failed(e: PasError) -> TaskCall {
        TaskCall {
            inner: TaskCallInner::Failed(Some(e)),
        }
    }

    #[cfg(feature = "shared")]
    pub(crate) fn runtime(wait: shared::RuntimeWait) -> TaskCall {
        TaskCall {
            inner: TaskCallInner::Runtime(wait),
        }
    }
}

/// The failure of a future polled again after it gave out its result.
const POLLED_AFTER_DONE: &str = "the task's result was already taken";

impl Future for TaskCall {
    type Output = Result<Value, PasError>;

    fn poll(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        match &mut self.inner {
            TaskCallInner::Failed(e) => std::task::Poll::Ready(Err(e
                .take()
                .unwrap_or_else(|| PasError::invalid_operation(POLLED_AFTER_DONE)))),
            #[cfg(feature = "shared")]
            TaskCallInner::Runtime(wait) => wait.poll(cx),
            TaskCallInner::Started { shared, .. } => {
                let mut st = shared.state.borrow_mut();
                if st.done {
                    return std::task::Poll::Ready(
                        st.result
                            .take()
                            .unwrap_or_else(|| Err(PasError::invalid_operation(POLLED_AFTER_DONE))),
                    );
                }
                st.waker = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    }
}

impl Drop for TaskCall {
    fn drop(&mut self) {
        let TaskCallInner::Started { shared, cancel } = &self.inner else {
            return;
        };
        let result = {
            let mut st = shared.state.borrow_mut();
            st.dropped = true;
            st.waker = None;
            let unread = match &st.result {
                Some(Err(PasError::Pascal(r))) => r.raw().0,
                _ => 0,
            };
            // One that did not start is looked at when it does
            if shared.id.get() != 0 {
                shared.queue.tasks.borrow_mut().push(DroppedTask {
                    id: shared.id.get(),
                    cancel: *cancel && !st.done,
                    done: st.done,
                    unread,
                });
                shared.queue.mark();
            }
            st.result.take()
        };
        // Its references are queued after the task, so they live until the VM handled it
        drop(result);
    }
}

/// Starts tasks from the future a function returned, where there is no [`CallCtx`]
/// ([`CallCtx::tasks`]; `docs/spec/extensions.md` 5.7). It is `'static`: an `async` block takes it
/// along. For the future of its own call while that is polled, and for the function itself; not for
/// the `Drop` of a value.
#[derive(Debug, Clone)]
pub struct Tasks {
    queue: Rc<ReleaseQueue>,
}

impl Tasks {
    /// [`CallCtx::spawn_call`].
    pub fn spawn_call<S>(&self, f: &PasFn<S>, args: Vec<Value>) -> TaskCall {
        self.start(&f.handle, args, false)
    }

    /// [`CallCtx::spawn_detached`].
    pub fn spawn_detached<S>(&self, f: &PasFn<S>, args: Vec<Value>) -> TaskCall {
        self.start(&f.handle, args, true)
    }

    #[cfg(feature = "shared")]
    fn start(&self, f: &PasRef, args: Vec<Value>, detached: bool) -> TaskCall {
        shared::spawn(&self.queue, f, &args, detached)
    }

    /// Asks for a task that calls `f`: it starts once the VM has control again, so that nothing in
    /// its heap changes meanwhile.
    #[cfg(not(feature = "shared"))]
    #[doc(hidden)]
    pub fn start(&self, f: &PasRef, args: Vec<Value>, detached: bool) -> TaskCall {
        let shared = TaskShared::new(0, Rc::clone(&self.queue));
        self.queue.starts.borrow_mut().push(TaskStart {
            callable: f.raw(),
            args,
            detached,
            shared: Rc::clone(&shared),
        });
        self.queue.mark();
        TaskCall::started(shared, !detached)
    }
}

// ---- Calls ----

/// An argument that is an instance of an extension class: the value it holds, and the instance.
#[doc(hidden)]
pub type ObjectArg = (Rc<dyn Any>, PasRef);

/// What a function sees of the VM while it runs. Implemented by the VM; an extension uses it
/// through [`CallCtx`]. The argument accessors fail with an exception when the argument is not of
/// the asked kind (the declaration and the Rust code disagree).
#[doc(hidden)]
pub trait Vm {
    fn arg_count(&self) -> usize;
    fn arg_int(&self, i: usize) -> Result<i64, PasError>;
    fn arg_float(&self, i: usize) -> Result<f64, PasError>;
    fn arg_str(&self, i: usize) -> Result<PasStr<'_>, PasError>;
    /// The argument as UTF-8: a `UTF8String` or a one-byte `string` as it is, a UTF-16 `string`
    /// converted.
    fn arg_utf8(&self, i: usize) -> Result<Cow<'_, str>, PasError>;
    fn arg_bytes(&self, i: usize) -> Result<Cow<'_, [u8]>, PasError>;
    /// The argument copied into an owned value: an ordinal, a real, a string, a `TBytes`, or a
    /// record or a dynamic array with the values of its fields or elements.
    fn arg_value(&self, i: usize) -> Result<Value, PasError>;
    /// The argument, a dynamic array, as an array of numbers in place, or `None` when its elements
    /// are something else.
    fn arg_numbers(&self, _i: usize) -> Result<Option<NumberSlice<'_>>, PasError> {
        Ok(None)
    }
    /// The value an instance of an extension class holds, and the instance, counted (`None`:
    /// `nil`).
    fn arg_object(&mut self, i: usize) -> Result<Option<ObjectArg>, PasError>;
    /// A managed argument, counted (`None`: `nil`).
    fn arg_ref(&mut self, i: usize) -> Result<Option<PasRef>, PasError>;
    /// The reference count of the instance `handle` (a handle Rust holds counted;
    /// [`PasObj::is_unique`]).
    fn object_ref_count(&self, handle: i64) -> u32;
    /// The wall clock of the isolate's clock layer in UNIX nanoseconds (the virtual clock of a
    /// test when frozen), or `None` when the host has no clock ([`CallCtx::wall_clock`]).
    fn wall_clock(&mut self) -> Option<i64>;
    /// [`CallCtx::random_fill`].
    fn random_fill(&mut self, buf: &mut [u8]) -> Result<(), PasError>;
    /// The environment variables as the isolate sees them ([`CallCtx::env_var`] and the two after
    /// it).
    fn env_var(&mut self, name: &str) -> Result<Option<String>, PasError>;
    fn set_env_var(&mut self, name: &str, value: Option<&str>) -> Result<(), PasError>;
    fn env_vars(&mut self) -> Result<Vec<(String, String)>, PasError>;
    /// Runs `job` through the host's offload capability, or at once without one.
    fn offload(&mut self, job: Job) -> JobFuture;
    /// [`CallCtx::lane`].
    fn lane(&mut self) -> Result<LaneOf, PasError>;
    /// Whether a record of `level` of the logger `logger` is written ([`CallCtx::log_enabled`]).
    fn log_enabled(&mut self, level: LogLevel, logger: &str) -> bool;
    /// Queues a record, to be written once the function returned ([`CallCtx::log`]).
    fn log(&mut self, record: LogRecord);
    /// Calls a Pascal callable value with `args` and returns its result: runs the VM until it
    /// returns (`docs/design/extensions.md` 3.9).
    fn call(&mut self, f: &PasRef, args: Vec<Value>) -> Result<Value, PasError>;
    /// Starts a task that calls the Pascal callable value `f` with `args`, and returns its
    /// future: the task inherits the deadlines and the cancellation of the running task unless
    /// `detached` (`docs/design/extensions.md` 3.9).
    fn spawn_call(&mut self, f: &PasRef, args: Vec<Value>, detached: bool) -> TaskCall;
    /// Where what is asked for without the VM waits for it.
    fn queue(&self) -> Rc<ReleaseQueue>;
    /// The token through which the VM tells the call's future that it was abandoned (made at the
    /// first request; [`CallCtx::abandon_token`]).
    fn abandon_token(&mut self) -> AbandonToken;
    /// What the call's wait works on, for the warning of a long host operation
    /// ([`CallCtx::set_wait_target`]).
    fn set_wait_target(&mut self, target: String);
    /// What only the VM itself gives: a shared library goes through the C ABI, which has none of
    /// it.
    #[cfg(not(feature = "shared"))]
    fn isolate(&mut self) -> &mut dyn IsolateVm;
    #[cfg(not(feature = "shared"))]
    fn isolate_ref(&self) -> &dyn IsolateVm;
    /// What the runtime takes of the VM for a prebuilt extension.
    #[cfg(not(feature = "shared"))]
    fn foreign(&mut self) -> &mut dyn ForeignVm;
}

/// The part of [`Vm`] a shared library does not have (`docs/design/c-abi.md` 3.5).
#[cfg(not(feature = "shared"))]
#[doc(hidden)]
pub trait IsolateVm {
    /// The argument by the kind of its declaration ([`CallCtx::arg_view`]).
    fn arg_view(&self, i: usize) -> Result<ArgView<'_>, PasError>;
    /// Whether the routine is a function ([`CallCtx::has_result`]).
    fn has_result(&self) -> bool;
    fn host(&mut self) -> &mut HostSet;
    /// The bytes `range` of the `TBytes` argument `i`, shared with the array instead of copied
    /// ([`BytesArg::share`]).
    fn share_bytes(
        &mut self,
        i: usize,
        range: std::ops::Range<usize>,
    ) -> Result<Option<puy_host::SharedBytes>, PasError>;
    /// Whether nothing but the caller's variable refers to the `TBytes` argument `i`
    /// ([`BytesArg::is_unique`]).
    fn bytes_unique(&self, i: usize) -> Result<bool, PasError>;
    /// How many calls of the host the running task has left behind ([`CallCtx::abandoned_calls`]).
    fn abandoned_calls(&self) -> u32;
    fn runtime_warning(&mut self, warning: ExtWarning);
    fn isolate_memory(&self) -> IsolateMemory;
    fn reset_isolate_peak(&mut self);
    fn isolate_live_types(&self) -> Vec<IsolateTypeUsage>;
    fn isolate_live_block_count(&self) -> usize;
    fn isolate_live_block_bytes(&self) -> usize;
    /// The Pascal routines running, innermost first.
    fn frames(&self) -> Vec<Frame>;
    /// The grace period of the end of the program (`Duration::MAX`: no limit).
    fn shutdown_grace(&self) -> std::time::Duration;
    /// Sets the grace period of the ends of the program that start from now on; only in the
    /// root isolate (elsewhere it does nothing).
    fn set_shutdown_grace(&mut self, grace: std::time::Duration);
    /// The runtime information as the isolate sees it now ([`CallCtx::runtime_info`]).
    fn runtime_info(&mut self) -> puy_host::RuntimeInfo;
    /// [`IsolateVm::runtime_info`] as one line of JSON ([`CallCtx::runtime_info_json`]).
    fn runtime_info_json(&mut self) -> String;
    /// How the running program was built ([`CallCtx::build_info`]).
    fn build_info(&self) -> puy_host::BuildInfo;
    /// The files the program reads ([`CallCtx::resources`]).
    fn resources(&self) -> Option<std::sync::Arc<dyn puy_host::Resources>>;
    /// The package of the caller ([`CallCtx::caller_package`]).
    fn caller_package(&self) -> u32;
    /// Whether records of `kind` are traced ([`CallCtx::trace_enabled`]).
    fn trace_enabled(&mut self, kind: TraceKind) -> bool;
    /// Writes a record to the trace, if its kind is traced ([`CallCtx::trace`]).
    fn trace(&mut self, record: TraceRecord);
}

/// What the runtime takes of the VM to serve a prebuilt extension (`docs/spec/c-abi.md`).
#[doc(hidden)]
pub trait ForeignVm {
    fn states(&mut self) -> &mut ForeignStates;
    /// Argument `i`, an instance or a callable value, counted (`None`: `nil`).
    fn arg_reference(&mut self, i: usize) -> Result<Option<ReferenceArg>, PasError>;
    /// Another reference to the value of `r`, counted.
    fn retain(&mut self, r: &PasRef) -> Result<PasRef, PasError>;
    /// What the instance `r` of an extension class holds (`None` for any other value).
    fn instance_value(&self, r: &PasRef) -> Option<Rc<dyn Any>>;
    /// The text of the fatal error a callback ended with, on its way to end the isolate.
    fn fatal_of_call(&self) -> Option<String>;
}

/// A `TBytes` argument of a routine that takes the [`CallCtx`], read through it when needed
/// instead of being copied before the call as `&[u8]` is (`docs/design/extensions.md` 3.5): what
/// [`BytesArg::get`] borrows keeps the context from calling back into Pascal. For the standard
/// library; not part of the extension API.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct BytesArg(usize);

impl BytesArg {
    /// The fewest bytes a call shares with the array instead of copying them ([`BytesArg::share`]):
    /// below it the copy costs less than sharing (`docs/notes/benchmark-m7c/M7-178.md`).
    pub const MIN_SHARED: usize = 4096;

    pub fn get<'a>(&self, ctx: &'a CallCtx<'_>) -> Result<Cow<'a, [u8]>, PasError> {
        ctx.bytes(self.0)
    }

    /// The bytes `range` of the argument for a call that goes on after the function returned, read
    /// where they are: if the program writes the array meanwhile, the array is copied then
    /// (`docs/design/host-interface.md` 3.9). `None` when it is better to copy the range now: it
    /// is small, or a small part of the array.
    #[cfg(not(feature = "shared"))]
    pub fn share(
        &self,
        ctx: &mut CallCtx<'_>,
        range: std::ops::Range<usize>,
    ) -> Result<Option<puy_host::SharedBytes>, PasError> {
        ctx.vm.isolate().share_bytes(self.0, range)
    }

    /// Whether no variable, field or element besides the one the caller passed refers to the
    /// array and none of its elements is lent to a `var` parameter, so that nothing else can write
    /// it (an empty array: yes).
    #[cfg(not(feature = "shared"))]
    pub fn is_unique(&self, ctx: &CallCtx<'_>) -> Result<bool, PasError> {
        ctx.vm.isolate_ref().bytes_unique(self.0)
    }
}

/// Tells the future of a suspendable call that the VM abandoned it (`docs/spec/tasks.md` 5.4):
/// a deadline or a cancellation came while it ran under `[AbandonBlocking]`, the task went on
/// with the exception, and the future runs to its end behind, its result dropped. A handle whose
/// operation was abandoned marks itself broken when it sees the token set. The token is shared
/// with the VM, which may set it from the isolate's thread while the future runs on another.
#[derive(Debug, Clone, Default)]
pub struct AbandonToken(Arc<AtomicBool>);

impl AbandonToken {
    /// A token not abandoned.
    pub fn new() -> AbandonToken {
        AbandonToken::default()
    }

    /// Whether the VM abandoned the call.
    pub fn is_abandoned(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    /// Marks the call abandoned (the VM does; a test may too).
    pub fn abandon(&self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Memory counted toward an isolate's VM heap limit, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsolateMemory {
    pub used: usize,
    pub peak: usize,
    pub limit: Option<usize>,
}

/// The current isolate's live heap blocks with one reported type name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolateTypeUsage {
    /// The type name as it appears in a leak report.
    pub type_name: String,
    pub count: usize,
    /// The size of the blocks as counted toward the isolate's memory limit.
    pub bytes: usize,
}

/// A Pascal routine running at the call of a `native` routine, as a stack trace shows it
/// ([`CallCtx::frames`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// The routine's full name (`Unit.Name`, `Unit.TClass.Method`).
    pub function: String,
    /// The path of its source file, as the stack trace shows it.
    pub file: String,
    /// The line it is at: the line of the call it made, or of the call of the `native` routine
    /// for the innermost.
    pub line: u32,
}

/// The context of a call of a `native` routine: its arguments, numbered from 0 (`Self` first
/// for a method), the host, and calls back into Pascal.
pub struct CallCtx<'a> {
    vm: &'a mut dyn Vm,
}

/// Runtime warnings an extension can emit.
#[non_exhaustive]
pub enum ExtWarning {
    /// W0033: TLS certificate verification is disabled for this connection.
    TlsVerificationDisabled { server_name: String },
}

/// The result of work passed to [`CallCtx::offload`]. Dropping it discards the result.
pub type Offloaded<T> = Pin<Box<dyn Future<Output = Result<T, PasError>> + 'static>>;

/// Work for another thread.
#[doc(hidden)]
pub type Job = Box<dyn FnOnce() + Send>;

/// Done once a [`Job`] ran, or could not: the host's own future.
#[cfg(not(feature = "shared"))]
#[doc(hidden)]
pub type JobFuture = HostFuture<()>;
/// Done once a [`Job`] ran, or could not: the wait of the runtime.
#[cfg(feature = "shared")]
#[doc(hidden)]
pub type JobFuture = shared::JobWait;

/// The serial worker behind an [`ExtLane`].
#[cfg(not(feature = "shared"))]
#[doc(hidden)]
pub type LaneOf = Box<dyn puy_host::Lane>;
/// The serial worker behind an [`ExtLane`].
#[cfg(feature = "shared")]
#[doc(hidden)]
pub type LaneOf = shared::RuntimeLane;

/// A serial worker taken with [`CallCtx::lane`]: kept by an extension object for as long as the
/// resource it serves lives. Dropping it lets the thread finish the work already put on it.
pub struct ExtLane {
    lane: LaneOf,
}

impl ExtLane {
    /// Runs `f` on the lane's thread after the work put on it before (even when the isolate has
    /// no other task). The closure cannot capture the isolate's Pascal values. Dropping the
    /// returned future discards the result without stopping the work.
    pub fn run<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> Offloaded<T> {
        hand_off(|job| self.lane.run(job), f)
    }
}

/// Hands `f` to a host's thread through `run` (an [`puy_host::Offload`] or a
/// [`puy_host::Lane`]), its value taken back once the host has run it.
fn hand_off<T: Send + 'static>(
    run: impl FnOnce(Job) -> JobFuture,
    f: impl FnOnce() -> T + Send + 'static,
) -> Offloaded<T> {
    let result = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&result);
    let done = run(Box::new(move || {
        let value = f();
        *slot.lock().expect("only assigning a value under the lock") = Some(value);
    }));
    Box::pin(async move {
        done.await.map_err(PasError::from)?;
        let value = result
            .lock()
            .expect("only moving a value under the lock")
            .take()
            .expect("the host completes a job only after running it");
        Ok(value)
    })
}

impl fmt::Debug for ExtLane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ExtLane")
    }
}

impl<'a> CallCtx<'a> {
    #[doc(hidden)]
    pub fn new(vm: &'a mut dyn Vm) -> CallCtx<'a> {
        CallCtx { vm }
    }

    /// The number of arguments.
    pub fn arg_count(&self) -> usize {
        self.vm.arg_count()
    }

    /// An ordinal argument (an integer, `Char`, an enumeration's ordinal).
    pub fn int(&self, i: usize) -> Result<i64, PasError> {
        self.vm.arg_int(i)
    }

    /// An integer argument converted to `T` (`ERangeError` when it does not fit).
    pub fn int_as<T: TryFrom<i64>>(&self, i: usize) -> Result<T, PasError> {
        let v = self.vm.arg_int(i)?;
        T::try_from(v).map_err(|_| PasError::range_error(format!("{v} is out of range")))
    }

    /// A `Boolean` argument.
    pub fn boolean(&self, i: usize) -> Result<bool, PasError> {
        Ok(self.vm.arg_int(i)? != 0)
    }

    /// A `Char` argument (`ERangeError` for a lone surrogate).
    pub fn char(&self, i: usize) -> Result<char, PasError> {
        let v = self.vm.arg_int(i)?;
        u32::try_from(v)
            .ok()
            .and_then(char::from_u32)
            .ok_or_else(|| PasError::range_error(format!("#{v} is not a character")))
    }

    /// A `Single` or `Double` argument.
    pub fn float(&self, i: usize) -> Result<f64, PasError> {
        self.vm.arg_float(i)
    }

    /// A `string` argument as the VM holds it, without copying.
    pub fn str(&self, i: usize) -> Result<PasStr<'_>, PasError> {
        self.vm.arg_str(i)
    }

    /// A `string` or `UTF8String` argument as UTF-8: borrowed when it is a `UTF8String` or a
    /// one-byte `string`, converted from a UTF-16 `string`.
    pub fn utf8(&self, i: usize) -> Result<Cow<'_, str>, PasError> {
        self.vm.arg_utf8(i)
    }

    /// A `string` or `UTF8String` argument, copied (`EOutOfMemory` when there is no memory for the
    /// copy).
    pub fn string(&self, i: usize) -> Result<String, PasError> {
        match self.vm.arg_utf8(i)? {
            Cow::Borrowed(s) => copy::copied_str(s),
            Cow::Owned(s) => Ok(s),
        }
    }

    /// A `TBytes` argument.
    pub fn bytes(&self, i: usize) -> Result<Cow<'_, [u8]>, PasError> {
        self.vm.arg_bytes(i)
    }

    /// An argument copied into an owned value: a record ([`Value::Record`]) or a dynamic array
    /// ([`Value::Array`]) with the values of its fields or elements, or a value of any other kind
    /// but an instance and a callable value (`Value::PasString` for a `string`).
    pub fn value(&self, i: usize) -> Result<Value, PasError> {
        self.vm.arg_value(i)
    }

    /// An instance of the extension class whose value is a `T` (`EAccessViolation` for `nil`).
    pub fn object<T: 'static>(&mut self, i: usize) -> Result<PasObj<T>, PasError> {
        self.object_opt(i)?.ok_or_else(PasError::nil_access)
    }

    /// An instance of the extension class whose value is a `T`, or `None` for `nil`.
    pub fn object_opt<T: 'static>(&mut self, i: usize) -> Result<Option<PasObj<T>>, PasError> {
        let Some((cell, handle)) = self.vm.arg_object(i)? else {
            return Ok(None);
        };
        if !cell.is::<RefCell<T>>() {
            return Err(PasError::new(
                "EInvalidCast",
                "the extension object does not hold the expected Rust type",
            ));
        }
        Ok(Some(PasObj {
            cell,
            handle,
            ty: PhantomData,
        }))
    }

    /// `Self` of a method.
    pub fn this<T: 'static>(&mut self) -> Result<PasObj<T>, PasError> {
        self.object(0)
    }

    /// A callable argument (an anonymous method or a procedural value), or `None` for `nil`.
    pub fn func(&mut self, i: usize) -> Result<Option<PasFn>, PasError> {
        Ok(self.vm.arg_ref(i)?.map(PasFn::new))
    }

    /// A managed argument (an instance, an array, …) held by Rust, or `None` for `nil`.
    pub fn reference(&mut self, i: usize) -> Result<Option<PasRef>, PasError> {
        self.vm.arg_ref(i)
    }

    /// The time the program reads (`TInstant.Now`) in UNIX nanoseconds: the wall clock of the
    /// isolate's clock layer, which is the virtual clock of a test once frozen
    /// (`docs/spec/stdlib/Puy.Testing/README.md` 6.1), else the host's `Clock`. `None` when the
    /// host has no clock (or its clock fails). An extension that gives the program the time
    /// reads it here rather than from the OS.
    pub fn wall_clock(&mut self) -> Option<i64> {
        self.vm.wall_clock()
    }

    /// Fills `buf` from the isolate's source of random numbers (§8.9; `docs/design/crypto.md` 7):
    /// `ENotSupportedException` when the host has none (with the reason of its absence), and
    /// the fatal error [`PasError::Fatal`] when the source fails (never a weaker substitute).
    pub fn random_fill(&mut self, buf: &mut [u8]) -> Result<(), PasError> {
        self.vm.random_fill(buf)
    }

    /// Whether a record of `level` of the logger `logger` (`acme.sensor`) would be written, by the
    /// settings of the log (`docs/spec/tasks.md` 10.0): to leave out the work of making its fields.
    /// [`CallCtx::log`] asks it too.
    pub fn log_enabled(&mut self, level: LogLevel, logger: &str) -> bool {
        self.vm.log_enabled(level, logger)
    }

    /// Writes a record of the log (`docs/spec/extensions.md` 5.10), the way `Puy.Logging` does:
    /// the levels of the settings, the handler of the isolate (`TLog.SetHandler`), the fields of
    /// the scope (`TLog.WithFields`). It is written once the function returned, before Pascal
    /// gets the result, or before a callback runs.
    pub fn log(&mut self, record: LogRecord) {
        if self.vm.log_enabled(record.level, &record.logger) {
            self.vm.log(record);
        }
    }

    /// Runs CPU-heavy or blocking Rust work through the host, or immediately without an
    /// offload capability. The closure cannot capture the isolate's Pascal values.
    pub fn offload<T: Send + 'static>(
        &mut self,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Offloaded<T> {
        hand_off(|job| self.vm.offload(job), f)
    }

    /// A new serial worker (`docs/spec/extensions.md` 5.8): a thread of its own that runs the
    /// work put on it in order, for a resource that must stay on one thread (a database
    /// connection). Where there is no thread to start (no offload capability, or a host without
    /// threads), its work runs where it is put. An error when the thread cannot be started.
    pub fn lane(&mut self) -> Result<ExtLane, PasError> {
        Ok(ExtLane {
            lane: self.vm.lane()?,
        })
    }

    /// The environment variable `name` as the isolate sees it: a value the isolate set itself,
    /// else the host's (`None` when unset or without an `Env`; [`EnvTable::get`]).
    pub fn env_var(&mut self, name: &str) -> Result<Option<String>, PasError> {
        self.vm.env_var(name)
    }

    /// Sets the environment variable `name` to `value`, or removes it (`None`), for this isolate
    /// only: the process's variables do not change ([`EnvTable::set`]). An invalid name
    /// ([`is_env_name`]) or a value with `#0` is `EArgumentException`.
    pub fn set_env_var(&mut self, name: &str, value: Option<&str>) -> Result<(), PasError> {
        self.vm.set_env_var(name, value)
    }

    /// Every environment variable as the isolate sees it ([`EnvTable::vars`]).
    pub fn env_vars(&mut self) -> Result<Vec<(String, String)>, PasError> {
        self.vm.env_vars()
    }

    /// The token through which the VM tells the future this call returns that it abandoned it
    /// (`docs/spec/extensions.md` 5.6): a function declared `cancel = "complete"` takes it when
    /// the task may go on without waiting for the operation (`[AbandonBlocking]`), and moves it
    /// into its future. Every call of this in one call gives the same token.
    pub fn abandon_token(&mut self) -> AbandonToken {
        self.vm.abandon_token()
    }

    /// How many calls of the host the running task has left behind (`[AbandonBlocking]`; a call
    /// that cancels as `detach` counts too), wrapping. For the standard library; not part of the
    /// extension API.
    #[cfg(not(feature = "shared"))]
    #[doc(hidden)]
    pub fn abandoned_calls(&self) -> u32 {
        self.vm.isolate_ref().abandoned_calls()
    }

    /// What the call's wait works on (a path, a host name), shown by the warning of a long host
    /// operation (W0029; `docs/spec/tasks.md` 10.1) after the function's name. Without it the
    /// warning names the function only.
    pub fn set_wait_target(&mut self, target: impl Into<String>) {
        self.vm.set_wait_target(target.into());
    }

    /// Calls the Pascal callable value `f` with `args` and returns its result
    /// (`docs/design/extensions.md` 3.9). An exception the callback does not handle comes back
    /// as [`PasError::Pascal`]; returning it with `?` raises it on as it is.
    pub fn call<S>(&mut self, f: &PasFn<S>, args: Vec<Value>) -> Result<Value, PasError> {
        self.vm.call(&f.handle, args)
    }

    /// Starts a lightweight task that calls the Pascal callable value `f` with `args`, and
    /// returns the future of its result (`docs/spec/extensions.md` 5.7). The task runs once the
    /// running task waits, as a task `TTask.Future` starts does, and can wait itself (unlike a
    /// callback of [`CallCtx::call`]). It inherits the deadlines and the cancellation of the task
    /// that called the extension function. Dropping the future before the task finished cancels
    /// the task. A failure to start (a wrong number of arguments, a start in the finishing stage)
    /// is the future's result.
    pub fn spawn_call<S>(&mut self, f: &PasFn<S>, args: Vec<Value>) -> TaskCall {
        self.vm.spawn_call(&f.handle, args, false)
    }

    /// Starts a task as [`CallCtx::spawn_call`] does, but detached: it inherits no deadline or
    /// cancellation, and runs on when its future is dropped (`TTask.Detached`). An exception it
    /// ends with that the future never gave out is warned of (W0030).
    pub fn spawn_detached<S>(&mut self, f: &PasFn<S>, args: Vec<Value>) -> TaskCall {
        self.vm.spawn_call(&f.handle, args, true)
    }

    /// What starts tasks from the future this call returns, for one that starts the next task when
    /// it has the result of the one before. They count as started by this call: a task the future
    /// waits for is one the calling task waits for (`docs/spec/extensions.md` 5.7).
    pub fn tasks(&self) -> Tasks {
        Tasks {
            queue: self.vm.queue(),
        }
    }

    /// The files of the program, for the function and the future it returns
    /// (`docs/spec/extensions.md` 5.11): the file system the program installed
    /// (`TFileSystem.Install`), or else the host's. The module says that it uses them:
    /// `#[pascal_module(unit = "…", files)]`.
    pub fn files(&self) -> Files {
        Files::new(self.vm.queue())
    }
}

/// The message of the F0001 of a panic (`internal error: <payload> (<file>:<line>)`): the same for
/// one of the runtime and one of a shared library, which has a panic hook of its own.
#[doc(hidden)]
pub fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let msg = match info.payload().downcast_ref::<&str>() {
        Some(s) => (*s).to_string(),
        None => match info.payload().downcast_ref::<String>() {
            Some(s) => s.clone(),
            None => "panic".to_string(),
        },
    };
    let location = info
        .location()
        .map(|l| format!(" ({}:{})", l.file(), l.line()))
        .unwrap_or_default();
    format!("internal error: {msg}{location}")
}

/// What a shared library cannot use (`docs/design/c-abi.md` 3.5): it goes through the C ABI, which
/// does not have these.
#[cfg(not(feature = "shared"))]
impl CallCtx<'_> {
    /// The argument by the kind of its declaration, for a caller that does not know it.
    #[doc(hidden)]
    pub fn arg_view(&self, i: usize) -> Result<ArgView<'_>, PasError> {
        self.vm.isolate_ref().arg_view(i)
    }

    /// Whether the routine is declared to return a value.
    #[doc(hidden)]
    pub fn has_result(&self) -> bool {
        self.vm.isolate_ref().has_result()
    }

    /// What the runtime takes of the VM for a prebuilt extension.
    #[doc(hidden)]
    pub fn foreign(&mut self) -> &mut dyn ForeignVm {
        self.vm.foreign()
    }

    /// [`CallCtx::call`] of a value held as a plain reference.
    #[doc(hidden)]
    pub fn call_reference(&mut self, f: &PasRef, args: Vec<Value>) -> Result<Value, PasError> {
        self.vm.call(f, args)
    }

    /// Where what is let go of without the VM waits for it.
    #[doc(hidden)]
    pub fn release_queue(&self) -> Rc<ReleaseQueue> {
        self.vm.queue()
    }

    /// The reference count of the instance `r`, 0 for a value of another kind.
    #[doc(hidden)]
    pub fn reference_count(&self, r: &PasRef) -> u32 {
        match r.kind {
            RefKind::Object => self.vm.object_ref_count(r.raw),
            RefKind::Block => 0,
        }
    }

    /// The host of the isolate (`docs/design/extensions.md` 3.6): the capabilities the embedder
    /// granted.
    pub fn host(&mut self) -> &mut HostSet {
        self.vm.isolate().host()
    }

    /// Emits a runtime warning with the current task's Pascal stack trace.
    pub fn runtime_warning(&mut self, warning: ExtWarning) {
        self.vm.isolate().runtime_warning(warning);
    }

    /// The current isolate's usage, peak and optional limit.
    pub fn isolate_memory(&self) -> IsolateMemory {
        self.vm.isolate_ref().isolate_memory()
    }

    /// The runtime information (requirements §9.6; `docs/spec/stdlib/Puy.Runtime/README.md` 5):
    /// the process's sections and the current isolate's, collected now. Collecting it reads the
    /// whole runtime, so it is not cheap.
    pub fn runtime_info(&mut self) -> puy_host::RuntimeInfo {
        self.vm.isolate().runtime_info()
    }

    /// The same values as [`CallCtx::runtime_info`], as one line of JSON (`puy.runtime-info/1`).
    pub fn runtime_info_json(&mut self) -> String {
        self.vm.isolate().runtime_info_json()
    }

    /// How the running program was built (`docs/spec/build.md` 1.4): the build information its
    /// module carries, or the default for a module without it.
    pub fn build_info(&self) -> puy_host::BuildInfo {
        self.vm.isolate_ref().build_info()
    }

    /// The files of the packages the program reads with `Puy.Resources`
    /// (`docs/spec/build.md` 5.2): those embedded in its module, or for `puy run` those on the
    /// disk. `None` when it has none.
    pub fn resources(&self) -> Option<std::sync::Arc<dyn puy_host::Resources>> {
        self.vm.isolate_ref().resources()
    }

    /// The number of the package of the innermost running routine that belongs to one
    /// (`docs/spec/build.md` 5.2): the routines of the standard library and the extensions are
    /// passed over, as they work for their callers. 0 (the program's package) when none does.
    pub fn caller_package(&self) -> u32 {
        self.vm.isolate_ref().caller_package()
    }

    /// Whether the program is traced (`docs/spec/trace.md`) with the records of `kind`: ask before
    /// making one. For the standard library.
    #[doc(hidden)]
    pub fn trace_enabled(&mut self, kind: TraceKind) -> bool {
        self.vm.isolate().trace_enabled(kind)
    }

    /// Writes a record to the trace, if its kind is traced.
    #[doc(hidden)]
    pub fn trace(&mut self, record: TraceRecord) {
        self.vm.isolate().trace(record);
    }

    /// Resets the current isolate's peak to its usage at this call.
    pub fn reset_isolate_peak(&mut self) {
        self.vm.isolate().reset_isolate_peak();
    }

    /// Scans the current isolate's heap and groups its live blocks by type, in unspecified order.
    pub fn isolate_live_types(&self) -> Vec<IsolateTypeUsage> {
        self.vm.isolate_ref().isolate_live_types()
    }

    /// Scans the current isolate's heap and counts the live blocks included in `isolate_live_types`.
    pub fn isolate_live_block_count(&self) -> usize {
        self.vm.isolate_ref().isolate_live_block_count()
    }

    /// Sums the accounted bytes of the live blocks included in `isolate_live_types`.
    pub fn isolate_live_block_bytes(&self) -> usize {
        self.vm.isolate_ref().isolate_live_block_bytes()
    }

    /// The Pascal routines running at this call, innermost first (the one that called the
    /// `native` routine, at the line of that call), as the stack trace of an exception raised
    /// here would show them: the frames of inlined calls are there, those of destructors are not
    /// (`docs/spec/diagnostics.md` chapter 8).
    pub fn frames(&self) -> Vec<Frame> {
        self.vm.isolate_ref().frames()
    }

    /// The grace period of the end of the program (`docs/spec/tasks.md` 8.3; `Duration::MAX`:
    /// no limit), as the root isolate has it.
    pub fn shutdown_grace(&self) -> std::time::Duration {
        self.vm.isolate_ref().shutdown_grace()
    }

    /// Sets the grace period of the ends of the program that start from now on
    /// (`TSignals.ShutdownGrace`). Only the root isolate's counts: elsewhere it does nothing.
    pub fn set_shutdown_grace(&mut self, grace: std::time::Duration) {
        self.vm.isolate().set_shutdown_grace(grace);
    }
}

/// What the code the attributes generate uses; not a stable API.
#[doc(hidden)]
pub mod __private {
    use super::*;

    pub const fn source_len(parts: &[&str]) -> usize {
        let mut len = 0;
        let mut i = 0;
        while i < parts.len() {
            len += parts[i].len();
            i += 1;
        }
        len
    }

    pub const fn join_source<const N: usize>(parts: &[&str]) -> [u8; N] {
        let mut bytes = [0; N];
        let mut remaining = bytes.as_mut_slice();
        let mut i = 0;
        while i < parts.len() {
            let part = parts[i].as_bytes();
            let (dest, rest) = remaining.split_at_mut(part.len());
            dest.copy_from_slice(part);
            remaining = rest;
            i += 1;
        }
        bytes
    }

    /// An argument read as the Rust type of a `native` routine's parameter.
    pub trait FromArg: Sized {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<Self, PasError>;
    }

    impl FromArg for BytesArg {
        fn from_arg(_ctx: &mut CallCtx<'_>, i: usize) -> Result<BytesArg, PasError> {
            Ok(BytesArg(i))
        }
    }

    macro_rules! int_arg {
        ($($t:ty),*) => {$(
            impl FromArg for $t {
                fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<$t, PasError> {
                    ctx.int_as::<$t>(i)
                }
            }
        )*};
    }
    int_arg!(i8, i16, i32, i64, u8, u16, u32);

    /// `UInt64` is held by its bits.
    impl FromArg for u64 {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<u64, PasError> {
            Ok(ctx.int(i)? as u64)
        }
    }

    impl FromArg for bool {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<bool, PasError> {
            ctx.boolean(i)
        }
    }

    impl FromArg for f64 {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<f64, PasError> {
            ctx.float(i)
        }
    }

    impl FromArg for f32 {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<f32, PasError> {
            Ok(ctx.float(i)? as f32)
        }
    }

    /// A `UCS4Char`: `ERangeError` when it is not a Unicode scalar value.
    impl FromArg for char {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<char, PasError> {
            let v = ctx.int(i)?;
            u32::try_from(v)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| PasError::range_error(format!("{v} is not a character")))
        }
    }

    impl FromArg for PasChar {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<PasChar, PasError> {
            ctx.int_as::<u16>(i).map(PasChar)
        }
    }

    impl FromArg for String {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<String, PasError> {
            ctx.string(i)
        }
    }

    impl FromArg for Utf8String {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<Utf8String, PasError> {
            ctx.string(i).map(Utf8String)
        }
    }

    impl FromArg for PasString {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<PasString, PasError> {
            ctx.str(i)?.try_to_pas_string()
        }
    }

    /// A dynamic array: a `TBytes` for `Vec<u8>`, a `TArray<T>` for any other element type.
    impl<T: FromValue> FromArg for Vec<T> {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<Vec<T>, PasError> {
            T::vec_from_arg(ctx, i)
        }
    }

    /// The name of the kind of a value, for the error of a value of another kind than declared.
    fn kind_name(v: &Value) -> &'static str {
        match v {
            Value::Nothing => "no value",
            Value::Int(_) => "an ordinal",
            Value::Float(_) => "a real",
            Value::Str(_) | Value::PasString(_) => "a string",
            Value::Bytes(_) => "a TBytes",
            Value::Record(_) => "a record",
            Value::Array(_) | Value::Numbers(_) => "a dynamic array",
            Value::Object(_) | Value::Ref(_) => "an instance",
            Value::Nil => "nil",
        }
    }

    /// A field or an element of another kind than its Rust type (the declaration and the
    /// extension disagree).
    pub fn value_mismatch(v: &Value, want: &str) -> PasError {
        PasError::new(
            "EInvalidCast",
            format!(
                "{} is not {want} (the declaration and the extension disagree)",
                kind_name(v)
            ),
        )
    }

    /// A field of a record or an element of a dynamic array read as the Rust type of a record's
    /// field or of a `Vec`'s element (`docs/spec/extensions.md` 7.3).
    pub trait FromValue: Sized {
        fn from_value(v: Value) -> Result<Self, PasError>;

        /// A `Vec` of this type from a dynamic array.
        fn vec_from_value(v: Value) -> Result<Vec<Self>, PasError> {
            match v {
                Value::Array(items) => copy::converted_values(items, Self::from_value),
                Value::Numbers(n) => {
                    copy::converted(n.to_values().into_iter().map(Self::from_value))
                }
                Value::Nil => Ok(Vec::new()),
                v => Err(value_mismatch(&v, "a dynamic array")),
            }
        }

        /// A `Vec` of this type from argument `i`.
        fn vec_from_arg(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<Self>, PasError> {
            Self::vec_from_value(ctx.value(i)?)
        }

        /// The elements of argument `i`, in place where the VM holds them as this type does.
        fn slice_from_arg<'a>(
            ctx: &'a CallCtx<'_>,
            i: usize,
        ) -> Result<SliceArg<'a, Self>, PasError> {
            Self::vec_from_arg(ctx, i).map(SliceArg::Owned)
        }
    }

    /// The elements of an argument `&[T]`.
    pub enum SliceArg<'a, T> {
        /// Those of the array itself, which nothing changes while the `CallCtx` is borrowed.
        Borrowed(&'a [T]),
        Owned(Vec<T>),
    }

    impl<T> std::ops::Deref for SliceArg<'_, T> {
        type Target = [T];

        fn deref(&self) -> &[T] {
            match self {
                SliceArg::Borrowed(s) => s,
                SliceArg::Owned(v) => v,
            }
        }
    }

    /// A Rust value as a field of a record or an element of a dynamic array, or as the result of
    /// a routine that returns a `Vec` (`docs/spec/extensions.md` 7.3).
    pub trait IntoValue: Sized {
        fn into_value(self) -> Value;

        /// A dynamic array of values of this type.
        fn vec_into_value(v: Vec<Self>) -> Value {
            Value::Array(v.into_iter().map(IntoValue::into_value).collect())
        }
    }

    /// The ordinal of a field or an element (an enumeration's, for the code generated for
    /// `#[pascal_enum]`).
    pub fn int_value(v: Value) -> Result<i64, PasError> {
        match v {
            Value::Int(i) => Ok(i),
            v => Err(value_mismatch(&v, "an ordinal")),
        }
    }

    /// Argument `i` as a `Vec` of numbers, read as a whole where the VM shows it so.
    fn numbers_arg<T: FromValue + Number>(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<T>, PasError> {
        let whole = match ctx.vm.arg_numbers(i)? {
            Some(s) => T::from_slice(s)?,
            None => None,
        };
        match whole {
            Some(v) => Ok(v),
            // Element by element, which also tells what is wrong with one
            None => T::vec_from_value(ctx.value(i)?),
        }
    }

    /// Argument `i` as a slice of numbers: in place, or [`numbers_arg`].
    fn numbers_slice<'a, T: FromValue + Number>(
        ctx: &'a CallCtx<'_>,
        i: usize,
    ) -> Result<SliceArg<'a, T>, PasError> {
        match ctx.vm.arg_numbers(i)?.and_then(T::borrow) {
            Some(s) => Ok(SliceArg::Borrowed(s)),
            None => numbers_arg(ctx, i).map(SliceArg::Owned),
        }
    }

    macro_rules! int_conv {
        ($($t:ty),*) => {$(
            impl FromValue for $t {
                fn from_value(v: Value) -> Result<$t, PasError> {
                    let i = int_value(v)?;
                    <$t>::try_from(i).map_err(|_| PasError::range_error(format!("{i} is out of range")))
                }

                fn vec_from_arg(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<$t>, PasError> {
                    numbers_arg(ctx, i)
                }

                fn slice_from_arg<'a>(
                    ctx: &'a CallCtx<'_>,
                    i: usize,
                ) -> Result<SliceArg<'a, $t>, PasError> {
                    numbers_slice(ctx, i)
                }
            }
            into_numbers!($t);
        )*};
    }
    /// A `Vec` of numbers is given to the VM as a whole.
    macro_rules! into_numbers {
        ($t:ty) => {
            impl IntoValue for $t {
                fn into_value(self) -> Value {
                    self.into()
                }

                fn vec_into_value(v: Vec<$t>) -> Value {
                    Value::Numbers(Box::new(Number::into_numbers(v)))
                }
            }
        };
    }
    into_numbers!(u64);
    into_numbers!(f32);
    into_numbers!(f64);
    int_conv!(i8, i16, i32, i64, u16, u32);

    /// `TBytes` is one byte per element: read and made without converting each element.
    impl FromValue for u8 {
        fn from_value(v: Value) -> Result<u8, PasError> {
            let i = int_value(v)?;
            u8::try_from(i).map_err(|_| PasError::range_error(format!("{i} is out of range")))
        }

        fn vec_from_value(v: Value) -> Result<Vec<u8>, PasError> {
            match v {
                Value::Bytes(b) => Ok(b),
                Value::Nil => Ok(Vec::new()),
                v => Err(value_mismatch(&v, "a TBytes")),
            }
        }

        fn vec_from_arg(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<u8>, PasError> {
            match ctx.bytes(i)? {
                Cow::Borrowed(b) => crate::copy::copied_slice(b),
                Cow::Owned(b) => Ok(b),
            }
        }
    }

    impl IntoValue for u8 {
        fn into_value(self) -> Value {
            self.into()
        }

        fn vec_into_value(v: Vec<u8>) -> Value {
            Value::Bytes(v)
        }
    }

    /// `UInt64` is held by its bits.
    impl FromValue for u64 {
        fn from_value(v: Value) -> Result<u64, PasError> {
            Ok(int_value(v)? as u64)
        }

        fn vec_from_arg(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<u64>, PasError> {
            numbers_arg(ctx, i)
        }

        fn slice_from_arg<'a>(
            ctx: &'a CallCtx<'_>,
            i: usize,
        ) -> Result<SliceArg<'a, u64>, PasError> {
            numbers_slice(ctx, i)
        }
    }

    impl FromValue for bool {
        fn from_value(v: Value) -> Result<bool, PasError> {
            Ok(int_value(v)? != 0)
        }
    }

    impl FromValue for f64 {
        fn from_value(v: Value) -> Result<f64, PasError> {
            match v {
                Value::Float(f) => Ok(f),
                v => Err(value_mismatch(&v, "a real")),
            }
        }

        fn vec_from_arg(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<f64>, PasError> {
            numbers_arg(ctx, i)
        }

        fn slice_from_arg<'a>(
            ctx: &'a CallCtx<'_>,
            i: usize,
        ) -> Result<SliceArg<'a, f64>, PasError> {
            numbers_slice(ctx, i)
        }
    }

    impl FromValue for f32 {
        fn from_value(v: Value) -> Result<f32, PasError> {
            f64::from_value(v).map(|f| f as f32)
        }

        fn vec_from_arg(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<f32>, PasError> {
            numbers_arg(ctx, i)
        }

        fn slice_from_arg<'a>(
            ctx: &'a CallCtx<'_>,
            i: usize,
        ) -> Result<SliceArg<'a, f32>, PasError> {
            numbers_slice(ctx, i)
        }
    }

    /// A `UCS4Char`: `ERangeError` when it is not a Unicode scalar value.
    impl FromValue for char {
        fn from_value(v: Value) -> Result<char, PasError> {
            let i = int_value(v)?;
            u32::try_from(i)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| PasError::range_error(format!("{i} is not a character")))
        }
    }

    impl FromValue for PasChar {
        fn from_value(v: Value) -> Result<PasChar, PasError> {
            u16::from_value(v).map(PasChar)
        }
    }

    impl FromValue for String {
        fn from_value(v: Value) -> Result<String, PasError> {
            match v {
                Value::Str(s) => Ok(s),
                Value::PasString(s) => match s.into_parts() {
                    Ok(s) => Ok(s),
                    Err(units) => copy::utf8(PasStr::Utf16(&units)),
                },
                v => Err(value_mismatch(&v, "a string")),
            }
        }
    }

    impl FromValue for Utf8String {
        fn from_value(v: Value) -> Result<Utf8String, PasError> {
            String::from_value(v).map(Utf8String)
        }
    }

    impl FromValue for PasString {
        fn from_value(v: Value) -> Result<PasString, PasError> {
            match v {
                Value::PasString(s) => Ok(s),
                Value::Str(s) => Ok(PasString::from(s)),
                v => Err(value_mismatch(&v, "a string")),
            }
        }
    }

    macro_rules! into_value {
        ($($t:ty),*) => {$(
            impl IntoValue for $t {
                fn into_value(self) -> Value {
                    self.into()
                }
            }
        )*};
    }
    into_value!(bool, char, PasChar, String, Utf8String, PasString);

    impl<T: FromValue> FromValue for Vec<T> {
        fn from_value(v: Value) -> Result<Vec<T>, PasError> {
            T::vec_from_value(v)
        }
    }

    impl<T: IntoValue> IntoValue for Vec<T> {
        fn into_value(self) -> Value {
            T::vec_into_value(self)
        }
    }

    /// `Nullable<T>`: a record of `HasValue` and `Value` (`docs/spec/stdlib/System/Nullable.md`
    /// 2). The value of a `Nullable<T>` without one is not read.
    impl<T: FromValue> FromValue for Option<T> {
        fn from_value(v: Value) -> Result<Option<T>, PasError> {
            let mut f = record_fields(v, 2)?;
            if field::<bool>(&mut f)? {
                field(&mut f).map(Some)
            } else {
                Ok(None)
            }
        }
    }

    /// `None` is a `Nullable<T>` without a value, whose `Value` is the default value
    /// (`Value::Nothing` leaves it).
    impl<T: IntoValue> IntoValue for Option<T> {
        fn into_value(self) -> Value {
            match self {
                Some(v) => Value::Record(vec![Value::Int(1), v.into_value()]),
                None => Value::Record(vec![Value::Int(0), Value::Nothing]),
            }
        }
    }

    /// The fields of a record value, for the code generated for `#[pascal_record]`: `n` values
    /// in the order of the fields.
    pub fn record_fields(v: Value, n: usize) -> Result<std::vec::IntoIter<Value>, PasError> {
        match v {
            Value::Record(f) if f.len() == n => Ok(f.into_iter()),
            v => Err(value_mismatch(&v, &format!("a record of {n} fields"))),
        }
    }

    /// The next field of a record value ([`record_fields`]).
    pub fn field<T: FromValue>(it: &mut std::vec::IntoIter<Value>) -> Result<T, PasError> {
        T::from_value(it.next().expect("as many fields as declared"))
    }

    /// An argument read through its value (a record), for the code generated for
    /// `#[pascal_record]`.
    pub fn value_arg<T: FromValue>(ctx: &mut CallCtx<'_>, i: usize) -> Result<T, PasError> {
        T::from_value(ctx.value(i)?)
    }

    /// An argument `&[T]` of a function that calls back or goes on after the call: copied into the
    /// `Vec` it borrows.
    pub fn slice_copy<T: FromValue>(ctx: &CallCtx<'_>, i: usize) -> Result<Vec<T>, PasError> {
        T::vec_from_arg(ctx, i)
    }

    /// An argument `&[T]` of any other function: the numbers in place, anything else copied.
    pub fn slice_arg<'a, T: FromValue>(
        ctx: &'a CallCtx<'_>,
        i: usize,
    ) -> Result<SliceArg<'a, T>, PasError> {
        T::slice_from_arg(ctx, i)
    }

    impl<T: 'static> FromArg for PasObj<T> {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<PasObj<T>, PasError> {
            ctx.object(i)
        }
    }

    impl<T: 'static> FromArg for Option<PasObj<T>> {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<Option<PasObj<T>>, PasError> {
            ctx.object_opt(i)
        }
    }

    /// `EAccessViolation` for `nil`.
    impl<S> FromArg for PasFn<S> {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<PasFn<S>, PasError> {
            ctx.reference(i)?
                .map(PasFn::new)
                .ok_or_else(PasError::nil_access)
        }
    }

    impl<S> FromArg for Option<PasFn<S>> {
        fn from_arg(ctx: &mut CallCtx<'_>, i: usize) -> Result<Option<PasFn<S>>, PasError> {
            Ok(ctx.reference(i)?.map(PasFn::new))
        }
    }

    /// The ordinal of an enumeration's value, for the code generated for `#[pascal_enum]`.
    pub fn enum_ordinal(ctx: &mut CallCtx<'_>, i: usize) -> Result<i64, PasError> {
        ctx.int(i)
    }

    /// An ordinal outside the enumeration (the declaration and the extension disagree).
    pub fn enum_out_of_range(name: &str, v: i64) -> PasError {
        PasError::range_error(format!("{v} is not a value of `{name}`"))
    }

    /// The result of a routine: its value, or its error as the exception.
    pub fn ok<T: Into<Value>>(v: T) -> Result<Value, PasError> {
        Ok(v.into())
    }

    /// The result of a routine that returns a `Vec` (or another value converted with
    /// [`IntoValue`]).
    pub fn ok_value<T: IntoValue>(v: T) -> Result<Value, PasError> {
        Ok(v.into_value())
    }

    /// The result of a routine that returns a `Result` of a `Vec`.
    pub fn result_value<T: IntoValue, E: Into<PasError>>(
        r: Result<T, E>,
    ) -> Result<Value, PasError> {
        match r {
            Ok(v) => Ok(v.into_value()),
            Err(e) => Err(e.into()),
        }
    }

    /// The result of a routine that returns a `Result`.
    pub fn result<T: Into<Value>, E: Into<PasError>>(r: Result<T, E>) -> Result<Value, PasError> {
        match r {
            Ok(v) => Ok(v.into()),
            Err(e) => Err(e.into()),
        }
    }

    /// The work of a suspendable routine.
    pub fn future<F>(f: F) -> Result<ExtFuture, PasError>
    where
        F: Future<Output = Result<Value, PasError>> + 'static,
    {
        Ok(Box::pin(f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // On a lane without a thread (no offload capability, or a host without threads), the work
    // runs where it is put and its value is ready at once (`docs/spec/extensions.md` 5.8).
    #[test]
    fn inline_lane_gives_the_value_at_once() {
        let lane = ExtLane {
            lane: Box::new(puy_host::InlineLane),
        };
        let mut fut = lane.run(|| 7);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(matches!(
            fut.as_mut().poll(&mut cx),
            std::task::Poll::Ready(Ok(7))
        ));
    }

    // `PasString::from_ascii` keeps ASCII bytes in the one-byte form and gives back any other
    // bytes, so a non-ASCII byte never enters the one-byte form the VM takes as it is.
    #[test]
    fn from_ascii_takes_ascii_bytes_only() {
        assert_eq!(
            PasString::from_ascii(b"ab1".to_vec()).map(|s| s.into_parts()),
            Ok(Ok("ab1".to_string()))
        );
        assert_eq!(
            PasString::from_ascii(vec![b'a', 0xC3, 0xA9]),
            Err(vec![b'a', 0xC3, 0xA9])
        );
    }

    // UTF-16 code units below U+0080 take the one-byte form, from an owned or a borrowed buffer;
    // any other unit (a lone surrogate included) keeps the UTF-16 form.
    #[test]
    fn from_utf16_keeps_ascii_in_one_byte() {
        assert_eq!(
            PasString::from_utf16(vec![0x61, 0x7F]).into_parts(),
            Ok("a\u{7f}".to_string())
        );
        assert_eq!(
            PasString::from_utf16_slice(&[0x61, 0x7F]).into_parts(),
            Ok("a\u{7f}".to_string())
        );
        assert_eq!(
            PasString::from_utf16(vec![0x61, 0x80]).into_parts(),
            Err(vec![0x61, 0x80])
        );
        assert_eq!(
            PasString::from_utf16_slice(&[0xD800]).into_parts(),
            Err(vec![0xD800])
        );
    }

    /// An extension of the unit `unit` without routines, for the sets of the tests.
    macro_rules! unit {
        ($unit:literal) => {{
            static EXT: Extension = Extension {
                unit: $unit,
                source: "",
                fingerprint: 0,
                functions: &[],
                classes: &[],
                capabilities: &[],
            };
            &EXT
        }};
    }

    // The units of the application's crates come after those of the set, in the order of the
    // crates, each with its crate (`docs/spec/build.md` 6.3).
    #[test]
    fn add_crates_appends_in_order() {
        let mut set = ExtensionSet::new().with(unit!("Std.A"));
        let owners = set
            .add_crates(&[
                NativeCrate {
                    name: "one",
                    extensions: vec![unit!("App.B"), unit!("App.C")],
                },
                NativeCrate {
                    name: "two",
                    extensions: vec![unit!("App.D")],
                },
            ])
            .expect("no unit twice");
        let units: Vec<&str> = set.iter().map(|e| e.unit).collect();
        assert_eq!(units, ["Std.A", "App.B", "App.C", "App.D"]);
        assert_eq!(
            owners,
            [("App.B", "one"), ("App.C", "one"), ("App.D", "two")]
        );
    }

    // A crate without extensions and a unit registered twice (ignoring ASCII case) are refused
    // with the text of `docs/spec/build.md` 6.3, and the set stays as it was.
    #[test]
    fn add_crates_refuses_empty_crates_and_units_twice() {
        let cases: [(Vec<NativeCrate>, &str); 4] = [
            (
                vec![NativeCrate {
                    name: "none",
                    extensions: vec![],
                }],
                "the extension crate `none` registers no extensions",
            ),
            (
                vec![NativeCrate {
                    name: "std",
                    extensions: vec![unit!("STD.a")],
                }],
                "the extension crate `std` registers the unit `STD.a`, and the standard library has a unit of that name",
            ),
            (
                vec![NativeCrate {
                    name: "twice",
                    extensions: vec![unit!("App.X"), unit!("app.x")],
                }],
                "the extension crate `twice` registers the unit `app.x`, and the extension crate `twice` registers it twice",
            ),
            (
                vec![
                    NativeCrate {
                        name: "one",
                        extensions: vec![unit!("App.Y")],
                    },
                    NativeCrate {
                        name: "two",
                        extensions: vec![unit!("App.Y")],
                    },
                ],
                "the extension crate `two` registers the unit `App.Y`, and the extension crate `one` registers it too",
            ),
        ];
        for (idx, (crates, message)) in cases.iter().enumerate() {
            let mut set = ExtensionSet::new().with(unit!("Std.A"));
            assert_eq!(set.add_crates(crates), Err(message.to_string()), "{idx}");
            assert_eq!(set.iter().count(), 1, "{idx}");
        }
    }

    // The fingerprint is FNV-1a 64: the empty text is the offset basis, and one byte changes it.
    #[test]
    fn fingerprint_is_fnv1a() {
        assert_eq!(fingerprint(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fingerprint("a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(fingerprint("unit A;"), fingerprint("unit B;"));
    }

    // The VM abandons a call through the token the call's future holds a clone of: every clone
    // sees it, from any thread (`docs/spec/tasks.md` 5.4).
    #[test]
    fn abandon_token_is_shared_by_its_clones() {
        let vm_side = AbandonToken::new();
        let future_side = vm_side.clone();
        assert!(!future_side.is_abandoned());
        // WASI has no threads to spawn: the same thread looks there
        #[cfg(not(target_family = "wasm"))]
        let seen = {
            let t = future_side.clone();
            std::thread::spawn(move || {
                while !t.is_abandoned() {
                    std::thread::yield_now();
                }
            })
        };
        vm_side.abandon();
        assert!(future_side.is_abandoned());
        #[cfg(not(target_family = "wasm"))]
        seen.join().expect("the thread sees the token");
    }

    // A string of only ASCII characters is kept one byte per character, any other in UTF-16.
    #[test]
    fn pas_string_picks_the_representation() {
        assert_eq!(PasString::from("abc").as_pas_str().as_ascii(), Some("abc"));
        let s = PasString::from("あい");
        assert_eq!(s.as_pas_str().len(), 2);
        assert_eq!(s.as_pas_str().to_string(), "あい");
        assert!(s.as_pas_str() == *"あい");
    }

    // A lone surrogate reads as U+FFFD; a character past U+FFFF counts two code units.
    #[test]
    fn pas_str_counts_utf16_units() {
        let units = [0xD83D, 0xDE00, 0xD800, 0x41];
        let s = PasStr::Utf16(&units);
        assert_eq!(s.len(), 4);
        assert_eq!(s.chars().collect::<String>(), "😀\u{FFFD}A");
    }

    // A character that takes two UTF-16 code units does not fit in a `Char`.
    #[test]
    fn char_value_range() {
        assert!(matches!(Value::char('あ'), Ok(Value::Int(0x3042))));
        assert!(matches!(Value::char('😀'), Err(PasError::Raise { .. })));
    }

    // Host errors map as `docs/spec/bytecode.md` chapter 4 says.
    #[test]
    fn host_errors_map_to_exceptions() {
        let e = PasError::from(HostError::unsupported("the file system is not available"));
        assert!(
            matches!(e, PasError::Raise { ref class, ref message, extra: ErrorExtra::Host { kind: 5, .. } }
            if class == "ENotSupportedException" && message == "the file system is not available")
        );
        let e = PasError::from(HostError::new(
            HostErrorKind::NoPermission,
            "the file system is not permitted by the host",
        ));
        assert!(
            matches!(e, PasError::Raise { ref class, ref message, extra: ErrorExtra::Host { kind: 6, .. } }
            if class == "ENotSupportedException" && message == "the file system is not permitted by the host")
        );
        let e = PasError::from(HostError::other("disk full").with_os_code(Some(28)));
        assert!(
            matches!(e, PasError::Raise { ref class, extra: ErrorExtra::Host { code: 28, kind: 8 }, .. }
            if class == "EInOutError")
        );
        let e = PasError::host(&HostError::out_of_memory(), "cannot write file 'a'");
        assert!(
            matches!(e, PasError::Raise { ref class, ref message, extra: ErrorExtra::None }
            if class == "EOutOfMemory" && message == "out of memory")
        );
    }

    // Every value of TIOErrorKind but ekNone is told by host_kind, as the kind it is named after.
    #[test]
    fn host_kind_tells_every_io_error_kind() {
        for (n, name) in IO_ERROR_KINDS.iter().enumerate().skip(1) {
            let e = PasError::Raise {
                class: "EInOutError".into(),
                message: String::new(),
                extra: ErrorExtra::Host {
                    code: 0,
                    kind: n as i64,
                },
            };
            let kind = e.host_kind().unwrap_or_else(|| panic!("{name}"));
            assert_eq!(format!("ek{kind:?}"), *name);
        }
    }

    // Every kind of host error has its own value of `TIOErrorKind`, named after it.
    #[test]
    fn io_error_kinds_match_host_error_kinds() {
        use HostErrorKind as K;
        for (kind, name) in [
            (K::NotFound, "ekNotFound"),
            (K::PermissionDenied, "ekPermissionDenied"),
            (K::IsDirectory, "ekIsDirectory"),
            (K::AlreadyExists, "ekAlreadyExists"),
            (K::Unsupported, "ekUnsupported"),
            (K::NoPermission, "ekNoPermission"),
            (K::Interrupted, "ekInterrupted"),
            (K::Other, "ekOther"),
            (K::ConnectionRefused, "ekConnectionRefused"),
            (K::ConnectionReset, "ekConnectionReset"),
            (K::ConnectionAborted, "ekConnectionAborted"),
            (K::NotConnected, "ekNotConnected"),
            (K::AddrInUse, "ekAddrInUse"),
            (K::AddrNotAvailable, "ekAddrNotAvailable"),
            (K::BrokenPipe, "ekBrokenPipe"),
            (K::TimedOut, "ekTimedOut"),
            (K::HostNotFound, "ekHostNotFound"),
            (K::NetworkUnreachable, "ekNetworkUnreachable"),
            (K::HostUnreachable, "ekHostUnreachable"),
            (K::PathEscapes, "ekPathEscapes"),
        ] {
            assert_eq!(
                IO_ERROR_KINDS[io_error_kind(kind) as usize],
                name,
                "{kind:?}"
            );
        }
    }

    // A dropped reference is queued, not let go of.
    #[test]
    fn dropped_refs_are_queued() {
        let q = Rc::new(ReleaseQueue::default());
        drop(PasRef::from_raw(7, RefKind::Object, 0, Rc::clone(&q)));
        assert_eq!(q.take(), vec![(7, RefKind::Object)]);
        assert!(q.is_empty());
    }

    /// Polls `call` once with a `Waker` that counts its wakes in `wakes`.
    fn poll_once(
        call: &mut TaskCall,
        wakes: &Arc<WakeCount>,
    ) -> std::task::Poll<Result<Value, PasError>> {
        let waker = std::task::Waker::from(Arc::clone(wakes));
        let mut cx = std::task::Context::from_waker(&waker);
        Pin::new(call).poll(&mut cx)
    }

    #[derive(Default)]
    struct WakeCount(std::sync::atomic::AtomicUsize);

    impl std::task::Wake for WakeCount {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    // The future of a started task waits until the VM gives it the result, which wakes the
    // task that polled it; it then gives the result out once.
    #[test]
    fn task_call_gives_out_the_result_once_complete() {
        let q = Rc::new(ReleaseQueue::default());
        let shared = TaskShared::new(5, Rc::clone(&q));
        let mut call = TaskCall::started(Rc::clone(&shared), true);
        let wakes = Arc::new(WakeCount::default());
        assert!(poll_once(&mut call, &wakes).is_pending());
        shared.complete(Ok(Value::Int(42)));
        assert_eq!(wakes.0.load(Ordering::SeqCst), 1);
        assert!(matches!(
            poll_once(&mut call, &wakes),
            std::task::Poll::Ready(Ok(Value::Int(42)))
        ));
        assert!(matches!(
            poll_once(&mut call, &wakes),
            std::task::Poll::Ready(Err(PasError::Raise { ref message, .. })) if message == POLLED_AFTER_DONE
        ));
        drop(call);
        assert!(shared.is_dropped());
        assert_eq!(
            q.take_tasks(),
            vec![DroppedTask {
                id: 5,
                cancel: false,
                done: true,
                unread: 0
            }]
        );
    }

    // Dropped before its task finished, the future of `spawn_call` asks the VM to cancel the
    // task, and that of `spawn_detached` does not (docs/spec/extensions.md 5.7).
    #[test]
    fn dropping_an_unfinished_task_call_cancels_only_an_attached_task() {
        for (attached, cancel) in [(true, true), (false, false)] {
            let q = Rc::new(ReleaseQueue::default());
            let shared = TaskShared::new(9, Rc::clone(&q));
            drop(TaskCall::started(Rc::clone(&shared), attached));
            assert!(shared.is_dropped(), "{attached}");
            assert_eq!(
                q.take_tasks(),
                vec![DroppedTask {
                    id: 9,
                    cancel,
                    done: false,
                    unread: 0
                }],
                "{attached}"
            );
            assert!(q.is_empty(), "{attached}");
        }
    }

    // An exception the future never gave out is queued with the dropped future, and its
    // reference after it, so that it lives until the VM looked at it (W0030).
    #[test]
    fn unread_exception_is_queued_before_its_reference() {
        let q = Rc::new(ReleaseQueue::default());
        let shared = TaskShared::new(3, Rc::clone(&q));
        let call = TaskCall::started(Rc::clone(&shared), true);
        shared.complete(Err(PasError::Pascal(PasRef::from_raw(
            11,
            RefKind::Object,
            0,
            Rc::clone(&q),
        ))));
        assert!(q.is_empty());
        drop(call);
        assert_eq!(
            q.take_tasks(),
            vec![DroppedTask {
                id: 3,
                cancel: false,
                done: true,
                unread: 11
            }]
        );
        assert_eq!(q.take(), vec![(11, RefKind::Object)]);
    }

    // A task that could not start: its future is done at once with the failure.
    #[test]
    fn failed_task_call_is_done_at_once() {
        let mut call = TaskCall::failed(PasError::argument("no"));
        let wakes = Arc::new(WakeCount::default());
        assert!(matches!(
            poll_once(&mut call, &wakes),
            std::task::Poll::Ready(Err(PasError::Raise { ref class, .. })) if class == "EArgumentException"
        ));
    }
}
