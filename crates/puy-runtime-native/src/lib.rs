//! Native runtime. Implements the `puy-host` traits with OS facilities (requirements §4.4;
//! design: `docs/design/host-interface.md` 3.6, 3.7).
//!
//! For distribution, bytecode is appended to the end of a prebuilt runtime (`deno compile` style;
//! §4.5; M5).

use std::io::{IsTerminal, Read, Write};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use puy_core::bytecode::Module;
use puy_core::source::{MAX_SOURCE_SIZE, SourceProvider, TOO_LARGE_MESSAGE};
use puy_core::vm::{
    ExitStatus, Isolate, IsolateConfig, IsolateError, RunOutcome, VerifiedModule, VmError,
};
use puy_host::{
    AbsentSet, HostError, HostErrorKind, HostFuture, HostSet, InlineHint, OutStream, RawMode,
    StdStream, TerminalSize, ready,
};

#[cfg(all(not(target_family = "wasm"), target_pointer_width = "64"))]
pub mod c_abi;
mod fs;
mod io_backend;
pub mod launch;
mod log;
#[cfg(all(target_arch = "x86_64", target_env = "musl"))]
mod musl_mem;
mod os;
/// The forms of the program attached to an executable (moved to `puy-host`, which `puy-stub` shares).
pub use puy_host::payload;
mod pool;
mod profile;
#[cfg(not(target_family = "wasm"))]
mod reactor;
mod runtime_info;
mod settings;
mod terminal;
mod trace;
// Tested on Linux only: elsewhere (macOS) the thread-locals may be gone before the destructors
// of the keys run, and the layer is only used with musl
#[cfg(any(target_env = "musl", all(test, target_os = "linux")))]
mod thread_cache;
mod tz;
#[cfg(not(target_family = "wasm"))]
mod tzdata;

// Keep the module, its Net method and the public availability flag on the same condition.
macro_rules! tls_support {
    ($target:meta) => {
        #[cfg($target)]
        mod tls;

        /// Whether this build provides native TLS certificate verification.
        pub const TLS_AVAILABLE: bool = cfg!($target);

        /// Supplies a simulated OS trust store for the TLS integration tests.
        #[cfg($target)]
        #[doc(hidden)]
        pub fn test_tls_host(
            os_roots: Vec<Vec<u8>>,
        ) -> Result<Arc<dyn puy_host::TlsHost>, puy_host::TlsVerifyError> {
            tls::NativeTlsHost::test_host(os_roots)
        }

        #[cfg(not(target_family = "wasm"))]
        macro_rules! native_tls_method {
            () => {
                #[cfg($target)]
                fn tls(&mut self) -> Result<std::sync::Arc<dyn puy_host::TlsHost>, HostError> {
                    Ok(crate::tls::process_host())
                }
            };
        }
    };
}

tls_support!(not(target_family = "wasm"));

#[cfg(not(target_family = "wasm"))]
mod net;

pub use fs::StdFs;
pub use io_backend::{IO_BACKEND_VAR, IoBackendSetting, io_backend_setting, set_io_backend};
pub use log::{LogOutput, LogWriter, ProcessLog, set_log_output};
pub use os::{
    StdOs, executable_folder, run_self_arguments, set_outer_executable, set_self_arguments,
};
#[cfg(not(target_family = "wasm"))]
pub use pool::{IO_THREADS_VAR, io_threads, io_threads_setting, set_io_threads};
pub use profile::{PROFILE_OUT_VAR, PROFILE_VAR, PROFILE_WAITS_OUT_VAR, ProfileOutput, Profiler};
pub use puy_host::alloc::ProcessMemory;
#[cfg(not(target_family = "wasm"))]
pub use reactor::{Interest, Reactor, Registration, Source};
pub use runtime_info::{
    RUNTIME_INFO_FILE_VAR, RUNTIME_INFO_VAR, RuntimeInfoOutput, RuntimeInfoWhen,
};
pub use settings::{
    BufferingSetting, ConfigValue, LOG_FORMAT_VAR, LOG_LEVEL_VAR, LOG_OUTPUT_VAR, LOG_TIME_VAR,
    LogArgs, ProfileArgs, RANDOM_SEED_VAR, RuntimeConfig, RuntimeInfoArg, SETTINGS,
    SHUTDOWN_GRACE_VAR, STDOUT_BUFFERING_VAR, SettingSpec, SettingsFor, StartupSettings,
    TRACE_LIMIT_EXPECTED, TraceArgs, VARIABLE_DUMP_VAR, VariableDumpArg, config_of_module,
    read_settings, setting_message_parts, setting_name, setting_spec,
};
pub use trace::{
    TRACE_EVENTS_VAR, TRACE_FORMAT_VAR, TRACE_LIMIT_VAR, TRACE_OUT_VAR, TRACE_REFS_VAR,
    TRACE_VALUES_VAR, TRACE_VAR, TraceOutput, Tracer,
};

#[cfg(any(unix, windows))]
mod endpoint;
#[cfg(any(unix, windows))]
mod pipe;
#[cfg(any(unix, windows))]
mod poll_set;
#[cfg(any(unix, windows))]
mod process;
#[cfg(any(unix, windows))]
pub use process::{become_subreaper, continue_start, reaps_orphans, set_reap_orphans};
#[cfg(target_os = "linux")]
mod service;
#[cfg(any(unix, windows))]
mod signals;
#[cfg(any(unix, windows))]
pub use signals::{
    ShutdownHook, exit_by_signal, install_default_shutdown, install_process_shutdown,
    shutdown_signal,
};

/// The environment variable that turns on the reaping of orphans (`docs/design/process.md` 5.4).
pub const REAP_ORPHANS_VAR: &str = "PUY_REAP_ORPHANS";

/// The reaping of orphans from the value of `PUY_REAP_ORPHANS`: `1` on, `0` off; `None` without
/// the variable. Any other value is F0006.
pub fn reap_orphans_setting(value: Option<&std::ffi::OsStr>) -> Result<Option<bool>, String> {
    settings::flag_from(REAP_ORPHANS_VAR, value)
}

/// WASM has no native reactor. Its waiter sleeps until the next timer.
#[cfg(target_family = "wasm")]
pub struct Reactor;

#[cfg(target_family = "wasm")]
impl Reactor {
    pub fn new() -> std::io::Result<Rc<Self>> {
        Ok(Rc::new(Self))
    }

    pub fn io_backend(&self) -> puy_host::IoBackend {
        puy_host::IoBackend::Unavailable
    }
}

/// Standard I/O. Does not buffer (the VM owns the stdout buffer).
///
/// With the host's mark set (`HostSet::inline`: the isolate has no other task), a call is done
/// at once; otherwise standard output, standard error and standard input each have a thread of
/// their own that does the calls in order, and the task waits (`docs/spec/tasks.md` 11). A call
/// done at once still comes after those handed to the thread before it.
#[derive(Default)]
pub struct StdConsole {
    /// What a read done at once reads into, kept between reads (a read gives a line at a
    /// terminal, far less than `max`; only the bytes read are copied out).
    buf: Vec<u8>,
    // WASI does every call at once
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    inline: InlineHint,
    /// The raw modes entered and not left yet
    raw_modes: Vec<u64>,
}

impl StdConsole {
    /// A console that reads the isolate's mark `inline` (`HostSet::inline`).
    pub fn new(inline: InlineHint) -> StdConsole {
        StdConsole {
            buf: Vec::new(),
            inline,
            raw_modes: Vec::new(),
        }
    }
}

/// An isolate that ends without unwinding its tasks (a fatal error, an embedder that drops it)
/// leaves its raw modes here.
impl Drop for StdConsole {
    fn drop(&mut self) {
        for id in self.raw_modes.drain(..) {
            terminal::leave_raw(id);
        }
        terminal::settle();
    }
}

fn write_stream(stream: OutStream, bytes: &[u8]) -> Result<(), HostError> {
    let r = match stream {
        OutStream::Stdout => {
            let mut out = std::io::stdout().lock();
            out.write_all(bytes).and_then(|_| out.flush())
        }
        OutStream::Stderr => {
            let mut err = std::io::stderr().lock();
            err.write_all(bytes).and_then(|_| err.flush())
        }
    };
    r.map_err(|e| HostError::from_io(&e))
}

/// Reads up to `buf.len()` bytes of stdin as they come (a terminal gives a line at a time); the
/// VM cuts lines and decodes UTF-8 (`design/host-interface.md` 3.2, `spec/semantics.md` 6.2). On
/// the Windows console std converts from UTF-16, so a lone surrogate becomes an `InvalidData`
/// error, which surfaces as EInOutError as is.
fn read_stdin(buf: &mut [u8]) -> Result<usize, HostError> {
    // std takes Ctrl+Z at the end of a read of the Windows console for the end of input, which
    // in raw mode is a key like the others
    #[cfg(windows)]
    if let Some(read) = terminal::read_raw(buf) {
        return read.map_err(|e| HostError::from_io(&e));
    }
    loop {
        match std::io::stdin().lock().read(buf) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            r => return r.map_err(|e| HostError::from_io(&e)),
        }
    }
}

#[cfg(not(target_family = "wasm"))]
static STDOUT_THREAD: pool::Serial = pool::Serial::new("puy-stdout");
#[cfg(not(target_family = "wasm"))]
static STDERR_THREAD: pool::Serial = pool::Serial::new("puy-stderr");
#[cfg(not(target_family = "wasm"))]
static STDIN_THREAD: pool::Serial = pool::Serial::new("puy-stdin");

impl puy_host::Console for StdConsole {
    #[cfg(not(target_family = "wasm"))]
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        let thread = match stream {
            OutStream::Stdout => &STDOUT_THREAD,
            OutStream::Stderr => &STDERR_THREAD,
        };
        if self.inline.get() {
            return ready(thread.now(|| write_stream(stream, bytes)));
        }
        let bytes = bytes.to_vec();
        Box::pin(pool::serial(thread, false, move || {
            write_stream(stream, &bytes)
        }))
    }

    #[cfg(target_family = "wasm")]
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        ready(write_stream(stream, bytes))
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        #[cfg(not(target_family = "wasm"))]
        if !self.inline.get() {
            return Box::pin(pool::serial(&STDIN_THREAD, false, move || {
                let mut buf = vec![0; max];
                let n = read_stdin(&mut buf)?;
                buf.truncate(n);
                Ok(buf)
            }));
        }
        if self.buf.len() < max {
            self.buf.resize(max, 0);
        }
        let buf = &mut self.buf[..max];
        #[cfg(not(target_family = "wasm"))]
        let r = STDIN_THREAD.now(|| read_stdin(buf));
        #[cfg(target_family = "wasm")]
        let r = read_stdin(buf);
        ready(r.map(|n| buf[..n].to_vec()))
    }

    fn is_terminal(&mut self, stream: StdStream) -> bool {
        match stream {
            StdStream::Input => std::io::stdin().is_terminal(),
            StdStream::Output => stdout_is_terminal(),
            StdStream::Error => stderr_is_terminal(),
        }
    }

    fn terminal_size(&mut self) -> Result<TerminalSize, HostError> {
        terminal::size()
    }

    fn enter_raw_mode(&mut self, mode: RawMode) -> Result<u64, HostError> {
        let id = terminal::enter_raw(mode)?;
        self.raw_modes.push(id);
        Ok(id)
    }

    fn leave_raw_mode(&mut self, id: u64) {
        self.raw_modes.retain(|&mode| mode != id);
        terminal::leave_raw(id);
    }
}

/// Environment variables.
pub struct StdEnv;

impl puy_host::Env for StdEnv {
    fn get(&mut self, name: &str) -> Result<Option<String>, HostError> {
        Ok(std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()))
    }

    fn vars(&mut self) -> Result<Vec<(String, String)>, HostError> {
        Ok(std::env::vars_os()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.to_string_lossy().into_owned(),
                )
            })
            .collect())
    }

    fn ignores_case(&self) -> bool {
        cfg!(windows)
    }
}

/// Clock.
pub struct StdClock {
    start: std::time::Instant,
}

impl puy_host::Clock for StdClock {
    fn wall_nanos(&mut self) -> Result<i64, HostError> {
        let now = std::time::SystemTime::now();
        Ok(match now.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_nanos() as i64,
            Err(e) => -(e.duration().as_nanos() as i64),
        })
    }

    fn monotonic_nanos(&mut self) -> Result<u64, HostError> {
        Ok(self.start.elapsed().as_nanos() as u64)
    }

    fn local_offset(&mut self, utc_nanos: i64) -> Result<Option<i32>, HostError> {
        Ok(tz::local_offset(utc_nanos.div_euclid(1_000_000_000)))
    }

    fn local_zone(&mut self) -> Result<puy_host::LocalZone, HostError> {
        Ok(tz::local_zone())
    }
}

/// Source of randomness (§8.9). On failure, returns a `HostError` instead of falling back to a
/// weaker substitute.
pub struct OsRandom;

impl puy_host::Random for OsRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), HostError> {
        getrandom::fill(buf).map_err(|e| HostError::new(HostErrorKind::Other, e.to_string()))
    }
}

/// Global allocator wrapper that counts usage. Use it as `#[global_allocator]` in the runtime
/// executable. On musl, blocks of up to 32 KiB go through a cache per thread in front of `malloc`
/// (`thread_cache`); the usage counts the sizes asked for either way.
pub struct CountingAlloc;

/// The class of the cache per thread that serves a request (up to 32 KiB), on the builds that
/// have it.
#[inline]
fn cache_class(size: usize, align: usize) -> Option<usize> {
    #[cfg(target_env = "musl")]
    {
        thread_cache::class_of(size, align)
    }
    #[cfg(not(target_env = "musl"))]
    {
        let _ = (size, align);
        None
    }
}

// The methods are out of line, and each passes its arguments through `black_box`, so that the
// code that allocates (above all the VM's loop, `Isolate::run_loop`) is the same machine code
// whatever the wrapper does: only a call with the arguments of `GlobalAlloc`. Out of line alone
// was not enough: LLVM still dropped the arguments a wrapper does not read (the alignment of a
// glibc `dealloc`), which changed the caller. The speed of `run_loop` depends on where its code
// falls against the 64-byte lines, and the code of the wrapper inlined into it moved its hot code
// by 32 bytes and made the benchmarks that hardly allocate up to a third slower
// (`docs/design/vm.md` 3.14, `docs/notes/benchmark-m5g/M5-392.md`).
//
// SAFETY: blocks of up to 32 KiB of the musl builds go through the cache, which hands out blocks of
// `malloc` at least as large as asked and aligned to its classes; the rest is delegated to the
// shared counting allocator. The usage is recorded only for successful allocations and
// resizings.
unsafe impl std::alloc::GlobalAlloc for CountingAlloc {
    #[inline(never)]
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let layout = std::hint::black_box(layout);
        let p = match cache_class(layout.size(), layout.align()) {
            #[cfg(target_env = "musl")]
            Some(class) => {
                // SAFETY: the class comes from `class_of`
                let p = unsafe { thread_cache::alloc(class) };
                if !p.is_null() {
                    puy_host::alloc::count_alloc(layout.size());
                }
                p
            }
            _ => unsafe { puy_host::alloc::CountingAlloc.alloc(layout) },
        };
        if p.is_null() && !puy_host::alloc::in_fallible() {
            // Rust would abort on this refusal (SIGABRT, not 101), so the wrapper ends the
            // process itself (`docs/design/host-interface.md` 3.8). A refusal under the mark
            // returns null to the VM, which raises `EOutOfMemory`
            out_of_memory(layout.size());
        }
        p
    }

    #[inline(never)]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        let (ptr, layout) = std::hint::black_box((ptr, layout));
        match cache_class(layout.size(), layout.align()) {
            #[cfg(target_env = "musl")]
            Some(class) => {
                puy_host::alloc::count_free(layout.size());
                // SAFETY: the block was allocated for a request of this class
                unsafe { thread_cache::dealloc(ptr, class) }
            }
            _ => unsafe { puy_host::alloc::CountingAlloc.dealloc(ptr, layout) },
        }
    }

    #[inline(never)]
    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        let (ptr, layout, new_size) = std::hint::black_box((ptr, layout, new_size));
        let cached = cache_class(layout.size(), layout.align()).is_some()
            || cache_class(new_size, layout.align()).is_some();
        let p = if cached {
            #[cfg(target_env = "musl")]
            {
                // SAFETY: the block was allocated for `layout`, by the cache if it serves it
                let p = unsafe { thread_cache::realloc(ptr, layout, new_size) };
                if !p.is_null() {
                    puy_host::alloc::count_resize(layout.size(), new_size);
                }
                p
            }
            #[cfg(not(target_env = "musl"))]
            unreachable!("only the musl builds have the cache")
        } else {
            unsafe { puy_host::alloc::CountingAlloc.realloc(ptr, layout, new_size) }
        };
        if p.is_null() && !puy_host::alloc::in_fallible() {
            // A refused growth is handled like a refused allocation (`alloc` above)
            out_of_memory(new_size);
        }
        p
    }
}

/// Whether fatal diagnostics are written as JSON (`--format json`).
static FATAL_JSON: AtomicBool = AtomicBool::new(false);
/// Whether a program has started running (the F0003 message says which stage ran out).
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Sets how [`write_fatal`] writes (the CLI calls it before compiling).
pub fn set_fatal_json(json: bool) {
    FATAL_JSON.store(json, Ordering::Relaxed);
}

/// Marks that a program has started running ([`run_module`] calls it): from here on F0003 says
/// how large the refused allocation was instead of `while compiling`.
pub fn set_running() {
    RUNNING.store(true, Ordering::Relaxed);
}

/// Writes a fatal diagnostic without a source position (F0001 of the panic hook, F0003 of the
/// allocator wrapper; `docs/spec/diagnostics.md` 4.9) as one line in the text or JSON form,
/// without allocating.
pub fn write_fatal(w: &mut impl std::fmt::Write, code: &str, message: &str) -> std::fmt::Result {
    puy_core::diagnostics::fatal::write_fatal(w, code, message, FATAL_JSON.load(Ordering::Relaxed))
}

/// F0003 for an allocation inside Rust that the system refused: written to standard error, then
/// exit code 101 like the panic hook (`docs/spec/diagnostics.md` 4.9).
fn out_of_memory(size: usize) -> ! {
    terminal::restore_at_exit();
    let text = puy_core::diagnostics::fatal::out_of_memory(
        size,
        RUNNING.load(Ordering::Relaxed),
        FATAL_JSON.load(Ordering::Relaxed),
    );
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(text.as_bytes());
    let _ = err.flush();
    std::process::exit(101)
}

/// The `HostSet` of the runtime: every capability (`Console`, `Env`, `Clock`, `Random`,
/// `MemoryStats`, `Fs`, `Os`, `Process`, `Net`), the writer of the log ([`ProcessLog`]), and the
/// isolates ([`isolate_host`]). Pass the reactor that
/// drives the host, or `None` for capabilities that run without a reactor.
pub fn host_set(reactor: Option<&Rc<Reactor>>) -> HostSet {
    HostSet {
        isolates: Some(isolate_host(Box::new(capabilities))),
        ..capabilities(reactor)
    }
}

type MakeHost = dyn Fn(Option<&Rc<Reactor>>) -> HostSet + Send + Sync;

/// How the runtime starts isolates whose capabilities `make_host` makes
/// (`docs/spec/isolates.md` 12.8): on threads of their own ([`ThreadIsolates`]), or on WASI,
/// which has no threads, in turns on the thread of the root (`puy_core::vm::LocalIsolates`; 16).
/// The factory receives the reactor when the runtime drives one for the new isolate.
pub fn isolate_host(make_host: Box<MakeHost>) -> Arc<dyn puy_host::IsolateHost> {
    #[cfg(not(target_family = "wasm"))]
    return ThreadIsolates::new(make_host);
    #[cfg(target_family = "wasm")]
    puy_core::vm::LocalIsolates::new(Box::new(move || make_host(None)))
}

/// The capabilities of [`host_set`], without the isolates.
fn capabilities(reactor: Option<&Rc<Reactor>>) -> HostSet {
    // The isolate keeps the mark up to date for capabilities that use background threads.
    let inline = InlineHint::default();
    HostSet {
        console: Some(Box::new(StdConsole::new(inline.clone()))),
        env: Some(Box::new(StdEnv)),
        clock: Some(Box::new(StdClock {
            start: std::time::Instant::now(),
        })),
        random: Some(Box::new(OsRandom)),
        memory: Some(Box::new(ProcessMemory)),
        fs: Some(Box::new(StdFs::new(inline.clone()))),
        os: Some(Box::new(StdOs)),
        process: host_process(reactor),
        net: host_net(reactor, inline.clone()),
        // `Puy.Net.WebSocket` speaks the protocol itself over `net`
        websocket: None,
        log: Some(Box::new(ProcessLog)),
        signals: host_signals(reactor),
        absent: AbsentSet::unsupported(),
        test: None,
        isolates: None,
        offload: Some(host_offload(inline.clone())),
        inline,
        io_backend: reactor.map_or(puy_host::IoBackend::Unavailable, |r| r.io_backend()),
        poll_sets: host_poll_sets(reactor),
        extras: puy_host::HostExtras::default(),
    }
}

/// The process's blocking-work pool, with the inline hint of the receiving isolate.
pub fn host_offload(inline: InlineHint) -> Box<dyn puy_host::Offload> {
    Box::new(pool::NativeOffload(inline))
}

/// The wait sets of the backends other than the reactor's that a `TPoll` may name
/// (`docs/design/net.md` 9.3), beside the reactor that drives the isolate.
fn host_poll_sets(reactor: Option<&Rc<Reactor>>) -> Option<Box<dyn puy_host::PollSets>> {
    #[cfg(any(unix, windows))]
    return reactor
        .map(|reactor| Box::new(poll_set::NativePollSets::new(reactor.io_backend())) as _);
    #[cfg(not(any(unix, windows)))]
    {
        let _ = reactor;
        None
    }
}

/// Native networking: sockets wait in the reactor that drives the isolate; without one only
/// names resolve. `inline` is the mark of the isolate's `HostSet`.
pub fn host_net(
    reactor: Option<&Rc<Reactor>>,
    inline: InlineHint,
) -> Option<Box<dyn puy_host::Net>> {
    #[cfg(not(target_family = "wasm"))]
    return Some(Box::new(net::NativeNet::new(inline, reactor)));
    #[cfg(target_family = "wasm")]
    {
        let _ = (reactor, inline);
        None
    }
}

/// Native process control for the reactor that drives the isolate, when available.
pub fn host_process(reactor: Option<&Rc<Reactor>>) -> Option<Box<dyn puy_host::Process>> {
    #[cfg(any(unix, windows))]
    return reactor.map(|reactor| Box::new(pipe::NativeProcess(Rc::clone(reactor))) as _);
    #[cfg(not(any(unix, windows)))]
    {
        let _ = reactor;
        None
    }
}

/// The signals of the process for an isolate a reactor drives, when available.
pub fn host_signals(reactor: Option<&Rc<Reactor>>) -> Option<Box<dyn puy_host::Signals>> {
    #[cfg(any(unix, windows))]
    return reactor.map(|_| Box::new(signals::NativeSignals) as _);
    #[cfg(not(any(unix, windows)))]
    {
        let _ = reactor;
        None
    }
}

/// The stack of the thread of an isolate (`docs/spec/isolates.md` 12.8): the VM does not use
/// Rust's stack for the calls of Pascal (§4.3), so this is for the Rust code of the standard
/// library and the extensions (regular expressions).
pub const ISOLATE_STACK: usize = 1024 * 1024;

/// The budget an isolate the program started runs with between looks at its waits.
const ISOLATE_BUDGET: u32 = 100_000;

/// The number of isolates that run at once set with [`set_parallel_threads`] (0: not set).
static PARALLEL_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The environment variable that sets the number of isolates that run at once
/// (`docs/spec/isolates.md` 17.6).
pub const PARALLEL_THREADS_VAR: &str = "PUY_PARALLEL_THREADS";

/// Sets how many isolates run at once (`TCapabilities.ParallelThreads`, at least 1;
/// `docs/spec/isolates.md` 17.6). Unset, it is the parallelism the system has.
pub fn set_parallel_threads(n: usize) {
    PARALLEL_THREADS.store(n.max(1), std::sync::atomic::Ordering::Relaxed);
}

/// The configured parallelism, or the number of threads available to the process.
pub fn parallel_threads() -> usize {
    match PARALLEL_THREADS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => default_parallel_threads(),
        n => n,
    }
}

/// The number of isolates that run at once when it is not set: the parallelism the system has.
pub fn default_parallel_threads() -> usize {
    available_parallelism()
}

/// The parallelism the system has, taken once: on Linux, `std::thread::available_parallelism`
/// reads the CPU quota of the cgroup from several files each time, and the startup takes it for
/// both defaults of the threads (`docs/design/build.md` 10.3).
pub(crate) fn available_parallelism() -> usize {
    static ONCE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// The number of isolates the environment variable [`PARALLEL_THREADS_VAR`] asks for (`value`,
/// if set): a positive integer, or the message of a value that is not one (F0006).
#[cfg(not(target_family = "wasm"))]
pub fn parallel_threads_setting(value: Option<&std::ffi::OsStr>) -> Result<Option<usize>, String> {
    pool::count_setting(PARALLEL_THREADS_VAR, value)
}

/// Told how the isolates the program started wait, by their loops ([`isolate_host_watched`]).
/// A runtime whose clock moves only when nothing runs (the stopped clock of tests) moves it to
/// the earliest timer of all the isolates, and not while one of them waits for I/O.
pub trait IsolateWaits: Send + Sync {
    /// The isolate `number` is about to run.
    fn running(&self, number: u64);
    /// The isolate `number` waits: for its next timer (`Isolate::next_timer`), and while it
    /// waits for I/O outside it, `io` is when it last did I/O
    /// ([`Waiter::last_io_while_waiting`]).
    fn waiting(&self, number: u64, next_timer: Option<u64>, io: Option<Instant>);
    /// The isolate `number` has ended (or could not be made).
    fn ended(&self, number: u64);
}

/// The longest an isolate watched by [`IsolateWaits`] waits before it looks at its timers
/// again: the clock it reads may have moved without waking it.
const WATCHED_WAIT: Duration = Duration::from_millis(10);

/// Like [`isolate_host`], with each isolate's waits told to `waits`. On WASI the isolates run in
/// turns on the thread of the root, which sees their waits itself: `waits` is not used there.
pub fn isolate_host_watched(
    make_host: Box<MakeHost>,
    waits: Arc<dyn IsolateWaits>,
) -> Arc<dyn puy_host::IsolateHost> {
    #[cfg(not(target_family = "wasm"))]
    return ThreadIsolates::watched(make_host, waits);
    #[cfg(target_family = "wasm")]
    {
        let _ = waits;
        isolate_host(make_host)
    }
}

/// Starts every isolate on an OS thread of its own, and runs it there to its end
/// (`docs/design/isolates.md` 3.1 A; `docs/spec/isolates.md` 12.8).
pub struct ThreadIsolates {
    /// The capabilities of a new isolate, made on its thread.
    make_host: Arc<MakeHost>,
    /// Told how the isolates wait ([`isolate_host_watched`]).
    waits: Option<Arc<dyn IsolateWaits>>,
}

impl ThreadIsolates {
    /// Isolates whose capabilities `make_host` makes.
    pub fn new(make_host: Box<MakeHost>) -> Arc<ThreadIsolates> {
        Arc::new(ThreadIsolates {
            make_host: Arc::from(make_host),
            waits: None,
        })
    }

    /// Isolates whose capabilities `make_host` makes, whose waits are told to `waits`.
    pub fn watched(make_host: Box<MakeHost>, waits: Arc<dyn IsolateWaits>) -> Arc<ThreadIsolates> {
        Arc::new(ThreadIsolates {
            make_host: Arc::from(make_host),
            waits: Some(waits),
        })
    }
}

impl puy_host::IsolateHost for ThreadIsolates {
    fn spawn(&self, start: puy_host::IsolateStart) -> Result<(), HostError> {
        let make_host = Arc::clone(&self.make_host);
        let waits = self.waits.clone();
        let number = start.number();
        if let Some(waits) = &waits {
            // Running until its loop says otherwise, so that the clock does not move before it
            // has looked at its timers
            waits.running(number);
        }
        let thread_waits = waits.clone();
        // Named for debuggers and profilers (`docs/spec/isolates.md` 12.7)
        let spawned = std::thread::Builder::new()
            .name(format!("puy-isolate-{number}"))
            .stack_size(ISOLATE_STACK)
            .spawn(move || {
                run_isolate(start, &*make_host, thread_waits.as_deref());
                if let Some(waits) = &thread_waits {
                    waits.ended(number);
                }
            });
        if spawned.is_err()
            && let Some(waits) = &waits
        {
            // The thread never ran: it must not keep the clock from moving
            waits.ended(number);
        }
        spawned.map(|_| ()).map_err(|e| HostError::from_io(&e))
    }

    fn host_set(&self) -> HostSet {
        // The native spawn path supplies its reactor in run_isolate. A caller of the
        // standalone host factory can use the capabilities that work without a reactor.
        (self.make_host)(None)
    }

    fn parallelism(&self) -> u32 {
        u32::try_from(parallel_threads()).unwrap_or(u32::MAX)
    }
}

/// The loop of an isolate the program started, on its thread (the loop of [`run_module`]): it
/// places its result itself when its finishing stage ends, or when it cannot be made. An
/// internal error ends the process, as in the main isolate.
fn run_isolate(
    start: puy_host::IsolateStart,
    make_host: &MakeHost,
    waits: Option<&dyn IsolateWaits>,
) {
    let number = start.number();
    let reactor = Reactor::new();
    let Ok(mut iso) = Isolate::from_start_with_host(start, |_| match &reactor {
        Ok(reactor) => Ok(make_host(Some(reactor))),
        Err(e) => Err(IsolateError::Extension(format!(
            "cannot create I/O reactor: {e}"
        ))),
    }) else {
        return;
    };
    let waiter = Waiter::new(
        &iso,
        reactor.expect("a reactor was needed to start the isolate"),
    );
    let mut finishing = false;
    loop {
        match iso.run(ISOLATE_BUDGET) {
            RunOutcome::Finished(_) if !finishing => {
                finishing = true;
                iso.finish();
            }
            RunOutcome::Finished(_) => return,
            RunOutcome::BudgetExhausted => continue,
            RunOutcome::Waiting => {
                let deadline = waits.map(|waits| {
                    waits.waiting(number, iso.next_timer(), waiter.last_io_while_waiting());
                    Instant::now() + WATCHED_WAIT
                });
                let waited = waiter.wait(&mut iso, deadline);
                if let Some(waits) = waits {
                    waits.running(number);
                }
                if let Err(e) = waited {
                    fatal_runtime_error(&e.text());
                }
            }
            RunOutcome::Fatal(e) => fatal_runtime_error(&e.text()),
        }
    }
}

/// Ends the process with F0001 and the text of the fatal error (`VmError::text`).
fn fatal_runtime_error(message: &str) -> ! {
    terminal::restore_at_exit();
    let mut text = String::new();
    let _ = write_fatal(&mut text, "F0001", message);
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(text.as_bytes());
    let _ = err.flush();
    std::process::exit(101);
}

/// The extensions of the runtime (`docs/design/extensions.md` 3.12): the standard library's,
/// which every target registers alike, so that a module runs on all of them, and in a custom
/// `puy` or runtime those of the application's extension crates after them
/// (`docs/spec/build.md` 6; [`install_extensions`]). The compiler (the units it finds) and the
/// isolate (the functions it binds) take the same set.
pub fn extensions() -> puy_core::ext::ExtensionSet {
    let mut set = linked_extensions();
    let loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    for extension in loaded.iter().flat_map(|(_, extensions)| extensions) {
        set.add(extension);
    }
    set
}

/// The extensions linked into the runtime: [`extensions`] without those of shared libraries.
pub fn linked_extensions() -> puy_core::ext::ExtensionSet {
    match CUSTOM.get() {
        Some(custom) => custom.set.clone(),
        None => puy_stdlib_ext::extensions(),
    }
}

/// The prebuilt extensions this process loaded, by their names, with the units of each.
type Loaded = Vec<(String, Vec<&'static puy_core::ext::Extension>)>;

static LOADED: std::sync::Mutex<Loaded> = std::sync::Mutex::new(Vec::new());

/// Loads the libraries of the prebuilt extensions a program uses and makes them the process's
/// extensions after the others (`docs/spec/build.md` 6.11), before the first isolate of the
/// program is made. One that was loaded for a program before (`puy test` runs the tests of every
/// member of a workspace) is not loaded again.
#[cfg(all(not(target_family = "wasm"), target_pointer_width = "64"))]
pub fn install_libraries(libraries: &[c_abi::Library]) -> Result<(), c_abi::LoadError> {
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    for library in libraries {
        if !loaded.iter().any(|(name, _)| name == library.name) {
            let extensions = c_abi::load_library(library)?;
            loaded.push((library.name.to_string(), extensions));
        }
    }
    Ok(())
}

pub use puy_core::ext::NativeCrate;

/// The extensions this process registers besides the standard library's.
struct Custom {
    set: puy_core::ext::ExtensionSet,
    /// The crate of each unit of `set` that is not the standard library's
    crates: Vec<(&'static str, &'static str)>,
}

static CUSTOM: std::sync::OnceLock<Custom> = std::sync::OnceLock::new();

/// Makes the extensions of `crates` the process's, after the standard library's
/// (`docs/spec/build.md` 6.3): a custom `puy` and a custom runtime call it first. A crate that
/// registers no extensions, or a unit that the standard library or another crate registers too,
/// is the message of the error.
pub fn install_extensions(crates: Vec<NativeCrate>) -> Result<(), String> {
    let mut set = puy_stdlib_ext::extensions();
    let owners = set.add_crates(&crates)?;
    CUSTOM
        .set(Custom {
            set,
            crates: owners,
        })
        .map_err(|_| "the extensions are installed once".to_string())
}

/// Whether this process registers units of the application's extension crates: it is a custom
/// `puy` or runtime (`docs/spec/build.md` 6).
pub fn has_extension_crates() -> bool {
    CUSTOM.get().is_some_and(|custom| !custom.crates.is_empty())
}

/// The extension crate whose unit `unit` is (`None` for the standard library's).
pub fn extension_crate(unit: &str) -> Option<&'static str> {
    CUSTOM.get().and_then(|custom| {
        custom
            .crates
            .iter()
            .find(|(u, _)| u.eq_ignore_ascii_case(unit))
            .map(|(_, c)| *c)
    })
}

/// Whether stdout is a terminal (`auto` for `stdout-buffering`).
pub fn stdout_is_terminal() -> bool {
    std::io::stdout().is_terminal()
}

/// Whether stderr is a terminal (`--color auto`).
pub fn stderr_is_terminal() -> bool {
    std::io::stderr().is_terminal()
}

/// `SourceProvider` that reads from files. Directories are checked before opening and refused with
/// `IsDirectory`.
pub struct FileSourceProvider;

impl SourceProvider for FileSourceProvider {
    fn read(&mut self, path: &str) -> Result<Vec<u8>, HostError> {
        read_source_file(path)
    }

    fn list(&mut self, dir: &str) -> Result<Vec<String>, HostError> {
        self.list_with_links(dir).map(|(files, _)| files)
    }

    /// Symbolic links are not followed: a link (to a file or a directory) is listed as a link
    /// (`docs/spec/packages.md` 3.4).
    fn list_with_links(&mut self, dir: &str) -> Result<(Vec<String>, Vec<String>), HostError> {
        fn walk(
            base: &std::path::Path,
            rel: &str,
            files: &mut Vec<String>,
            links: &mut Vec<String>,
        ) -> std::io::Result<()> {
            for e in std::fs::read_dir(base)? {
                let e = e?;
                let Some(name) = e.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                let path = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                let kind = e.file_type()?;
                if kind.is_symlink() {
                    links.push(path);
                } else if kind.is_dir() {
                    walk(&e.path(), &path, files, links)?;
                } else {
                    files.push(path);
                }
            }
            Ok(())
        }
        let mut files = Vec::new();
        let mut links = Vec::new();
        let dir = if dir.is_empty() { "." } else { dir };
        match walk(std::path::Path::new(dir), "", &mut files, &mut links) {
            Ok(()) => Ok((files, links)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Vec::new(), Vec::new())),
            Err(e) => Err(HostError::from_io(&e)),
        }
    }

    /// Through the OS; where it cannot resolve paths (WASI), the path folded as text.
    fn canonicalize(&mut self, path: &str) -> Result<String, HostError> {
        let p = if path.is_empty() { "." } else { path };
        match std::fs::canonicalize(p) {
            Ok(real) => Ok(real.to_string_lossy().replace('\\', "/")),
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                Ok(puy_core::source::normalize_path(path))
            }
            Err(e) => Err(HostError::from_io(&e)),
        }
    }
}

/// Reads a source file (checks the size limit before reading).
pub fn read_source_file(path: &str) -> Result<Vec<u8>, HostError> {
    let meta = std::fs::metadata(path).map_err(|e| HostError::from_io(&e))?;
    if meta.is_dir() {
        return Err(HostError::new(HostErrorKind::IsDirectory, "is a directory"));
    }
    if meta.len() > MAX_SOURCE_SIZE {
        return Err(HostError::new(HostErrorKind::Other, TOO_LARGE_MESSAGE));
    }
    std::fs::read(path).map_err(|e| HostError::from_io(&e))
}

/// Reads stdin to the end.
pub fn read_stdin_all() -> Result<Vec<u8>, HostError> {
    let mut buf = Vec::new();
    std::io::stdin()
        .lock()
        .read_to_end(&mut buf)
        .map_err(|e| HostError::from_io(&e))?;
    if buf.len() as u64 > MAX_SOURCE_SIZE {
        return Err(HostError::new(HostErrorKind::Other, TOO_LARGE_MESSAGE));
    }
    Ok(buf)
}

/// How the runtime waits while the isolate waits (`docs/spec/tasks.md` 12.2): until a `Waker` of
/// one of its tasks calls the notifier, the isolate's next timer, or a deadline of the runtime,
/// whichever comes first.
pub struct Waiter {
    #[cfg(not(target_family = "wasm"))]
    reactor: Rc<Reactor>,
}

impl Waiter {
    /// A waiter registered as the notifier of `iso`'s `Waker`s.
    pub fn new(iso: &Isolate, reactor: Rc<Reactor>) -> Waiter {
        #[cfg(not(target_family = "wasm"))]
        {
            iso.wake_queue().set_notifier(reactor.notifier());
            Waiter { reactor }
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = (iso, reactor);
            Waiter {}
        }
    }

    /// `iso.run` returned `Waiting`: waits until it can run again (a `Waker` of one of its tasks
    /// called the notifier, or its next timer is due), or until `deadline`. A host call done on
    /// one of the runtime's threads wakes its task when done; on WASI, where every call is done
    /// at once, a wait without a timer returns at once (running again polls the calls again).
    pub fn wait(&self, iso: &mut Isolate, deadline: Option<Instant>) -> Result<(), VmError> {
        let mut limit = iso.until_next_timer().map(Duration::from_nanos);
        if let Some(d) = deadline {
            let left = d.saturating_duration_since(Instant::now());
            limit = Some(limit.map_or(left, |l| l.min(left)));
        }
        if limit.is_some_and(|l| l.is_zero()) {
            return Ok(());
        }
        self.wait_for(limit)
    }

    /// While a task of the isolate on this thread waits for I/O or work outside it (the
    /// readiness of a socket or a pipe, a job on another thread, including an extension's
    /// (`Offload`), a child process to start or end): when the isolate last did I/O (started an
    /// operation or a wait, ended an operation, closed a source, or signaled a child), or now
    /// while the work waited for is the runtime's own that ends of itself (starting a child, a
    /// file or name operation). `None` while no task waits. A runtime whose clock moves only when nothing runs (the stopped
    /// clock of tests) does not move it while that I/O is recent (`docs/design/testing.md`
    /// 3.2). Call it on the isolate's thread. On WASI every call is done at once: nothing waits.
    pub fn last_io_while_waiting(&self) -> Option<Instant> {
        #[cfg(not(target_family = "wasm"))]
        {
            let (surely, maybe) = pool::pending();
            // Work that ends of itself counts as I/O done now: it holds the clock however long
            // it takes (a child starting on a slow machine)
            if surely > 0 {
                return Some(Instant::now());
            }
            if maybe > 0 || self.reactor.has_waits() {
                return pool::last_io();
            }
        }
        None
    }

    // WASI has no threads to notify from: the wait is a sleep until the timer
    #[cfg(target_family = "wasm")]
    fn wait_for(&self, limit: Option<Duration>) -> Result<(), VmError> {
        if let Some(limit) = limit {
            std::thread::sleep(limit);
        }
        Ok(())
    }

    #[cfg(not(target_family = "wasm"))]
    fn wait_for(&self, limit: Option<Duration>) -> Result<(), VmError> {
        self.reactor
            .wait(limit)
            .map_err(|e| VmError::internal(format!("I/O reactor wait failed: {e}")))
    }
}

/// Result of a run.
pub enum RunResult {
    Exit {
        /// The first `Finished`: how the program ended (its uncaught exception is reported first).
        program: Box<ExitStatus>,
        /// The `Finished` after the finishing stage: the final exit code, leaks, and flush failure.
        last: Box<ExitStatus>,
    },
    Fatal(VmError),
}

/// Runs a module to completion (the loop in `docs/design/host-interface.md` 3.6). `prepare`
/// sees the isolate before it starts (for example, to install the default end of the program
/// with its handle). `info` writes the runtime information at the start, before the
/// initialization of the units, and keeps the line of the end, made after the finishing stage
/// (or without the isolate's section after a fatal error), for the caller to write after its
/// reports (`docs/spec/stdlib/Puy.Runtime/README.md` 5.6).
pub fn run_module(
    module: Arc<Module>,
    host: HostSet,
    reactor: Rc<Reactor>,
    config: IsolateConfig,
    args: Vec<String>,
    prepare: impl FnOnce(&Isolate),
    info: Option<&mut RuntimeInfoOutput>,
) -> Result<RunResult, IsolateError> {
    let module = VerifiedModule::new(module).map_err(IsolateError::InvalidModule)?;
    run_verified(&module, host, reactor, config, args, prepare, info)
}

/// [`run_module`] of a module verified before.
pub fn run_verified(
    module: &VerifiedModule,
    host: HostSet,
    reactor: Rc<Reactor>,
    config: IsolateConfig,
    args: Vec<String>,
    prepare: impl FnOnce(&Isolate),
    mut info: Option<&mut RuntimeInfoOutput>,
) -> Result<RunResult, IsolateError> {
    let budget = config.budget_default;
    set_running();
    let mut iso = Isolate::from_verified(module, host, config)?;
    prepare(&iso);
    if let Some(info) = info.as_deref_mut().filter(|i| i.at_startup()) {
        info.write_startup(&puy_core::vm::runtime_info_json(&iso.runtime_info()));
    }
    let mut fatal = |iso: &mut Isolate, e: VmError| {
        if let Some(info) = info.as_deref_mut().filter(|i| i.at_exit()) {
            info.set_exit(puy_core::vm::runtime_info_json(&iso.process_runtime_info()));
        }
        Ok(RunResult::Fatal(e))
    };
    iso.start_main(args)?;
    let waiter = Waiter::new(&iso, reactor);
    let mut program = None;
    loop {
        match iso.run(budget) {
            RunOutcome::Finished(st) if program.is_none() => {
                program = Some(st);
                iso.finish();
            }
            RunOutcome::Finished(last) => {
                let program = program.expect("checked by the arm above");
                if let Some(info) = info.as_deref_mut().filter(|i| i.at_exit()) {
                    info.set_exit(puy_core::vm::runtime_info_json(&iso.runtime_info()));
                }
                return Ok(RunResult::Exit {
                    program: Box::new(program),
                    last: Box::new(last),
                });
            }
            RunOutcome::BudgetExhausted => continue,
            RunOutcome::Waiting => {
                if let Err(e) = waiter.wait(&mut iso, None) {
                    return fatal(&mut iso, e);
                }
            }
            RunOutcome::Fatal(e) => return fatal(&mut iso, e),
        }
    }
}
