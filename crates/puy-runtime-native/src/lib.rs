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
use puy_core::vm::{ExitStatus, Isolate, IsolateConfig, IsolateError, RunOutcome, VmError};
use puy_host::{
    AbsentSet, HostError, HostErrorKind, HostFuture, HostSet, InlineHint, OutStream, ready,
};

mod fs;
mod io_backend;
mod os;
mod pool;
#[cfg(not(target_family = "wasm"))]
mod reactor;
mod tz;

// Keep the module, its Net method and the public availability flag on the same condition.
macro_rules! tls_support {
    ($target:meta) => {
        #[cfg($target)]
        mod tls;

        /// Whether this build provides native TLS certificate verification.
        pub const TLS_AVAILABLE: bool = cfg!($target);

        /// Reads the TLS runtime settings (`PUY_TLS_*`, `docs/design/net.md` 12.5–12.7) through
        /// `var`, reading the files they name, for the process's TLS host, which is created on
        /// first use. A value that cannot be used is the message of F0006. Builds without TLS
        /// ignore the settings.
        pub fn configure_tls(
            var: impl Fn(&str) -> Option<std::ffi::OsString>,
        ) -> Result<(), String> {
            #[cfg($target)]
            tls::TlsSettings::from_env(var)?.install();
            #[cfg(not($target))]
            let _ = var;
            Ok(())
        }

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

tls_support!(not(any(
    target_family = "wasm",
    all(windows, target_arch = "aarch64")
)));

#[cfg(not(target_family = "wasm"))]
mod net;

pub use fs::StdFs;
pub use io_backend::{IO_BACKEND_VAR, IoBackendSetting, io_backend_setting, set_io_backend};
pub use os::StdOs;
#[cfg(not(target_family = "wasm"))]
pub use pool::{IO_THREADS_VAR, io_threads, io_threads_setting, set_io_threads};
pub use puy_host::alloc::ProcessMemory;
#[cfg(not(target_family = "wasm"))]
pub use reactor::{Interest, Reactor, Registration, Source};

#[cfg(any(unix, windows))]
mod endpoint;
#[cfg(any(unix, windows))]
mod pipe;
#[cfg(any(unix, windows))]
mod poll_set;
#[cfg(any(unix, windows))]
mod process;
#[cfg(any(unix, windows))]
pub use process::{become_subreaper, reaps_orphans, set_reap_orphans};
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
    match value.map(|v| (v, v.to_str())) {
        None => Ok(None),
        Some((_, Some("1"))) => Ok(Some(true)),
        Some((_, Some("0"))) => Ok(Some(false)),
        Some((v, _)) => Err(format!(
            "invalid runtime setting `{REAP_ORPHANS_VAR}`: expected `0` or `1`, found `{}`",
            v.to_string_lossy()
        )),
    }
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
}

impl StdConsole {
    /// A console that reads the isolate's mark `inline` (`HostSet::inline`).
    pub fn new(inline: InlineHint) -> StdConsole {
        StdConsole {
            buf: Vec::new(),
            inline,
        }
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
}

/// Source of randomness (§8.9). On failure, returns a `HostError` instead of falling back to a
/// weaker substitute.
pub struct OsRandom;

impl puy_host::Random for OsRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), HostError> {
        getrandom::fill(buf)
            .map_err(|e| HostError::new(HostErrorKind::Other, format!("random source failed: {e}")))
    }
}

/// Global allocator wrapper that counts usage. Use it as `#[global_allocator]` in the runtime
/// executable.
pub struct CountingAlloc;

// SAFETY: delegates allocation and deallocation to the same shared counting allocator.
unsafe impl std::alloc::GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let p = unsafe { puy_host::alloc::CountingAlloc.alloc(layout) };
        if p.is_null() && !puy_host::alloc::in_fallible() {
            // Rust would abort on this refusal (SIGABRT, not 101), so the wrapper ends the
            // process itself (`docs/design/host-interface.md` 3.8). A refusal under the mark
            // returns null to the VM, which raises `EOutOfMemory`
            out_of_memory(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { puy_host::alloc::CountingAlloc.dealloc(ptr, layout) }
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
    use puy_core::diagnostics::json::{write_json_escaped, write_json_string};
    if !FATAL_JSON.load(Ordering::Relaxed) {
        return writeln!(w, "fatal[{code}]: {message}");
    }
    write!(
        w,
        "{{\"schema\":\"puy.diagnostics/1\",\"diagnostics\":[{{\"code\":\"{code}\",\"severity\":\"fatal\",\"name\":null,\"message\":"
    )?;
    write_json_string(w, message)?;
    write!(
        w,
        ",\"primary\":null,\"secondary\":[],\"notes\":[],\"fixes\":[],\"rendered\":\"fatal[{code}]: "
    )?;
    write_json_escaped(w, message)?;
    w.write_str("\"}],\"summary\":{\"errors\":1,\"warnings\":0,\"notes\":0}}\n")
}

/// A fixed buffer on the stack (the allocator cannot allocate to report its own failure). Text
/// past its end is cut.
struct StackText {
    buf: [u8; 512],
    len: usize,
}

impl std::fmt::Write for StackText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

/// F0003 for an allocation inside Rust that the system refused: written to standard error, then
/// exit code 101 like the panic hook (`docs/spec/diagnostics.md` 4.9).
fn out_of_memory(size: usize) -> ! {
    let mut text = StackText {
        buf: [0; 512],
        len: 0,
    };
    let mut message = StackText {
        buf: [0; 512],
        len: 0,
    };
    let _ = if RUNNING.load(Ordering::Relaxed) {
        std::fmt::Write::write_fmt(
            &mut message,
            format_args!("out of memory: allocation of {size} bytes failed"),
        )
    } else {
        std::fmt::Write::write_str(&mut message, "out of memory while compiling")
    };
    let message = std::str::from_utf8(&message.buf[..message.len]).unwrap_or("out of memory");
    let _ = write_fatal(&mut text, "F0003", message);
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(&text.buf[..text.len]);
    let _ = err.flush();
    std::process::exit(101)
}

/// The `HostSet` of the runtime: every capability (`Console`, `Env`, `Clock`, `Random`,
/// `MemoryStats`, `Fs`, `Os`, `Process`, `Net`), and the isolates ([`isolate_host`]). Pass the reactor that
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
        absent: AbsentSet::unsupported(),
        test: None,
        isolates: None,
        offload: Some(host_offload(inline.clone())),
        inline,
        io_backend: reactor.map_or(puy_host::IoBackend::Unavailable, |r| r.io_backend()),
        poll_sets: host_poll_sets(reactor),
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
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        n => n,
    }
}

/// The number of isolates the environment variable [`PARALLEL_THREADS_VAR`] asks for (`value`,
/// if set): a positive integer, or the message of a value that is not one (F0006).
#[cfg(not(target_family = "wasm"))]
pub fn parallel_threads_setting(value: Option<&std::ffi::OsStr>) -> Result<Option<usize>, String> {
    pool::count_setting(PARALLEL_THREADS_VAR, value)
}

/// Starts every isolate on an OS thread of its own, and runs it there to its end
/// (`docs/design/isolates.md` 3.1 A; `docs/spec/isolates.md` 12.8).
pub struct ThreadIsolates {
    /// The capabilities of a new isolate, made on its thread.
    make_host: Arc<MakeHost>,
}

impl ThreadIsolates {
    /// Isolates whose capabilities `make_host` makes.
    pub fn new(make_host: Box<MakeHost>) -> Arc<ThreadIsolates> {
        Arc::new(ThreadIsolates {
            make_host: Arc::from(make_host),
        })
    }
}

impl puy_host::IsolateHost for ThreadIsolates {
    fn spawn(&self, start: puy_host::IsolateStart) -> Result<(), HostError> {
        let make_host = Arc::clone(&self.make_host);
        // Named for debuggers and profilers (`docs/spec/isolates.md` 12.7)
        std::thread::Builder::new()
            .name(format!("puy-isolate-{}", start.number()))
            .stack_size(ISOLATE_STACK)
            .spawn(move || run_isolate(start, &*make_host))
            .map(|_| ())
            .map_err(|e| HostError::from_io(&e))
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
fn run_isolate(start: puy_host::IsolateStart, make_host: &MakeHost) {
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
                if let Err(e) = waiter.wait(&mut iso, None) {
                    fatal_runtime_error(&e.message);
                }
            }
            RunOutcome::Fatal(e) => fatal_runtime_error(&e.message),
        }
    }
}

fn fatal_runtime_error(message: &str) -> ! {
    let mut text = String::new();
    let _ = write_fatal(&mut text, "F0001", &format!("internal error: {message}"));
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(text.as_bytes());
    let _ = err.flush();
    std::process::exit(101);
}

/// The extensions of the runtime (`docs/design/extensions.md` 3.12): the standard library's,
/// which every target registers alike, so that a module runs on all of them. The compiler (the
/// units it finds) and the isolate (the functions it binds) take the same set.
pub fn extensions() -> puy_core::ext::ExtensionSet {
    puy_stdlib_ext::extensions()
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
        fn walk(base: &std::path::Path, rel: &str, out: &mut Vec<String>) -> std::io::Result<()> {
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
                if e.file_type()?.is_dir() {
                    walk(&e.path(), &path, out)?;
                } else {
                    out.push(path);
                }
            }
            Ok(())
        }
        let mut out = Vec::new();
        let dir = if dir.is_empty() { "." } else { dir };
        match walk(std::path::Path::new(dir), "", &mut out) {
            Ok(()) => Ok(out),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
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
        self.reactor.wait(limit).map_err(|e| VmError {
            message: format!("I/O reactor wait failed: {e}"),
        })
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
/// with its handle).
pub fn run_module(
    module: Arc<Module>,
    host: HostSet,
    reactor: Rc<Reactor>,
    config: IsolateConfig,
    args: Vec<String>,
    prepare: impl FnOnce(&Isolate),
) -> Result<RunResult, puy_core::vm::IsolateError> {
    let budget = config.budget_default;
    set_running();
    let mut iso = Isolate::new(module, host, config)?;
    prepare(&iso);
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
                return Ok(RunResult::Exit {
                    program: Box::new(program),
                    last: Box::new(last),
                });
            }
            RunOutcome::BudgetExhausted => continue,
            RunOutcome::Waiting => {
                if let Err(e) = waiter.wait(&mut iso, None) {
                    return Ok(RunResult::Fatal(e));
                }
            }
            RunOutcome::Fatal(e) => return Ok(RunResult::Fatal(e)),
        }
    }
}
