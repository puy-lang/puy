//! Traits that form the boundary between the VM and the host environment (requirements §4.4;
//! design: `docs/design/host-interface.md`).
//!
//! - Both `puy-core` (no I/O) and `puy-runtime-*` (touches the OS) depend on this crate.
//! - `HostSet` bundles the per-capability traits (`Console`, `Env`, `Clock`, `Random`,
//!   `MemoryStats`, `Fs`, `Os`, `Process`) as `Option<Box<dyn Xxx>>`. `None` means "no permission / not
//!   available on this target"; which of the two, `HostSet::absent` records per capability.
//! - Host functions are split into synchronous ones (plain methods) and suspendable ones (returning
//!   `HostFuture`) (§4.3).
//! - `Send` is not required. An isolate runs on the thread that created it.
//!
//! This crate itself may depend on `std`, but does no I/O.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

mod dir_scope;
mod fs;
mod handle;
mod input_pipe;
mod io;
mod macos_payload;
mod manual_clock;
mod memfs;
mod os;
pub mod payload;
mod resources;
mod runtime_info;
mod settings;
mod websocket;
mod windows_manifest;

pub use dir_scope::{
    DirScope, MAX_SCOPE_LINKS, ScopeLinks, TreeDeletion, has_dot_dot, is_a_link, is_absolute,
    leads_out,
};
pub use fs::{
    DirEntry, DirReader, File, FileIdentity, FileLock, FileOwner, FileTimes, FileType, Fs,
    Metadata, OpenOptions, SeekFrom, SharedBytes, copied, no_creation_permissions, same_file,
};
pub use handle::{BorrowedOsHandle, OsHandlePin, OsHandleSource, OwnedOsHandle, RawOsHandle};
#[cfg(not(any(unix, windows)))]
pub use handle::{HostHandle, HostHandleOps, OwnedHostHandle};
pub use input_pipe::{InputPipe, InputReader, InputWriter};
pub use io::{
    ByteStream, CONTAINERS_UNSUPPORTED, Child, ClientVerification, ContainerChange,
    DEFAULT_TCP_OPTIONS, EnterNamespaces, ExitStatus, IdRange, InterfaceAddress, KillHow,
    LINUX_START_UNSUPPORTED, LinuxStart, MAX_UNIX_SOCKET_PATH, MountTarget, NamedPipeListener,
    Namespace, Net, NetworkInterface, OpenedProcess, PASSED_LISTENERS_VAR, PipeEnds, PipeNamespace,
    PollHandle, PollSets, PollSource, Process, ProcessDetails, Readiness, ServerVerification,
    Signal, SignalWatch, Signals, SilentSignalWatch, SocketOption, SocketOptionValue, SpawnSpec,
    SpawnUser, StdioSpec, TcpListener, TcpStream, TlsFailure, TlsHost, TlsTrustInfo,
    TlsTrustReplace, TlsTrustSettings, TlsVerifyError, UdpSocket, UnixListener, UnixStream,
    signal_watch_closed,
};
pub use macos_payload::{MACOS_PAYLOAD_RESERVED, link_macos_payload_section};
pub use manual_clock::{ClockOutOfRange, ClockSubscription, ManualClock, ManualClockView};
pub use memfs::MemoryFs;
pub use os::{Os, OsVersion, UserInfo, distinct_language_tags};
pub use resources::{
    NO_PACKAGE, PackageTranslations, ResourceGzip, ResourceInfo, Resources,
    check_name as check_resource_name, is_under as resource_is_under,
};
pub use runtime_info::{
    BuildInfo, IsolateSection, LoggingSection, ProcessSection, RUNTIME_INFO_SCHEMA,
    RUNTIME_INFO_SCHEMA_VERSION, RuntimeInfo, RuntimeSection, SHUTDOWN_GRACE_SETTING, TlsSection,
    byte_count, grace_millis, hex, runtime_build, runtime_libc, runtime_target,
};
pub use settings::{RuntimeSetting, RuntimeSettings, SettingSource};
pub use websocket::{WebSocketClient, WebSocketConnection, WebSocketEvent};
pub use windows_manifest::{link_windows_manifest, windows_manifest};

/// Kinds of host errors (`docs/design/host-interface.md` 3.3).
///
/// The mapping to Pascal exception classes lives in `puy-core` (`docs/spec/bytecode.md` chapter 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostErrorKind {
    /// A file or similar was not found.
    NotFound,
    /// OS permission denied.
    PermissionDenied,
    /// Tried to open a directory.
    IsDirectory,
    /// Already exists.
    AlreadyExists,
    /// Capability not available on this target.
    Unsupported,
    /// Refused by the embedder's permissions (§6.1).
    NoPermission,
    /// Interrupted.
    Interrupted,
    /// Anything else. `message` holds the OS text.
    Other,
    /// The remote endpoint refused the connection.
    ConnectionRefused,
    /// The connection was reset.
    ConnectionReset,
    /// The connection was aborted.
    ConnectionAborted,
    /// The operation requires an established connection.
    NotConnected,
    /// The address is already in use.
    AddrInUse,
    /// The address is unavailable on this host.
    AddrNotAvailable,
    /// The reading end of the pipe or the receiving end of the connection was closed.
    BrokenPipe,
    /// The OS reported a timeout, for example after TCP exhausted its retransmissions.
    /// Stream deadlines (`ReadTimeout` and `WriteTimeout`) raise `ETimeoutError`.
    TimedOut,
    /// Name resolution could not find the host.
    HostNotFound,
    /// The network cannot be reached.
    NetworkUnreachable,
    /// The host cannot be reached.
    HostUnreachable,
    /// The caller supplied an invalid argument.
    InvalidInput,
    /// The operation cannot run in the current host state.
    InvalidOperation,
    /// The host has no memory for the data of the operation (a buffer allocated under the mark of
    /// [`alloc`] was refused).
    OutOfMemory,
    /// A name leads out of the directory it must stay in ([`DirScope`]). `message` says which part.
    PathEscapes,
}

/// A host error. It only carries OS information and knows nothing of Pascal exception classes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostError {
    pub kind: HostErrorKind,
    /// OS error code (§8.3).
    pub os_code: Option<i32>,
    /// English message (§13.1).
    pub message: String,
}

impl HostError {
    pub fn new(kind: HostErrorKind, message: impl Into<String>) -> Self {
        HostError {
            kind,
            os_code: None,
            message: message.into(),
        }
    }

    pub fn with_os_code(mut self, code: Option<i32>) -> Self {
        self.os_code = code;
        self
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(HostErrorKind::Unsupported, message)
    }

    /// The error of a buffer the allocator refused under the mark of [`alloc`].
    pub fn out_of_memory() -> Self {
        Self::new(HostErrorKind::OutOfMemory, "out of memory")
    }

    pub fn other(message: impl Into<String>) -> Self {
        Self::new(HostErrorKind::Other, message)
    }

    /// Builds from a `std::io::Error`. The kind is mapped from `ErrorKind`; the OS text goes into
    /// `message`.
    pub fn from_io(err: &std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let kind = match err.kind() {
            K::NotFound => HostErrorKind::NotFound,
            K::PermissionDenied => HostErrorKind::PermissionDenied,
            K::IsADirectory => HostErrorKind::IsDirectory,
            K::AlreadyExists => HostErrorKind::AlreadyExists,
            K::Unsupported => HostErrorKind::Unsupported,
            K::Interrupted => HostErrorKind::Interrupted,
            K::ConnectionRefused => HostErrorKind::ConnectionRefused,
            K::ConnectionReset => HostErrorKind::ConnectionReset,
            K::ConnectionAborted => HostErrorKind::ConnectionAborted,
            K::NotConnected => HostErrorKind::NotConnected,
            K::AddrInUse => HostErrorKind::AddrInUse,
            K::AddrNotAvailable => HostErrorKind::AddrNotAvailable,
            K::BrokenPipe => HostErrorKind::BrokenPipe,
            K::TimedOut => HostErrorKind::TimedOut,
            K::NetworkUnreachable => HostErrorKind::NetworkUnreachable,
            K::HostUnreachable => HostErrorKind::HostUnreachable,
            _ => HostErrorKind::Other,
        };
        HostError {
            kind,
            os_code: err.raw_os_error(),
            message: err.to_string(),
        }
    }

    /// The error `err` of one step of a longer operation: the message is `step`, a colon and the
    /// fixed text.
    pub fn at_step(step: &str, err: &std::io::Error) -> Self {
        let error = Self::from_io(err);
        let message = format!("{step}: {}", error.fixed_text());
        HostError { message, ..error }
    }

    /// Whether the message is the one [`HostError::at_step`] makes, to show as it is.
    pub fn names_step(&self) -> bool {
        // The text of an OS never ends like this: it is not the fixed text
        self.kind != HostErrorKind::Other
            && self.message.ends_with(&format!(": {}", self.fixed_text()))
    }

    /// Fixed English text (`docs/spec/diagnostics.md` 4.11). `Other` returns the OS text as is,
    /// and the kinds whose text the host wrote itself their message.
    pub fn fixed_text(&self) -> &str {
        match self.kind {
            HostErrorKind::NotFound => "file not found",
            HostErrorKind::PermissionDenied => "permission denied",
            HostErrorKind::IsDirectory => "is a directory",
            HostErrorKind::Interrupted => "interrupted",
            HostErrorKind::AlreadyExists => "already exists",
            HostErrorKind::Unsupported => "not supported",
            HostErrorKind::NoPermission => "permission not granted",
            HostErrorKind::Other
            | HostErrorKind::InvalidInput
            | HostErrorKind::InvalidOperation
            | HostErrorKind::PathEscapes => &self.message,
            HostErrorKind::OutOfMemory => "out of memory",
            HostErrorKind::ConnectionRefused => "connection refused",
            HostErrorKind::ConnectionReset => "connection reset",
            HostErrorKind::ConnectionAborted => "connection aborted",
            HostErrorKind::NotConnected => "not connected",
            HostErrorKind::AddrInUse => "address in use",
            HostErrorKind::AddrNotAvailable => "address not available",
            HostErrorKind::BrokenPipe => "broken pipe",
            HostErrorKind::TimedOut => "timed out",
            HostErrorKind::HostNotFound => "host not found",
            HostErrorKind::NetworkUnreachable => "network unreachable",
            HostErrorKind::HostUnreachable => "host unreachable",
        }
    }
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HostError {}

/// The `Future` returned by suspendable host functions (`docs/design/host-interface.md` 3.2).
///
/// Requires `'static` (it is stored in a task). Does not require `Send`.
pub type HostFuture<T> = Pin<Box<dyn Future<Output = Result<T, HostError>> + 'static>>;

/// Turns an already-completed result into a `HostFuture` (all M1 implementations complete
/// immediately).
pub fn ready<T: 'static>(result: Result<T, HostError>) -> HostFuture<T> {
    Box::pin(Ready(Some(result)))
}

struct Ready<T>(Option<Result<T, HostError>>);

impl<T> Future for Ready<T> {
    type Output = Result<T, HostError>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Ready(
            self.get_mut()
                .0
                .take()
                .expect("HostFuture polled after completion"),
        )
    }
}

impl<T> Unpin for Ready<T> {}

/// What a deadline or a cancellation does to a suspendable call that has not completed
/// (`docs/design/extensions.md` 3.7; requirements §7.1). Recorded with each suspendable function;
/// the scheduler reads it once deadlines and cancellation exist (M5c).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CancelMode {
    /// The `Future` is dropped and the exception raised at once (sockets, pipes, timers).
    #[default]
    Drop,
    /// The exception is raised at once; the `Future` runs to completion behind and its result is
    /// dropped (operations without side effects, such as name resolution).
    Detach,
    /// The exception is raised once the `Future` completes (regular files), unless the scope
    /// allows abandoning blocking operations.
    Complete,
}

/// Standard output or standard error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutStream {
    Stdout,
    Stderr,
}

/// Standard I/O (suspendable).
///
/// - `write` does not buffer; it writes out the given bytes immediately (the VM owns the stdout
///   buffer; `docs/spec/semantics.md` 6.1). `bytes` has already been converted to UTF-8 by the VM.
/// - `read` reads up to `max` bytes of stdin as they come (fewer than `max` is fine, such as one
///   line typed at a terminal) and returns them as is; an empty result is the end of input. The
///   VM owns the input buffer: it cuts lines and decodes UTF-8 (`docs/spec/semantics.md` 6.2,
///   `docs/design/stdlib.md` 3.7). `max` is at least 1.
pub trait Console {
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()>;

    /// `write` where the isolate cannot go on with anything else until it is done: the last
    /// output of a run, the output written out before a warning, a callback from an extension.
    /// The VM polls the future in place, in a loop or only once. A host whose writes wait for the
    /// event loop of the same thread (a pipe of the browser) takes the bytes here without
    /// waiting, and reports a failure of theirs itself at the end of the run.
    fn write_in_place(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        self.write(stream, bytes)
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>>;

    /// Whether `stream` is a terminal (synchronous). `false` by default: a console that gathers
    /// the output or serves the input itself (the browser, the tests) is none.
    fn is_terminal(&mut self, stream: StdStream) -> bool {
        let _ = stream;
        false
    }

    /// The size of the terminal of the standard streams (synchronous), or `Unsupported` when
    /// none of them is a terminal that tells it.
    fn terminal_size(&mut self) -> Result<TerminalSize, HostError> {
        Err(HostError::unsupported(NO_TERMINAL_SIZE))
    }

    /// Puts the terminal of standard input into raw mode (synchronous;
    /// `docs/spec/stdlib/Puy.Console/README.md` 5): `read` gives each key as it is typed, without
    /// echo. Returns the number to pass to [`Console::leave_raw_mode`]. Several may be entered at
    /// once: the terminal follows the one entered last. `Unsupported` when standard input is not
    /// a terminal. Whatever ends the program, the runtime puts the terminal back.
    fn enter_raw_mode(&mut self, mode: RawMode) -> Result<u64, HostError> {
        let _ = mode;
        Err(HostError::unsupported(STDIN_NOT_TERMINAL))
    }

    /// Ends the raw mode [`Console::enter_raw_mode`] numbered `id`: the terminal follows the one
    /// entered last of those left, or goes back to how it was before the first. A number already
    /// left does nothing. A terminal that is gone is not a failure.
    fn leave_raw_mode(&mut self, id: u64) {
        let _ = id;
    }
}

/// The message of [`Console::terminal_size`] without a terminal.
pub const NO_TERMINAL_SIZE: &str = "none of the standard streams is a terminal with a size";
/// The message of [`Console::enter_raw_mode`] without a terminal.
pub const STDIN_NOT_TERMINAL: &str = "standard input is not a terminal";

/// A standard stream ([`Console::is_terminal`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdStream {
    Input,
    Output,
    Error,
}

/// The size of a terminal in characters. Both are at least 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub columns: u16,
    pub rows: u16,
}

/// How the raw mode of a terminal treats the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RawMode {
    /// Ctrl+C is read as the byte 3 instead of interrupting the program.
    pub ctrl_c_as_byte: bool,
}

/// Where the records of the log go (`docs/design/logging.md` 4.2, 4.3): the runtime opens the
/// output the settings name (standard error, standard output, a file) and every isolate of the
/// process writes to the same one.
///
/// - `write_record` writes one record, already formatted (a line of text and its trailing lines,
///   or a line of JSON, each ending with a newline), and returns only once all of it is written.
///   The records of the isolates are written one at a time, so that two never mix.
/// - The isolate writes out its buffer of standard output before it calls it, so the order of the
///   two holds when they go to the same stream.
/// - It is called on the isolate's thread and is short: it is not a wait of the host
///   (`docs/spec/tasks.md` 5.5).
pub trait LogSink {
    fn write_record(&mut self, bytes: &[u8]) -> Result<(), HostError>;

    /// Writes a runtime warning. A test runner can use the callback to get the `puy.log/1`
    /// JSON object without a trailing newline, regardless of the format of `bytes`.
    fn write_runtime_warning(
        &mut self,
        bytes: &[u8],
        _json: &dyn Fn() -> String,
    ) -> Result<(), HostError> {
        self.write_record(bytes)
    }
}

/// Reading environment variables (synchronous). Writing is not the host's: an isolate keeps its
/// own table of changes and leaves the process's variables alone (`docs/design/stdlib.md` 3.4.3).
///
/// If a name or a value is not a valid OS string, invalid parts become U+FFFD as with
/// `to_string_lossy`.
pub trait Env {
    /// The value of `name`; `Ok(None)` if unset. If the name is empty or contains `=` / `#0`, the
    /// VM does not call the host (`docs/spec/bytecode.md` 2.6).
    fn get(&mut self, name: &str) -> Result<Option<String>, HostError>;
    /// Every variable as `(name, value)`, in the OS's order.
    fn vars(&mut self) -> Result<Vec<(String, String)>, HostError>;
    /// Whether names that differ only in case name the same variable (Windows). The isolate's
    /// own changes follow the same rule.
    fn ignores_case(&self) -> bool {
        false
    }
}

/// Clock (synchronous; requirements §8.8).
pub trait Clock {
    /// Wall clock. Nanoseconds since the UNIX epoch.
    fn wall_nanos(&mut self) -> Result<i64, HostError>;
    /// Monotonic clock. Nanoseconds since an arbitrary origin.
    fn monotonic_nanos(&mut self) -> Result<u64, HostError>;
    /// The monotonic clock of real time the VM watches with (the long call of the host, W0029;
    /// the grace period at the end; `docs/spec/tasks.md` 5.5, 8.3), in nanoseconds since an
    /// arbitrary origin. By default the monotonic clock itself; a clock moved on by hand
    /// ([`ManualClock`]) gives real time here. A clock that moves on by itself
    /// ([`Clock::advances_by_itself`]) keeps the two on one time line (the same origin and
    /// pace): the VM then compares the program's timers with this clock too
    /// (`Isolate::next_timer`).
    fn watch_nanos(&mut self) -> Result<u64, HostError> {
        self.monotonic_nanos()
    }
    /// Whether the monotonic clock moves on by itself (`true` by default). When it does not
    /// ([`ManualClock`]), the runtime does not wait for the program's timers in real time
    /// (`Isolate::next_timer` leaves them out; `Isolate::next_program_timer` gives them).
    fn advances_by_itself(&self) -> bool {
        true
    }
    /// The offset of the local time from UTC, in seconds (east positive), at the instant
    /// `utc_nanos` (nanoseconds since the UNIX epoch): asked for each instant, since daylight
    /// saving time changes it. A runtime computes it in the zone of [`Clock::local_zone`] with
    /// the bundled time zone data when it has the zone, and asks the OS otherwise. `None` when
    /// the target cannot tell (an embedding that gives no time zone): the local time is then UTC
    /// (`docs/spec/stdlib/System.SysUtils/DateTime.md` 2).
    fn local_offset(&mut self, utc_nanos: i64) -> Result<Option<i32>, HostError> {
        let _ = utc_nanos;
        Ok(None)
    }

    /// The current time zone as the host names it (`docs/design/apps.md` 4.4): taken once,
    /// when the process starts, and the same for every call after. An embedding that knows the
    /// zone gives its name here (and the offsets in [`Clock::local_offset`]).
    fn local_zone(&mut self) -> Result<LocalZone, HostError> {
        Ok(LocalZone::Unknown)
    }

    /// The clock as `Any`, for a wrapper that replaces its own settings rather than wrapping
    /// itself again (`TTestClock.SetLocalZone`). `None` by default.
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }
}

/// The current time zone of a [`Clock`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalZone {
    /// An IANA name (`Asia/Tokyo`), whether or not the bundled data has it.
    Name(String),
    /// A rule in the POSIX form of `TZ` (`JST-9`, `EST5EDT,M3.2.0,M11.1.0`).
    Posix(String),
    /// The host cannot name it: the offsets are the OS's, or UTC.
    Unknown,
}

/// Source of randomness (synchronous; §8.9). Failure is a `HostError`, which the VM treats as a
/// fatal error ([`random_failure`]).
pub trait Random {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), HostError>;

    /// The hash seed of an isolate made with `HashSeed::FromHost` (`docs/spec/equality.md` 7.1).
    /// The seed is one per process: by default, 8 bytes taken with `fill` the first time any
    /// `Random` is asked, and the same value every time after, so every isolate of the process
    /// hashes alike. A failure is returned and leaves the seed to be taken by the next call.
    fn hash_seed(&mut self) -> Result<u64, HostError> {
        static SEED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        if let Some(s) = SEED.get() {
            return Ok(*s);
        }
        let mut buf = [0; 8];
        self.fill(&mut buf)?;
        // Another thread may have set it meanwhile: its value wins, so all agree
        Ok(*SEED.get_or_init(|| u64::from_le_bytes(buf)))
    }
}

/// The message of the fatal error (F0001) when the source of random numbers fails (§8.9: never a
/// weaker substitute): the one text for the isolate's hash seed and an extension's random bytes
/// (`docs/design/crypto.md` 7).
pub fn random_failure(e: &HostError) -> String {
    format!("random source failed: {}", e.message)
}

/// Process-wide memory usage (§5.12). Implemented by the runtime's allocator wrapper.
/// Values that cannot be obtained are `None`.
pub trait MemoryStats {
    fn current(&self) -> Option<usize>;
    fn peak(&self) -> Option<usize>;
    fn limit(&self) -> Option<usize>;
    /// Bytes kept below the process limit for runtime allocations. `None` means unspecified.
    fn reserve(&self) -> Option<usize> {
        None
    }
    /// Changes the limit of the process (`TMemory.SetLimit`; `docs/spec/isolates.md` 15.4):
    /// `None` is no limit. By default the host refuses (`ENotSupportedException`).
    fn set_limit(&self, limit: Option<usize>) -> Result<(), HostError> {
        let _ = limit;
        Err(HostError::unsupported(
            "the host does not allow changing the memory limit of the process",
        ))
    }
}

/// The mark of an allocation whose failure the caller handles (`docs/design/host-interface.md`
/// 3.8). The VM makes its fallible allocations (`try_reserve` of the buffers of Pascal values,
/// which fail with `EOutOfMemory`) inside [`fallible`]; a runtime's global allocator wrapper
/// reads [`in_fallible`] when the system allocator refuses, and treats a refusal outside the mark
/// as the fatal failure of an allocation inside Rust (F0003). An embedder's allocator may ignore
/// the mark.
pub mod alloc {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicIsize, Ordering};

    /// The bytes in use that the threads have moved here. Signed: a block counted on a thread that
    /// has not moved it yet may be freed on another, which brings this below 0.
    static ALLOCATED: AtomicIsize = AtomicIsize::new(0);
    static PEAK: AtomicIsize = AtomicIsize::new(0);

    /// The most bytes, up or down, that a thread counts on its own before it moves them to the
    /// counters of the process. Counting every allocation on those made the threads wait for each
    /// other: compiling on 4 threads was slower than on one
    /// (`docs/notes/benchmark-m7c/M7-162.md`).
    const BATCH: isize = 16 * 1024;

    /// What the current thread has counted since it last moved its count to the process.
    struct Local {
        pending: Cell<isize>,
        /// The largest `pending` has been since then (at least 0), so that the peak is exact while
        /// only one thread allocates.
        high: Cell<isize>,
        /// [`BATCH`] while the guard of the thread is registered; 0 before that and once the
        /// thread is ending, when every count is moved at once.
        batch: Cell<isize>,
        /// Whether registering the guard has been tried.
        registered: Cell<bool>,
    }

    /// Moves the count of its thread to the process when the thread ends.
    struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            LOCAL.with(|l| {
                l.settle();
                l.batch.set(0);
            });
        }
    }

    thread_local! {
        // A const initializer with no destructor: the allocator may use it at any time, even from
        // the destructors of other thread-locals
        static LOCAL: Local = const {
            Local {
                pending: Cell::new(0),
                high: Cell::new(0),
                batch: Cell::new(0),
                registered: Cell::new(false),
            }
        };
        static GUARD: Guard = const { Guard };
    }

    impl Local {
        #[inline]
        fn count(&self, change: isize) {
            let pending = self.pending.get() + change;
            self.pending.set(pending);
            if pending > self.high.get() {
                self.high.set(pending);
            }
            if pending.abs() > self.batch.get() {
                self.overflow();
            }
        }

        #[cold]
        fn overflow(&self) {
            self.settle();
            // Marked first: were registering ever to allocate, that is counted without coming here
            // again. Once the guard is gone the thread keeps `batch` at 0. (A thread that first
            // allocates after its destructors have run registers too late: up to a batch of its
            // count is lost.)
            if !self.registered.replace(true) && GUARD.try_with(|_| ()).is_ok() {
                self.batch.set(BATCH);
            }
        }

        /// Moves the count to the process.
        fn settle(&self) {
            let before = ALLOCATED.fetch_add(self.pending.replace(0), Ordering::Relaxed);
            let top = before + self.high.replace(0);
            if top > PEAK.load(Ordering::Relaxed) {
                PEAK.fetch_max(top, Ordering::Relaxed);
            }
        }
    }

    /// Shared allocator accounting for the runtimes. An executable installs this as its global
    /// allocator or delegates to it from a wrapper that handles allocation failures.
    pub struct CountingAlloc;

    // SAFETY: delegates to System; the accounting only records successful allocations and
    // resizings.
    unsafe impl GlobalAlloc for CountingAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let ptr = unsafe { System.alloc(layout) };
            if !ptr.is_null() {
                count_alloc(layout.size());
            }
            ptr
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            count_free(layout.size());
            unsafe { System.dealloc(ptr, layout) }
        }

        /// The system's own resizing, which grows a block in place when it can instead of
        /// copying it (the default of `GlobalAlloc` always allocates anew and copies). The
        /// usage moves by the difference of the sizes, only when the system resized; a refusal
        /// leaves the block and the usage as they were.
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let p = unsafe { System.realloc(ptr, layout, new_size) };
            if !p.is_null() {
                count_resize(layout.size(), new_size);
            }
            p
        }
    }

    /// Records a successful allocation of `size` bytes in the process-wide usage. The one rule
    /// of the accounting, shared by [`CountingAlloc`] and a runtime's wrapper that serves some
    /// blocks without it (the cache per thread of the musl builds): the usage is the sum of
    /// the sizes asked for, whatever the system rounded them to or kept aside.
    pub fn count_alloc(size: usize) {
        LOCAL.with(|l| l.count(size as isize));
    }

    /// Records the release of a block of `size` bytes counted by [`count_alloc`].
    pub fn count_free(size: usize) {
        LOCAL.with(|l| l.count(-(size as isize)));
    }

    /// Records a successful resizing of a counted block from `old` to `new` bytes: the usage
    /// moves by the difference.
    pub fn count_resize(old: usize, new: usize) {
        LOCAL.with(|l| l.count(new as isize - old as isize));
    }

    /// Moves what the current thread has counted to the process. For a thread about to wait for
    /// long, whose count the others would miss meanwhile.
    pub fn settle() {
        LOCAL.with(Local::settle);
    }

    /// Process-wide usage of an executable using [`CountingAlloc`] as its global allocator. The
    /// count of the calling thread is exact; each other thread may hold up to 16 KiB ([`BATCH`])
    /// that is not in it yet (`docs/design/host-interface.md` 3.8).
    pub struct ProcessMemory;

    impl super::MemoryStats for ProcessMemory {
        fn current(&self) -> Option<usize> {
            let used = ALLOCATED.load(Ordering::Relaxed) + LOCAL.with(|l| l.pending.get());
            Some(used.max(0) as usize)
        }

        fn peak(&self) -> Option<usize> {
            LOCAL.with(Local::settle);
            Some(PEAK.load(Ordering::Relaxed) as usize)
        }

        fn limit(&self) -> Option<usize> {
            None
        }
    }

    thread_local! {
        // A const initializer with no destructor: reading it from inside the global allocator
        // allocates nothing
        static FALLIBLE: Cell<bool> = const { Cell::new(false) };
    }

    /// Runs `f`, whose allocations may fail without ending the process, under the mark.
    pub fn fallible<R>(f: impl FnOnce() -> R) -> R {
        let outer = FALLIBLE.with(|m| m.replace(true));
        let r = f();
        FALLIBLE.with(|m| m.set(outer));
        r
    }

    /// Whether the current thread is inside [`fallible`].
    pub fn in_fallible() -> bool {
        FALLIBLE.with(Cell::get)
    }
}

/// Why a capability of a `HostSet` is `None` (`docs/design/stdlib.md` 3.4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Absent {
    /// The target does not have it (the file system in the browser).
    Unsupported,
    /// The embedder did not grant it (§6.1). The default: a capability nobody passed is one not
    /// granted.
    #[default]
    NoPermission,
}

impl Absent {
    /// The error an operation of the missing capability fails with.
    pub fn error(self, what: &str) -> HostError {
        match self {
            Absent::Unsupported => {
                HostError::unsupported(format!("{what} is not available on this target"))
            }
            Absent::NoPermission => HostError::new(
                HostErrorKind::NoPermission,
                format!("{what} is not permitted by the host"),
            ),
        }
    }
}

/// A capability of a `HostSet` (one per field).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    Console,
    Env,
    Clock,
    Random,
    Memory,
    Fs,
    Os,
    Process,
    Net,
}

impl Capability {
    /// Every capability, in the order of the fields of `HostSet`.
    pub const ALL: [Capability; 9] = [
        Capability::Console,
        Capability::Env,
        Capability::Clock,
        Capability::Random,
        Capability::Memory,
        Capability::Fs,
        Capability::Os,
        Capability::Process,
        Capability::Net,
    ];

    /// The name of the field (`fs`), also used in error messages.
    pub fn name(self) -> &'static str {
        match self {
            Capability::Console => "console",
            Capability::Env => "env",
            Capability::Clock => "clock",
            Capability::Random => "random",
            Capability::Memory => "memory",
            Capability::Fs => "fs",
            Capability::Os => "os",
            Capability::Process => "process",
            Capability::Net => "net",
        }
    }
}

/// Why each capability would be missing (read only for those that are `None`). The runtime that
/// builds a `HostSet` marks what its target lacks as `Unsupported`; the rest stay `NoPermission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AbsentSet {
    pub console: Absent,
    pub env: Absent,
    pub clock: Absent,
    pub random: Absent,
    pub memory: Absent,
    pub fs: Absent,
    pub os: Absent,
    pub process: Absent,
    pub net: Absent,
}

impl AbsentSet {
    /// Every capability `Unsupported` (a runtime then lists what it has).
    pub fn unsupported() -> Self {
        let u = Absent::Unsupported;
        AbsentSet {
            console: u,
            env: u,
            clock: u,
            random: u,
            memory: u,
            fs: u,
            os: u,
            process: u,
            net: u,
        }
    }

    pub fn get(&self, cap: Capability) -> Absent {
        match cap {
            Capability::Console => self.console,
            Capability::Env => self.env,
            Capability::Clock => self.clock,
            Capability::Random => self.random,
            Capability::Memory => self.memory,
            Capability::Fs => self.fs,
            Capability::Os => self.os,
            Capability::Process => self.process,
            Capability::Net => self.net,
        }
    }
}

/// The I/O backend in use. The variants follow the ordinals of `Puy.Platform.TIOBackend`,
/// whose first variant, `Auto`, is only a setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum IoBackend {
    Epoll = 1,
    Kqueue,
    Iocp,
    Poll,
    Select,
    #[default]
    Unavailable,
}

impl IoBackend {
    /// The name of the value of `Puy.Platform.TIOBackend` (`IOCP`, `Select`, …).
    pub fn name(self) -> &'static str {
        match self {
            IoBackend::Epoll => "Epoll",
            IoBackend::Kqueue => "Kqueue",
            IoBackend::Iocp => "IOCP",
            IoBackend::Poll => "Poll",
            IoBackend::Select => "Select",
            IoBackend::Unavailable => "Unavailable",
        }
    }
}

/// Runs CPU-heavy or blocking work of an extension off the isolate's thread.
pub trait Offload {
    /// Runs `job` on a thread of the runtime's pool, or at once when the isolate may do work
    /// where it is called ([`HostSet::inline`]) or the runtime has no threads.
    /// Dropping the returned future discards the result without stopping the job.
    fn run(&self, job: Box<dyn FnOnce() + Send>) -> HostFuture<()>;
    /// A new serial worker (`docs/design/data.md` 5.1): one thread of its own that runs the jobs
    /// put on it one after another, in the order they came. A runtime without threads gives an
    /// [`InlineLane`]. An error when the thread cannot be started.
    fn lane(&self) -> Result<Box<dyn Lane>, HostError>;
}

/// A serial worker (returned by [`Offload::lane`]): what a resource that must stay on one thread
/// (a database connection) runs its operations on. Dropping it lets the thread finish the jobs
/// already put on it, then end.
pub trait Lane {
    /// Runs `job` on the worker's thread after the jobs put on it before, even when the isolate
    /// has no other task ([`HostSet::inline`]), so that every job of the lane runs on the same
    /// thread. Dropping the returned future discards the result without stopping the job.
    fn run(&self, job: Box<dyn FnOnce() + Send>) -> HostFuture<()>;
}

/// The lane of a runtime without threads: each job is run at once where it is put, which keeps
/// the order of the jobs.
#[derive(Debug, Default, Clone, Copy)]
pub struct InlineLane;

impl Lane for InlineLane {
    fn run(&self, job: Box<dyn FnOnce() + Send>) -> HostFuture<()> {
        job();
        ready(Ok(()))
    }
}

/// Bundle of host capabilities (`docs/design/host-interface.md` 3.1). `None` means "no permission /
/// not available on this target"; `absent` says which.
#[derive(Default)]
pub struct HostSet {
    pub console: Option<Box<dyn Console>>,
    pub env: Option<Box<dyn Env>>,
    pub clock: Option<Box<dyn Clock>>,
    pub random: Option<Box<dyn Random>>,
    pub memory: Option<Box<dyn MemoryStats>>,
    pub fs: Option<Box<dyn Fs>>,
    pub os: Option<Box<dyn Os>>,
    pub process: Option<Box<dyn Process>>,
    pub net: Option<Box<dyn Net>>,
    /// The host's own WebSocket client (the browser's; `docs/design/wasm.md` 4.7). `None`:
    /// `Puy.Net.WebSocket` speaks the protocol itself over `net`.
    pub websocket: Option<Box<dyn WebSocketClient>>,
    /// Where the records of the log go (`docs/design/logging.md` 4.2). `None`: they go to the
    /// standard error of `console`, and without a console nowhere.
    pub log: Option<Box<dyn LogSink>>,
    /// How `TSignals.Watch` receives signals. `None`: watching succeeds and nothing arrives
    /// ([`SilentSignalWatch`]). Not a capability a program can ask about (`TCapabilities.Process`
    /// tells whether it can start children). While the program watches a signal, the signal's
    /// default action is not taken (Ctrl+C no longer ends the process): an embedder that does not
    /// want that leaves this `None`, whatever `process` is.
    pub signals: Option<Box<dyn Signals>>,
    pub absent: AbsentSet,
    /// The test runner's side of the isolate of a test (`puy test`); `None` elsewhere. Not a
    /// capability the embedder grants: what `Puy.Testing` asks the runner.
    pub test: Option<Box<dyn TestRunner>>,
    /// How the isolate starts other isolates (`TIsolate.Run`; `docs/spec/isolates.md` 12.8):
    /// shared by every isolate the runtime starts. `None`: isolates cannot be started here
    /// (`ENotSupportedException`).
    pub isolates: Option<std::sync::Arc<dyn IsolateHost>>,
    /// Whether the isolate has no other task to switch to, so that a suspendable call may be
    /// done where it is called (`docs/design/host-interface.md` 3.2). The isolate keeps it up to
    /// date; a capability that does work off the isolate's thread holds a clone and reads it.
    pub inline: InlineHint,
    /// Where extensions run blocking or CPU-heavy work. `None`: run inline.
    pub offload: Option<Box<dyn Offload>>,
    /// The runtime's actual I/O backend, if the embedder supplied one.
    pub io_backend: IoBackend,
    /// The wait sets of the backends other than `io_backend` a `TPoll` may name
    /// (`docs/design/net.md` 9.3). `None`: only the reactor's.
    pub poll_sets: Option<Box<dyn PollSets>>,
    /// What a runtime gives the extensions of its own target, found by their type
    /// (`docs/design/host-interface.md` 3.1): the sender of the requests of `THTTPClient` in the
    /// browser, for one. Empty by default.
    pub extras: HostExtras,
}

/// Values a runtime adds to a [`HostSet`] for the extensions of its target, one of each type
/// (`docs/design/host-interface.md` 3.1). The type that keys a value is the agreement between the
/// runtime that adds it and the extension that looks it up; neither `puy-host` nor `puy-core` knows
/// it.
#[derive(Default)]
pub struct HostExtras {
    values: Vec<Box<dyn std::any::Any>>,
}

impl HostExtras {
    /// Adds `value`, in place of the value of the same type if there was one.
    pub fn insert<T: std::any::Any>(&mut self, value: T) {
        match self.get_mut::<T>() {
            Some(old) => *old = value,
            None => self.values.push(Box::new(value)),
        }
    }

    /// The value of the type `T`, if a runtime added one.
    pub fn get<T: std::any::Any>(&self) -> Option<&T> {
        self.values.iter().find_map(|v| v.downcast_ref())
    }

    /// The value of the type `T`, if a runtime added one.
    pub fn get_mut<T: std::any::Any>(&mut self) -> Option<&mut T> {
        self.values.iter_mut().find_map(|v| v.downcast_mut())
    }
}

/// Why this run has no [`Process`], for the user: a runtime that knows better than "not available
/// on this target" adds it to [`HostSet::extras`] (the browser's, whose page may say why).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessUnavailable(pub String);

/// What the VM hands the host to start an isolate with (`docs/spec/isolates.md` 12.2): opaque
/// to the host, which gives it back to the VM on the thread the isolate runs on
/// (`Isolate::from_start` of `puy-core`).
pub struct IsolateStart {
    start: Box<dyn std::any::Any + Send>,
    number: u64,
}

impl IsolateStart {
    /// Wraps what the VM starts the isolate numbered `number` from (`docs/spec/isolates.md`
    /// 12.7).
    pub fn new<T: std::any::Any + Send>(number: u64, start: T) -> IsolateStart {
        IsolateStart {
            start: Box::new(start),
            number,
        }
    }

    /// The number of the isolate (from 1 within its root), for the name of its thread
    /// (`puy-isolate-<number>`).
    pub fn number(&self) -> u64 {
        self.number
    }

    /// What [`IsolateStart::new`] wrapped, if it is a `T`.
    pub fn into_inner<T: std::any::Any>(self) -> Option<Box<T>> {
        self.start.downcast().ok()
    }
}

impl fmt::Debug for IsolateStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IsolateStart")
    }
}

/// Starting isolates (`docs/design/host-interface.md` 3.5, `docs/spec/isolates.md` 12.8): the
/// runtime owns the threads (`puy-core` makes none; §4.4).
pub trait IsolateHost: Send + Sync {
    /// Starts an isolate from `start` and runs it to its end: on a thread of its own (native),
    /// or among the other isolates of the thread. An error when it cannot be started (the
    /// future of the isolate then fails with `EIsolateInitError`).
    fn spawn(&self, start: IsolateStart) -> Result<(), HostError>;
    /// The capabilities of a new isolate, made on the thread it runs on (the host factory of
    /// `docs/design/isolates.md` 3.1). Its `isolates` is set by the VM.
    fn host_set(&self) -> HostSet;
    /// How many isolates can run at once (`TCapabilities.ParallelThreads`).
    fn parallelism(&self) -> u32;
    /// The next isolate `spawn` was asked for that the root isolate is to run among its own
    /// slices, on its thread (a host without threads; `docs/spec/isolates.md` 16). `None`: there
    /// is none, or the host runs its isolates itself.
    fn take_start(&self) -> Option<IsolateStart> {
        None
    }
}

/// The mark "the call may be done where it is called" (`docs/spec/tasks.md` 3): set while the
/// isolate has no task besides the running one (none runnable, none waiting). A host that runs a
/// call on a thread of its own may then do it at once instead, saving the hand-over; with the
/// mark clear, a call that can block should not block the isolate's thread. The mark is only a
/// permission: a host may ignore it (the browser always waits). Shared by clones; not `Send`, as
/// the isolate and its `HostSet` stay on one thread.
#[derive(Debug, Clone)]
pub struct InlineHint(std::rc::Rc<std::cell::Cell<bool>>);

impl Default for InlineHint {
    /// Set: an isolate starts with its program task alone.
    fn default() -> Self {
        InlineHint(std::rc::Rc::new(std::cell::Cell::new(true)))
    }
}

impl InlineHint {
    /// Whether a call may be done where it is called.
    pub fn get(&self) -> bool {
        self.0.get()
    }

    /// Sets the mark (the isolate does, as its tasks come and go).
    pub fn set(&self, inline: bool) {
        self.0.set(inline);
    }
}

/// What `puy test` does for the isolate of a test (`docs/spec/test.md` 12): the snapshots of
/// `Puy.Testing.AssertSnapshot`, whose files only the runner reads and writes; and what
/// `puy bench` does for the isolate of a benchmark (`docs/spec/test.md` 15): the number of times
/// it runs and its timer (`Puy.Testing.TBenchmark`).
pub trait TestRunner {
    /// Compares `actual` with the stored snapshot of the running test named by `name` (`None`:
    /// the next of the unnamed ones), made by the call at `file`:`line`. `Ok(None)` when they are
    /// equal or the snapshot was written (`--update`), `Ok(Some(message))` when the test fails
    /// with `message` (a different or missing snapshot), `Err` when its file cannot be read or
    /// written.
    fn snapshot(
        &mut self,
        name: Option<&str>,
        actual: &str,
        file: &str,
        line: u32,
    ) -> Result<Option<String>, HostError>;

    /// `TBenchmark.N`: the number of times the running benchmark runs the code it measures.
    /// `None` when no benchmark is running (a test).
    fn bench_iterations(&mut self) -> Option<i64> {
        None
    }

    /// Whether the timer of the running benchmark runs: a start then does nothing, and the
    /// caller leaves the peak of the heap as it is.
    fn bench_timer_running(&mut self) -> bool {
        false
    }

    /// Starts, stops or resets the timer of the running benchmark. `used` is the isolate's heap
    /// in bytes at the call, and `peak` the most it held since the last start or reset (the
    /// caller resets the peak at a start and a reset).
    fn bench_timer(&mut self, op: BenchTimer, used: usize, peak: usize) {
        let _ = (op, used, peak);
    }
}

/// What [`TestRunner::bench_timer`] does: `TBenchmark.StartTimer`, `StopTimer` and `ResetTimer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BenchTimer {
    Start,
    Stop,
    Reset,
}

impl HostSet {
    /// A `HostSet` that can do nothing (the embedding default; §6.1): every capability is missing
    /// as not granted.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether `cap` is there.
    pub fn has(&self, cap: Capability) -> bool {
        match cap {
            Capability::Console => self.console.is_some(),
            Capability::Env => self.env.is_some(),
            Capability::Clock => self.clock.is_some(),
            Capability::Random => self.random.is_some(),
            Capability::Memory => self.memory.is_some(),
            Capability::Fs => self.fs.is_some(),
            Capability::Os => self.os.is_some(),
            Capability::Process => self.process.is_some(),
            Capability::Net => self.net.is_some(),
        }
    }

    /// Why `cap` is missing; `None` when it is there.
    pub fn absent(&self, cap: Capability) -> Option<Absent> {
        (!self.has(cap)).then(|| self.absent.get(cap))
    }

    /// The file system, or the error of its absence.
    pub fn fs(&mut self) -> Result<&mut dyn Fs, HostError> {
        let absent = self.absent.fs;
        match self.fs.as_deref_mut() {
            Some(fs) => Ok(fs),
            None => Err(absent.error("the file system")),
        }
    }

    /// The OS information, or the error of its absence.
    pub fn os(&mut self) -> Result<&mut dyn Os, HostError> {
        let absent = self.absent.os;
        match self.os.as_deref_mut() {
            Some(os) => Ok(os),
            None => Err(absent.error("the OS information")),
        }
    }

    /// Process control, or the error of its absence: the reason the runtime gave
    /// ([`ProcessUnavailable`]), if it gave one.
    pub fn process(&mut self) -> Result<&mut dyn Process, HostError> {
        match self.process.as_deref_mut() {
            Some(process) => Ok(process),
            None => Err(match self.extras.get::<ProcessUnavailable>() {
                Some(reason) => HostError::unsupported(reason.0.clone()),
                None => self.absent.process.error("process control"),
            }),
        }
    }

    /// The network, or the error of its absence.
    pub fn net(&mut self) -> Result<&mut dyn Net, HostError> {
        let absent = self.absent.net;
        match self.net.as_deref_mut() {
            Some(net) => Ok(net),
            None => Err(absent.error("the network")),
        }
    }
}

impl fmt::Debug for HostSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("HostSet");
        for cap in Capability::ALL {
            match self.absent(cap) {
                None => d.field(cap.name(), &"present"),
                Some(a) => d.field(cap.name(), &a),
            };
        }
        if self.test.is_some() {
            d.field("test", &"present");
        }
        if self.isolates.is_some() {
            d.field("isolates", &"present");
        }
        if !self.extras.values.is_empty() {
            d.field("extras", &self.extras.values.len());
        }
        d.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{RawWaker, RawWakerVTable, Waker};

    fn noop_waker() -> Waker {
        fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        fn noop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
    }

    /// A source that gives different bytes on every call.
    struct Counter(u8);

    impl Random for Counter {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), HostError> {
            self.0 = self.0.wrapping_add(1);
            buf.fill(self.0);
            Ok(())
        }
    }

    // The lane of a runtime without threads runs each job at once where it is put, so the jobs
    // keep their order and the future is ready (docs/design/data.md 5.1).
    #[test]
    fn inline_lane_runs_at_once_in_order() {
        use std::sync::{Arc, Mutex};
        let lane = InlineLane;
        let seen = Arc::new(Mutex::new(Vec::new()));
        for i in 0..3 {
            let pushed = Arc::clone(&seen);
            let caller = std::thread::current().id();
            let mut fut = Lane::run(
                &lane,
                Box::new(move || {
                    assert_eq!(std::thread::current().id(), caller);
                    pushed.lock().expect("not poisoned").push(i);
                }),
            );
            assert_eq!(
                *seen.lock().expect("not poisoned"),
                (0..=i).collect::<Vec<_>>()
            );
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(matches!(
                fut.as_mut().poll(&mut cx),
                std::task::Poll::Ready(Ok(()))
            ));
        }
    }

    // The extras keep one value of each type, found by its type: a second value of a type takes
    // the place of the first, and a type never added is not there.
    #[test]
    fn extras_keep_one_value_of_each_type() {
        struct Sender(&'static str);
        let mut host = HostSet::empty();
        assert!(host.extras.get::<Sender>().is_none());
        host.extras.insert(Sender("a"));
        host.extras.insert(7u32);
        host.extras.insert(Sender("b"));
        assert_eq!(host.extras.get::<Sender>().map(|s| s.0), Some("b"));
        assert_eq!(host.extras.get_mut::<u32>().copied(), Some(7));
        assert!(host.extras.get::<u64>().is_none());
        assert_eq!(host.extras.values.len(), 2);
    }

    // The default `hash_seed` takes the seed once per process (`docs/spec/equality.md` 7.1): asked
    // again, or through another source whose bytes differ, it gives the same value.
    #[test]
    fn default_hash_seed_is_one_per_process() {
        let mut a = Counter(0);
        let mut b = Counter(100);
        let first = a.hash_seed().unwrap();
        assert_eq!(a.hash_seed().unwrap(), first);
        assert_eq!(b.hash_seed().unwrap(), first);
    }

    #[test]
    fn ready_future_completes_immediately() {
        let mut fut = ready(Ok::<i32, HostError>(42));
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(Ok(42)));
    }

    #[test]
    fn fixed_text_by_kind() {
        let e = HostError::new(HostErrorKind::NotFound, "No such file (os error 2)");
        assert_eq!(e.fixed_text(), "file not found");
        let e = HostError::other("something odd");
        assert_eq!(e.fixed_text(), "something odd");
    }

    // The mark is set only inside `fallible`, nests, and is restored afterwards.
    #[test]
    fn fallible_mark_nests() {
        assert!(!alloc::in_fallible());
        let inner = alloc::fallible(|| {
            let nested = alloc::fallible(alloc::in_fallible);
            (nested, alloc::in_fallible())
        });
        assert_eq!(inner, (true, true));
        assert!(!alloc::in_fallible());
    }

    // A runtime that says why it has no `Process` has its words in the error; the capability
    // stays missing.
    #[test]
    fn missing_process_tells_the_reason_of_the_runtime() {
        let mut host = HostSet::empty();
        host.absent = AbsentSet::unsupported();
        host.extras.insert(ProcessUnavailable("not here".into()));
        assert_eq!(host.absent(Capability::Process), Some(Absent::Unsupported));
        let error = host.process().err().expect("there is no process");
        assert_eq!(
            (error.kind, error.message.as_str()),
            (HostErrorKind::Unsupported, "not here")
        );
    }

    // A `None` capability fails with the kind its `absent` says; `empty()` marks every one as
    // not granted.
    #[test]
    fn absent_capability_errors_by_reason() {
        let mut host = HostSet::empty();
        for cap in Capability::ALL {
            assert_eq!(host.absent(cap), Some(Absent::NoPermission), "{cap:?}");
        }
        assert_eq!(
            host.fs().err().map(|e| e.kind),
            Some(HostErrorKind::NoPermission)
        );
        host.absent = AbsentSet::unsupported();
        assert_eq!(
            host.fs().err().map(|e| e.kind),
            Some(HostErrorKind::Unsupported)
        );
        assert_eq!(
            host.os().err().map(|e| e.kind),
            Some(HostErrorKind::Unsupported)
        );
        assert_eq!(
            format!("{host:?}"),
            "HostSet { console: Unsupported, env: Unsupported, clock: Unsupported, \
             random: Unsupported, memory: Unsupported, fs: Unsupported, os: Unsupported, \
             process: Unsupported, net: Unsupported }"
        );
    }

    // A capability that is there has no `absent`, whatever the mark says.
    #[test]
    fn present_capability_has_no_absent() {
        let host = HostSet {
            random: Some(Box::new(Counter(0))),
            absent: AbsentSet::unsupported(),
            ..HostSet::empty()
        };
        assert_eq!(host.absent(Capability::Random), None);
        assert_eq!(host.absent(Capability::Clock), Some(Absent::Unsupported));
        assert!(format!("{host:?}").contains("random: \"present\""));
    }

    #[test]
    fn io_error_mapping() {
        let e = HostError::from_io(&std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert_eq!(e.kind, HostErrorKind::PermissionDenied);
    }

    // Network and pipe errors preserve their kind and have stable English text.
    #[test]
    fn network_and_pipe_io_errors_map_to_fixed_text() {
        use HostErrorKind as Host;
        use std::io::ErrorKind as Io;

        for (kind, expected, text) in [
            (
                Io::ConnectionRefused,
                Host::ConnectionRefused,
                "connection refused",
            ),
            (
                Io::ConnectionReset,
                Host::ConnectionReset,
                "connection reset",
            ),
            (
                Io::ConnectionAborted,
                Host::ConnectionAborted,
                "connection aborted",
            ),
            (Io::NotConnected, Host::NotConnected, "not connected"),
            (Io::AddrInUse, Host::AddrInUse, "address in use"),
            (
                Io::AddrNotAvailable,
                Host::AddrNotAvailable,
                "address not available",
            ),
            (Io::BrokenPipe, Host::BrokenPipe, "broken pipe"),
            (Io::TimedOut, Host::TimedOut, "timed out"),
            (
                Io::NetworkUnreachable,
                Host::NetworkUnreachable,
                "network unreachable",
            ),
            (
                Io::HostUnreachable,
                Host::HostUnreachable,
                "host unreachable",
            ),
        ] {
            let mut error = HostError::from_io(&std::io::Error::from(kind));
            assert_eq!(error.kind, expected, "{kind:?}");
            error.message = "platform-specific error text".into();
            assert_eq!(error.fixed_text(), text, "{kind:?}");
        }
    }

    // Name resolution supplies HostNotFound directly, with the same fixed text policy.
    #[test]
    fn host_not_found_has_fixed_text() {
        let error = HostError::new(HostErrorKind::HostNotFound, "name lookup failed");
        assert_eq!(error.fixed_text(), "host not found");
    }
}
