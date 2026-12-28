//! Running and comparing cases (`docs/design/testing.md` 3.2-3.6). Failures are reported as `Err` (carrying the diff).

use std::cell::RefCell;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use puy_core::bytecode::Module;
use puy_core::diagnostics::{json, render};
use puy_core::driver::compile;
use puy_core::source::MemorySourceProvider;
use puy_core::vm::{
    ExitKind, ExitStatus, HashSeed, Isolate, IsolateConfig, RunOutcome, StdoutBuffering,
};
use puy_host::{
    Absent, ByteStream, Child, HostError, HostErrorKind, HostFuture, HostSet, InlineHint,
    NamedPipeListener, Net, OpenedProcess, OutStream, PipeEnds, PipeNamespace, Process, Signals,
    SpawnSpec, TcpListener, TcpStream, UdpSocket, UnixListener, UnixStream, ready,
};
use puy_testsuite::loopback::Loopback;
use puy_testsuite::pipes::TestPipes;
use puy_testsuite::slowfs::SlowFs;
use puy_testsuite::{Case, CaseConfig, parse_config};

#[cfg(not(target_family = "wasm"))]
mod tls;

/// What a case writes or reads: shared with the isolates it starts.
type Capture = Arc<Mutex<Vec<u8>>>;

fn lock(c: &Capture) -> std::sync::MutexGuard<'_, Vec<u8>> {
    c.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
struct CaptureConsole {
    stdout: Capture,
    stderr: Capture,
    stdin: Capture,
}

impl puy_host::Console for CaptureConsole {
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        match stream {
            OutStream::Stdout => lock(&self.stdout).extend_from_slice(bytes),
            OutStream::Stderr => lock(&self.stderr).extend_from_slice(bytes),
        }
        ready(Ok(()))
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        // One line at a time, as a terminal gives it
        let mut input = lock(&self.stdin);
        let end = input
            .iter()
            .position(|b| *b == b'\n')
            .map(|p| p + 1)
            .unwrap_or(input.len())
            .min(max);
        ready(Ok(input.drain(..end).collect()))
    }
}

struct FixedEnv(Vec<(String, String)>);

impl puy_host::Env for FixedEnv {
    fn get(&mut self, name: &str) -> Result<Option<String>, HostError> {
        Ok(self
            .0
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone()))
    }

    fn vars(&mut self) -> Result<Vec<(String, String)>, HostError> {
        Ok(self.0.clone())
    }
}

/// Clients connecting to this port (the discard port) get a stream without socket options, as
/// on a host that leaves `TcpStream::option` and `set_option` out.
const NO_OPTIONS_PORT: u16 = 9;

/// A stream that keeps the default `option` and `set_option` (`Unsupported`).
struct NoOptions(Box<dyn TcpStream>);

impl ByteStream for NoOptions {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        self.0.read(max)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        self.0.write(bytes)
    }
}

impl TcpStream for NoOptions {
    fn local_addr(&self) -> Result<SocketAddr, HostError> {
        self.0.local_addr()
    }

    fn peer_addr(&self) -> Result<SocketAddr, HostError> {
        self.0.peer_addr()
    }

    fn shutdown_write(&mut self) -> Result<(), HostError> {
        self.0.shutdown_write()
    }
}

/// Fixed DNS answers, with all socket operations left to Net's defaults.
struct FixedResolver;

impl Net for FixedResolver {
    fn resolve(&mut self, host: &str) -> HostFuture<Vec<IpAddr>> {
        // A name whose resolution never answers, for the deadlines that cover resolving.
        if host == "unanswered.test" {
            return Box::pin(std::future::pending());
        }
        ready(match host {
            "example.test" => Ok(vec![
                Ipv4Addr::new(192, 0, 2, 1).into(),
                Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).into(),
            ]),
            "localhost" => Ok(vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()]),
            // For TTcpClient.Connect(Host, ...): addresses that never answer (198.51.100.0/24)
            // or are unreachable (192.0.2.0/24) on the loopback network, ahead of reachable ones.
            "ipv6-first.test" => Ok(vec![Ipv6Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into()]),
            "silent-first.test" => Ok(vec![
                Ipv4Addr::new(198, 51, 100, 1).into(),
                Ipv6Addr::LOCALHOST.into(),
            ]),
            "silent-pair.test" => Ok(vec![
                Ipv4Addr::new(198, 51, 100, 1).into(),
                Ipv4Addr::new(198, 51, 100, 2).into(),
                Ipv6Addr::LOCALHOST.into(),
            ]),
            "unreachable-first.test" => Ok(vec![
                Ipv4Addr::new(192, 0, 2, 1).into(),
                Ipv4Addr::LOCALHOST.into(),
            ]),
            // A resolver that answers with no addresses.
            "empty.test" => Ok(Vec::new()),
            "silent.test" => Ok(vec![
                Ipv4Addr::new(198, 51, 100, 1).into(),
                Ipv4Addr::new(198, 51, 100, 2).into(),
            ]),
            _ => host
                .parse()
                .map(|address| vec![address])
                .map_err(|_| HostError::new(HostErrorKind::HostNotFound, "no such host")),
        })
    }
}

/// Fixed DNS answers and a loopback network in memory.
#[derive(Default)]
struct FixedNet(Rc<RefCell<Loopback>>);

impl Net for FixedNet {
    fn resolve(&mut self, host: &str) -> HostFuture<Vec<IpAddr>> {
        FixedResolver.resolve(host)
    }

    fn tcp_connect(&mut self, to: SocketAddr) -> HostFuture<Box<dyn TcpStream>> {
        let connect = Loopback::connect(&self.0, to);
        if to.port() != NO_OPTIONS_PORT {
            return connect;
        }
        Box::pin(async move { Ok(Box::new(NoOptions(connect.await?)) as Box<dyn TcpStream>) })
    }

    fn tcp_listen(&mut self, at: SocketAddr, backlog: u32) -> HostFuture<Box<dyn TcpListener>> {
        puy_host::ready(Loopback::listen(&self.0, at, backlog))
    }

    fn udp_bind(&mut self, at: SocketAddr) -> Result<Box<dyn UdpSocket>, HostError> {
        Loopback::bind(&self.0, at)
    }

    fn unix_connect(&mut self, path: &str) -> HostFuture<Box<dyn UnixStream>> {
        self.0.borrow().unix_connect(path)
    }

    fn unix_listen(
        &mut self,
        path: &str,
        backlog: u32,
    ) -> Result<Box<dyn UnixListener>, HostError> {
        Loopback::unix_listen(&self.0, path, backlog)
    }
}

fn test_net(
    cfg: &CaseConfig,
    reactor: Option<&Rc<puy_runtime_native::Reactor>>,
    inline: &InlineHint,
    loopback: &Rc<RefCell<Loopback>>,
) -> Option<Box<dyn Net>> {
    if cfg.no_net {
        return None;
    }
    if cfg.native_net {
        let native = puy_runtime_native::host_net(reactor, inline.clone())?;
        #[cfg(not(target_family = "wasm"))]
        if cfg.tls {
            return Some(Box::new(tls::NetWithTestTrust::new(native)));
        }
        return Some(native);
    }
    Some(if cfg.resolve_only {
        Box::new(FixedResolver)
    } else {
        Box::new(FixedNet(Rc::clone(loopback)))
    })
}

/// The native process control with named pipes and FIFOs in memory (`test-pipes`). Named pipes
/// share the loopback network's Unix namespace, as the native ones are Unix sockets.
struct TestProcess {
    native: Option<Box<dyn Process>>,
    pipes: TestPipes,
}

impl Process for TestProcess {
    fn spawn(&mut self, spec: &SpawnSpec) -> HostFuture<Box<dyn Child>> {
        match &mut self.native {
            Some(native) => native.spawn(spec),
            None => ready(Err(HostError::unsupported(
                "process spawning is not available on this host",
            ))),
        }
    }

    fn pipe(&mut self) -> Result<PipeEnds, HostError> {
        match &mut self.native {
            Some(native) => native.pipe(),
            None => Err(HostError::unsupported(
                "anonymous pipes are not available on this host",
            )),
        }
    }

    fn open_process(&mut self, pid: u32) -> Result<Box<dyn OpenedProcess>, HostError> {
        match &mut self.native {
            Some(native) => native.open_process(pid),
            None => Err(HostError::unsupported(
                "opening a process by its ID is not available on this host",
            )),
        }
    }

    fn signal_group(&mut self, group: u32, number: i32) -> Result<(), HostError> {
        match &mut self.native {
            Some(native) => native.signal_group(group, number),
            None => Err(HostError::unsupported(
                "signaling a process group is not available on this host",
            )),
        }
    }

    fn reap_orphans(&mut self, on: bool) -> Result<(), HostError> {
        match &mut self.native {
            Some(native) => native.reap_orphans(on),
            None => Err(HostError::unsupported(
                "reaping orphans is not available on this host",
            )),
        }
    }

    fn reaps_orphans(&mut self) -> bool {
        self.native
            .as_mut()
            .is_some_and(|native| native.reaps_orphans())
    }

    fn become_subreaper(&mut self) -> Result<(), HostError> {
        match &mut self.native {
            Some(native) => native.become_subreaper(),
            None => Err(HostError::unsupported(
                "becoming a subreaper is not available on this host",
            )),
        }
    }

    fn named_pipe_namespace(&mut self) -> Result<PipeNamespace, HostError> {
        Ok(self.pipes.named_pipe_namespace())
    }

    fn named_pipe_connect(&mut self, path: &str) -> HostFuture<Option<Box<dyn ByteStream>>> {
        self.pipes.named_pipe_connect(path)
    }

    fn named_pipe_listen(&mut self, path: &str) -> HostFuture<Box<dyn NamedPipeListener>> {
        puy_host::ready(self.pipes.named_pipe_listen(path))
    }

    fn fifo_create(&mut self, path: &str) -> Result<(), HostError> {
        self.pipes.fifo_create(path)
    }

    fn fifo_open_reader(&mut self, path: &str) -> HostFuture<Box<dyn ByteStream>> {
        self.pipes.fifo_open_reader(path)
    }

    fn fifo_open_writer(&mut self, path: &str) -> Result<Option<Box<dyn ByteStream>>, HostError> {
        self.pipes.fifo_open_writer(path)
    }
}

/// The process control of a case: the native one, wrapped by `test-pipes`.
fn test_process(
    cfg: &CaseConfig,
    reactor: Option<&Rc<puy_runtime_native::Reactor>>,
    loopback: &Rc<RefCell<Loopback>>,
) -> Option<Box<dyn Process>> {
    if cfg.no_process {
        return None;
    }
    let native = puy_runtime_native::host_process(reactor);
    if !cfg.test_pipes {
        return native;
    }
    Some(Box::new(TestProcess {
        native,
        pipes: TestPipes::new(Rc::clone(loopback), cfg.windows_pipes),
    }))
}

/// The signals of a case: none where it has no process control.
fn test_signals(
    cfg: &CaseConfig,
    reactor: Option<&Rc<puy_runtime_native::Reactor>>,
) -> Option<Box<dyn Signals>> {
    if cfg.no_process {
        return None;
    }
    puy_runtime_native::host_signals(reactor)
}

/// The isolates a case starts (`docs/spec/isolates.md` 12.8), with the case's console,
/// environment, random source, process control and network, and the stopped clock of the case
/// when it has one (they share its time, and tell `waits` how they wait, so that the runner moves
/// it only when all of them wait). They run on their own threads natively, or in turns on the
/// thread of the case on wasm32 (16).
fn isolates(
    cfg: &CaseConfig,
    console: &CaptureConsole,
    time: Option<&Arc<puy_testsuite::FixedTime>>,
    waits: &Arc<IsolateBoard>,
) -> Option<Arc<dyn puy_host::IsolateHost>> {
    let time = time.cloned();
    let console = (!cfg.no_console).then(|| console.clone());
    let env = !cfg.no_env;
    let absent = host_absences(cfg);
    let cfg = cfg.clone();
    let make_host = Box::new(move |reactor: Option<&Rc<puy_runtime_native::Reactor>>| {
        let loopback = Rc::default();
        let inline = InlineHint::default();
        HostSet {
            console: console
                .clone()
                .map(|c| Box::new(c) as Box<dyn puy_host::Console>),
            env: env.then(|| Box::new(FixedEnv(test_env(&cfg))) as Box<dyn puy_host::Env>),
            clock: time.as_ref().map(|time| fixed_clock(&cfg, time)),
            random: puy_testsuite::random_source(&cfg),
            process: test_process(&cfg, reactor, &loopback),
            signals: test_signals(&cfg, reactor),
            net: test_net(&cfg, reactor, &inline, &loopback),
            offload: Some(puy_runtime_native::host_offload(inline.clone())),
            inline,
            absent: puy_host::AbsentSet {
                process: absent.process,
                net: absent.net,
                ..Default::default()
            },
            ..HostSet::empty()
        }
    });
    Some(puy_runtime_native::isolate_host_watched(
        make_host,
        Arc::clone(waits) as Arc<dyn puy_runtime_native::IsolateWaits>,
    ))
}

/// The stopped clock of a case on `time` (`clock=` and the settings that go with it).
fn fixed_clock(cfg: &CaseConfig, time: &Arc<puy_testsuite::FixedTime>) -> Box<dyn puy_host::Clock> {
    Box::new(puy_testsuite::FixedClock {
        time: Arc::clone(time),
        zone_name: cfg.tz.clone().or_else(|| cfg.tz_posix.clone()),
        zone_is_posix: cfg.tz_posix.is_some(),
        zone: match &cfg.tz_posix {
            Some(rule) => puy_stdlib_ext::tz::Zone::from_posix(rule).ok(),
            None => cfg.tz.as_deref().and_then(puy_stdlib_ext::tz::Zone::named),
        },
        offset: cfg.tz_offset,
        changes: cfg.tz_changes.clone(),
        mono_step: cfg.mono_step,
    })
}

/// The instant the stopped clock of a case starts at when it does not say (`clock=`):
/// 2026-01-01T00:00:00Z. Examples, `tls` and `test-child` cases get a clock without settings.
const DEFAULT_CLOCK: i64 = 1_767_225_600_000_000_000;

/// The seed of the examples' source of random numbers, a sequence that does not repeat
/// ([`puy_testsuite::SequenceRandom`]) so that the values an example draws (session IDs, nonces
/// of tickets) differ. The runner's host has no source unless a case specifies `random=`. This
/// default lets examples such as `THttpServer.Create` seed a `TRandom` from the host during
/// runner tests. The source belongs only to the runner. Example programs leave seeding to the OS
/// when run with `puy run`, as user programs should. A test that needs fixed random numbers
/// specifies `random=` in its case. The runner does not compare example output, so the
/// value is arbitrary (`docs/design/testing.md` 3.11).
const DEFAULT_RANDOM: i64 = 12345;

/// How long after the last I/O of an isolate a wait on I/O or work outside the isolates (a
/// socket, a pipe, a child process, a job on another thread) keeps the stopped clock from
/// moving. After it the wait no longer does, so that a case sees the timeout of I/O that does
/// not end (a peer that sends nothing) after it, not never (`docs/design/testing.md` 3.2).
const IO_WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(1);

/// How the isolates a case started wait ([`puy_runtime_native::IsolateWaits`]): the runner moves
/// the stopped clock only when all of them wait, to the earliest of their timers, and not while
/// one of them waits for I/O.
#[derive(Default)]
struct IsolateBoard(Mutex<std::collections::HashMap<u64, IsolateWait>>);

#[derive(Clone, Copy)]
enum IsolateWait {
    Running,
    Waiting {
        next_timer: Option<u64>,
        /// When it last did I/O, while it waits for I/O
        io: Option<std::time::Instant>,
    },
}

/// What the isolates a case started wait for, when none of them runs.
struct BoardWaits {
    next_timer: Option<u64>,
    /// When an isolate that waits for I/O last did I/O (the latest of them)
    io: Option<std::time::Instant>,
}

impl IsolateBoard {
    fn table(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<u64, IsolateWait>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `None` while one of the isolates runs (or is about to look at its timers).
    fn waits(&self) -> Option<BoardWaits> {
        let mut all = BoardWaits {
            next_timer: None,
            io: None,
        };
        for wait in self.table().values() {
            match *wait {
                IsolateWait::Running => return None,
                IsolateWait::Waiting { next_timer, io } => {
                    all.next_timer = earliest(all.next_timer, next_timer);
                    all.io = all.io.max(io);
                }
            }
        }
        Some(all)
    }
}

fn earliest(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        _ => a.or(b),
    }
}

impl puy_runtime_native::IsolateWaits for IsolateBoard {
    fn running(&self, number: u64) {
        self.table().insert(number, IsolateWait::Running);
    }

    fn waiting(&self, number: u64, next_timer: Option<u64>, io: Option<std::time::Instant>) {
        self.table()
            .insert(number, IsolateWait::Waiting { next_timer, io });
    }

    fn ended(&self, number: u64) {
        self.table().remove(&number);
    }
}

fn host_absences(cfg: &CaseConfig) -> puy_host::AbsentSet {
    if cfg.absent_unsupported {
        puy_host::AbsentSet::unsupported()
    } else {
        let mut absent = puy_host::AbsentSet::default();
        if cfg!(target_arch = "wasm32") && !cfg.no_process {
            absent.process = Absent::Unsupported;
        }
        absent
    }
}

/// The environment variables of a case.
fn test_env(cfg: &CaseConfig) -> Vec<(String, String)> {
    let mut env = vec![
        ("PUY_TEST_HOME".into(), "/home/puy".into()),
        ("EMPTY".into(), String::new()),
    ];
    if cfg.test_child {
        let child = std::path::Path::new(env!("CARGO_BIN_EXE_puy-test-child"));
        let dir = child
            .parent()
            .expect("Cargo supplies an absolute fixture path");
        let relative = if cfg!(windows) {
            r".\puy-test-child.exe"
        } else {
            "./puy-test-child"
        };
        env.extend([
            (
                "PUY_TEST_CHILD".into(),
                child.to_string_lossy().into_owned(),
            ),
            (
                "PUY_TEST_CHILD_DIR".into(),
                dir.to_string_lossy().into_owned(),
            ),
            ("PUY_TEST_CHILD_RELATIVE".into(), relative.into()),
            // A directory for the files that children read and write (`TStdio.FromFile`).
            ("PUY_TEST_TMP".into(), env!("CARGO_TARGET_TMPDIR").into()),
        ]);
        #[cfg(windows)]
        if let Ok(root) = std::env::var("SystemRoot") {
            env.push(("SystemRoot".into(), root));
        }
    }
    env
}

/// Units that take the place of the test extensions of the same names (`tests/shared_ext.rs`).
pub static INSTEAD: std::sync::OnceLock<Vec<&'static puy_core::ext::Extension>> =
    std::sync::OnceLock::new();

/// The extensions a case is compiled and run with (`test-ext`; `docs/design/testing.md` 3.2).
fn test_extensions(cfg: &CaseConfig) -> puy_core::ext::ExtensionSet {
    if cfg.test_ext {
        let mut extensions = puy_core::ext::ExtensionSet::new();
        for e in INSTEAD.get().into_iter().flatten() {
            extensions.add(e);
        }
        // The first of a name stays
        for e in puy_testsuite::ext::extensions().iter() {
            extensions.add(e);
        }
        #[cfg(not(target_family = "wasm"))]
        if cfg.tls {
            return extensions.with(tls::server_ext::extension());
        }
        extensions
    } else {
        puy_stdlib_ext::extensions()
    }
}

/// Runs a case and compares it against the expectations.
/// Runs one case. On native, it runs on a thread with a 16MB stack, same as the `puy` command
/// (a chain of `if`s at the nesting limit of 256 exceeds 2MB in debug builds;
/// `docs/design/compiler-pipeline.md` 3.11). On wasm32, the linker's `-zstack-size` enlarges it.
pub fn run_case(case: &'static Case) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(move || run_case_inner(case))
            .map_err(|e| format!("{}: cannot spawn thread: {e}", case.name))?
            .join()
            .map_err(|_| format!("{}: the case panicked", case.name))?
    }
    #[cfg(target_arch = "wasm32")]
    {
        run_case_inner(case)
    }
}

fn run_case_inner(case: &Case) -> Result<(), String> {
    let src = case.source();
    let mut cfg = parse_config(src).map_err(|e| format!("{}: {e}", case.name))?;
    if cfg.tls && !puy_runtime_native::TLS_AVAILABLE {
        eprintln!("skipped (tls unavailable): {}", case.name);
        return Ok(());
    }
    if cfg.native_only && cfg!(target_arch = "wasm32") {
        eprintln!("skipped (native-only): {}", case.name);
        return Ok(());
    }
    if !puy_runtime_native::TLS_AVAILABLE && cfg.no_net {
        cfg.defines.push("TEST_TLS_PLATFORM_UNAVAILABLE".into());
    }
    let update = std::env::var_os("PUY_UPDATE_GOLDEN").is_some_and(|v| v == "1");
    let mut failures: Vec<String> = Vec::new();
    let (path, mut provider, opts) =
        puy_testsuite::compile_options(case, &cfg, test_extensions(&cfg));
    let out = compile(&path, src.to_vec(), &mut provider, &opts);
    if case.group == "examples" {
        // The runner normally has no random source without `random=`. Supply one here so
        // examples that seed a TRandom from their host (such as THttpServer.Create) can run,
        // one that does not repeat (an example may draw two values that must differ).
        // Both the example and its child isolates get it through the case configuration.
        // This assignment is solely for the test host. Example and user programs run with
        // the OS source under `puy run`; a regular test that needs fixed numbers says `random=`.
        // The runner does not compare example output, so the seed is arbitrary.
        cfg.random = Some(DEFAULT_RANDOM);
        cfg.random_sequence = true;
        return run_example(case, &cfg, &out, &path);
    }
    let has_errors = out.diagnostics.iter().any(|d| d.is_error());
    let is_diff = case.group == "diff";

    // Stage dumps
    if let Some(tokens) = &out.stages.tokens {
        let actual = puy_core::lexer::dump_tokens(
            tokens,
            &out.sources.get(puy_core::source::FileId(0)).bytes,
        );
        compare_text(
            case,
            "tokens",
            actual.as_bytes(),
            update,
            false,
            &mut failures,
        );
    }
    if let Some(cst) = &out.stages.cst {
        let actual = puy_core::parser::dump_cst(cst);
        compare_text(case, "cst", actual.as_bytes(), update, false, &mut failures);
    }
    if let Some(p) = &out.stages.hir {
        let actual =
            puy_core::sema::dump::dump_hir(p, out.sources.get(puy_core::source::FileId(0)));
        compare_text(case, "hir", actual.as_bytes(), update, false, &mut failures);
    }
    if let Some(m) = &out.stages.ir {
        let actual = puy_core::ir::dump_ir(m);
        compare_text(case, "ir", actual.as_bytes(), update, false, &mut failures);
    } else if case.file("ir").is_some() {
        failures.push("expected an .ir dump but compilation produced no IR".into());
    }
    if let Some(m) = &out.stages.module {
        let actual = puy_core::bytecode::disassemble(m);
        compare_text(
            case,
            "bytecode",
            actual.as_bytes(),
            update,
            false,
            &mut failures,
        );
    } else if case.file("bytecode").is_some() {
        failures.push("expected a .bytecode dump but compilation produced no module".into());
    }

    // Diagnostics
    let diag_text = render::render_all(&out.diagnostics, &out.sources);
    if is_diff {
        if !out.diagnostics.is_empty() {
            failures.push(format!(
                "diff/ cases must compile without diagnostics:\n{diag_text}"
            ));
        }
    } else {
        compare_text_required(case, "diag", diag_text.as_bytes(), update, &mut failures);
    }
    // JSON
    let mut json_parts: Vec<String> = Vec::new();
    if !out.diagnostics.is_empty() {
        json_parts.push(json::diagnostics_json(&out.diagnostics, &out.sources));
    }
    // Applying fix suggestions: to the program, and in a package to the units too
    // (`docs/spec/units.md` 8.3). A package always runs it, so that a unit rewritten without an
    // expectation fails without `PUY_UPDATE_GOLDEN=1` too.
    let fixed_units = case.fixed_units();
    if case.file("fixed.pas").is_some() || case.package || update {
        let mut provider2 = MemorySourceProvider::new();
        for (name, bytes) in case.includes() {
            provider2 = provider2.with_file(name, bytes.to_vec());
        }
        let r = puy_core::fix::fix(&path, src.to_vec(), &mut provider2, &opts, false);
        let fixed = puy_core::fix::normalize_newlines(r.fixed(&path).unwrap_or(src));
        if case.file("fixed.pas").is_some() || (update && r.fixed(&path).is_some()) {
            compare_text(case, "fixed.pas", &fixed, update, false, &mut failures);
        }
        for f in r.files.iter().filter(|f| f.path != path) {
            let actual = puy_core::fix::normalize_newlines(&f.bytes);
            let expected = fixed_units
                .iter()
                .find(|(p, _)| *p == f.path)
                .map(|(_, b)| *b);
            compare_unit_fixed(case, &f.path, expected, &actual, update, &mut failures);
        }
        // An expectation for a unit that `puy fix` leaves as it is
        for (unit, expected) in &fixed_units {
            if r.fixed(unit).is_none() {
                let original = case
                    .files
                    .iter()
                    .find(|(n, _)| n == unit)
                    .map(|(_, b)| puy_core::fix::normalize_newlines(b))
                    .unwrap_or_default();
                compare_unit_fixed(case, unit, Some(expected), &original, update, &mut failures);
            }
        }
    }

    // Execution
    let wants_run = is_diff
        || case.file("out").is_some()
        || case.file("code").is_some()
        || case.file("err").is_some();
    if has_errors
        && (case.file("out").is_some() || case.file("code").is_some() || case.file("err").is_some())
    {
        failures.push(
            "the case has compile errors but also expects a run (.out / .code / .err)".into(),
        );
    }
    // A unit is checked, not run (`docs/spec/units.md` 1)
    if !has_errors && !out.is_unit && (wants_run || !is_diff) {
        let module_bytes = out
            .module
            .as_deref()
            .expect("a module when there are no errors");
        {
            let (stdout, stderr, status, last) = execute(case, &cfg, module_bytes, &path);
            let code = last.exit_code();
            if is_diff || case.file("out").is_some() || update {
                if is_diff {
                    compare_text_required(case, "out", &stdout, update, &mut failures);
                } else {
                    compare_text(case, "out", &stdout, update, true, &mut failures);
                }
            } else if !stdout.is_empty() && !is_diff {
                // Output with no .out in golden means the expectation was forgotten
                failures.push(format!(
                    "stdout is not empty but there is no .out file:\n{}",
                    String::from_utf8_lossy(&stdout)
                ));
            }
            let expected_code: u8 = case
                .file("code")
                .map(|b| String::from_utf8_lossy(b).trim().parse::<u8>().unwrap_or(0))
                .unwrap_or(0);
            if code != expected_code {
                if update && !is_diff {
                    write_expected(case, "code", format!("{code}\n").as_bytes());
                } else {
                    failures.push(format!("exit code: expected {expected_code}, got {code}"));
                }
            }
            if !is_diff {
                compare_text_required(case, "err", &stderr, update, &mut failures);
            }
            if let ExitKind::UncaughtException(rep) = &status.kind {
                json_parts.push(rep.to_json());
            }
            for rep in &status.halt_exceptions {
                json_parts.push(rep.to_halt_json());
            }
            if let Some(rep) = &status.unfinished {
                json_parts.push(rep.to_json());
            }
            for rep in &last.fini_exceptions {
                json_parts.push(rep.to_json());
            }
            for rep in &last.halt_exceptions {
                json_parts.push(rep.to_halt_json());
            }
            compare_leaks(case, &last.leaks, update, &mut failures);
            if !last.leaks.is_empty() {
                json_parts.push(puy_core::vm::leaks_json(&last.leaks));
            }
        }
    }
    if !is_diff {
        compare_json(case, &json_parts, update, &mut failures);
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("case `{}`:\n{}", case.name, failures.join("\n")))
    }
}

/// An example in `examples/` (a program or a package directory; `docs/design/testing.md` 3.11):
/// compiles without diagnostics, runs to completion with exit code 0, prints something, writes
/// nothing to stderr and frees every heap block. There are no expectation files.
fn run_example(
    case: &Case,
    cfg: &CaseConfig,
    out: &puy_core::driver::CompileOutput,
    path: &str,
) -> Result<(), String> {
    let name = case.name.strip_prefix("example_").unwrap_or(case.name);
    let fail = |what: String| Err(format!("example `{name}`: {what}"));
    if !out.diagnostics.is_empty() {
        return fail(format!(
            "examples must compile without diagnostics:\n{}",
            render::render_all(&out.diagnostics, &out.sources)
        ));
    }
    let Some(module_bytes) = out.module.as_deref() else {
        return fail("compilation produced no module".into());
    };
    let (stdout, stderr, _, last) = execute(case, cfg, module_bytes, path);
    let mut failures = Vec::new();
    if last.exit_code() != 0 {
        failures.push(format!("exit code {}", last.exit_code()));
    }
    if stdout.is_empty() {
        failures.push("nothing was written to stdout".into());
    }
    if !stderr.is_empty() {
        failures.push(format!("stderr:\n{}", String::from_utf8_lossy(&stderr)));
    }
    compare_leaks(case, &last.leaks, false, &mut failures);
    if failures.is_empty() {
        Ok(())
    } else {
        fail(failures.join("\n"))
    }
}

/// Compares the leak report with `.leak` (`docs/design/lifetime.md` 3.12). Without the file no block may be left.
/// Only `lifetime/` cases may expect leaks.
fn compare_leaks(case: &Case, leaks: &[(String, u64)], update: bool, failures: &mut Vec<String>) {
    let actual = puy_core::vm::render_leaks(leaks);
    if case.group != "lifetime" {
        if case.file("leak").is_some() {
            failures.push(".leak is only allowed in lifetime/ cases".into());
        }
        if !actual.is_empty() {
            failures.push(format!("heap blocks were not freed:\n{actual}"));
        }
        return;
    }
    compare_text_required(case, "leak", actual.as_bytes(), update, failures);
}

/// The files a package example reads with `Puy.Resources` (`docs/design/testing.md` 3.11): its
/// files other than `puy.toml`, `puy.lock`, the Pascal sources and the names with a part that
/// starts with `.` (which `resources` never names; `docs/spec/build.md` 5.1), from memory
/// (`build.rs` leaves out `dist/`). The runner does not read the
/// `resources` of `puy.toml`; `examples_run_cleanly` in `puy-cli` runs the example with
/// `puy run`, which does.
fn example_resources(case: &Case) -> Option<Arc<dyn puy_host::Resources>> {
    if case.group != "examples" || !case.package {
        return None;
    }
    let files: Vec<(&'static str, &'static [u8])> = case
        .files
        .iter()
        .filter(|(name, _)| {
            !matches!(*name, "puy.toml" | "puy.lock")
                && !name.ends_with(".pas")
                && !name.split('/').any(|part| part.starts_with('.'))
        })
        .copied()
        .collect();
    Some(Arc::new(MemoryResources { files }))
}

/// The files of the program's package (number 0), held in memory in the order of their names.
struct MemoryResources {
    files: Vec<(&'static str, &'static [u8])>,
}

impl MemoryResources {
    /// Whether some file is under the directory `dir` (the root `""` always is one).
    fn is_directory(&self, dir: &str) -> bool {
        dir.is_empty()
            || self
                .files
                .iter()
                .any(|(name, _)| puy_host::resource_is_under(name, dir))
    }
}

impl puy_host::Resources for MemoryResources {
    fn package(&self, _name: &str) -> Option<u32> {
        None
    }

    fn info(&self, package: u32, name: &str) -> Result<Option<puy_host::ResourceInfo>, HostError> {
        if package != 0 {
            return Ok(None);
        }
        let size = self
            .files
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, b)| b.len());
        let directory = size.is_none() && self.is_directory(name);
        if size.is_none() && !directory {
            return Ok(None);
        }
        Ok(Some(puy_host::ResourceInfo {
            directory,
            size: size.unwrap_or(0) as u64,
            modified: None,
            digest: None,
            gzip: None,
        }))
    }

    fn read(&self, package: u32, name: &str) -> Result<Option<Vec<u8>>, HostError> {
        Ok((package == 0)
            .then(|| self.files.iter().find(|(n, _)| *n == name))
            .flatten()
            .map(|(_, b)| b.to_vec()))
    }

    fn list(&self, package: u32, dir: &str) -> Result<Vec<String>, HostError> {
        if package != 0 {
            return Ok(Vec::new());
        }
        let mut names: Vec<String> = self
            .files
            .iter()
            .map(|(n, _)| *n)
            .filter(|n| puy_host::resource_is_under(n, dir))
            .map(str::to_string)
            .collect();
        names.sort();
        Ok(names)
    }
}

/// Runs with a host that captures the module, including the finishing stage (`Isolate::finish`).
/// Returns (stdout, the text the runtime writes to stderr, the program's exit status, the status after the finishing stage).
fn execute(
    case: &Case,
    cfg: &CaseConfig,
    module_bytes: &[u8],
    path: &str,
) -> (Vec<u8>, Vec<u8>, ExitStatus, ExitStatus) {
    let module =
        Arc::new(Module::decode(module_bytes, puy_core::VERSION).expect("module verifies"));
    let stdout = Capture::default();
    let stderr = Capture::default();
    let stdin = Arc::new(Mutex::new(
        case.file("in").map(|b| b.to_vec()).unwrap_or_default(),
    ));
    let console = CaptureConsole {
        stdout: stdout.clone(),
        // `merge-stderr`: one capture in the order of the writes
        stderr: if cfg.merge_stderr {
            stdout.clone()
        } else {
            stderr.clone()
        },
        stdin,
    };
    let mem = puy_testsuite::memfs::MemHost::new();
    // Examples carry no settings but may sleep and wait with deadlines; `tls` and `test-child`
    // cases wait on real I/O. They get a stopped clock that does not move while I/O is
    // outstanding (`docs/design/testing.md` 3.2, 3.11).
    let is_example = case.group == "examples";
    let clock = cfg
        .clock
        .or((cfg.tls || cfg.test_child || is_example).then_some(DEFAULT_CLOCK));
    let time = clock.map(|nanos| puy_testsuite::FixedTime::new(nanos, cfg.mono));
    let board = Arc::new(IsolateBoard::default());
    let reactor = puy_runtime_native::Reactor::new().expect("native reactor");
    let loopback = Rc::default();
    let inline = InlineHint::default();
    let host = HostSet {
        fs: cfg.test_fs.then(|| {
            if cfg.slow_fs {
                Box::new(SlowFs::new(mem.fs(), inline.clone()))
            } else {
                mem.fs()
            }
        }),
        clock: time.as_ref().map(|time| fixed_clock(cfg, time)),
        random: puy_testsuite::random_source(cfg),
        os: cfg
            .test_fs
            .then(|| mem.os(cfg.os.as_deref().unwrap_or("linux"))),
        process: test_process(cfg, Some(&reactor), &loopback),
        signals: test_signals(cfg, Some(&reactor)),
        net: test_net(cfg, Some(&reactor), &inline, &loopback),
        offload: Some(puy_runtime_native::host_offload(inline.clone())),
        inline,
        absent: host_absences(cfg),
        console: if cfg.no_console {
            None
        } else {
            Some(Box::new(console.clone()))
        },
        env: if cfg.no_env {
            None
        } else {
            Some(Box::new(FixedEnv(test_env(cfg))))
        },
        isolates: isolates(cfg, &console, time.as_ref(), &board),
        ..HostSet::empty()
    };
    let config = IsolateConfig {
        memory_limit: cfg.memory_limit,
        stack_limit: cfg.stack_limit.unwrap_or(256 * 1024 * 1024),
        hash_seed: HashSeed::Fixed(0),
        budget_default: 10_000,
        stdout_buffering: match cfg.stdout_buffering.as_deref() {
            Some("line") => StdoutBuffering::Line,
            Some("none") => StdoutBuffering::None,
            _ => StdoutBuffering::Full,
        },
        leak_check: true,
        variable_dump: cfg.variable_dump,
        extensions: test_extensions(cfg),
        long_host_operation: std::time::Duration::from_millis(
            cfg.long_host_operation_ms.unwrap_or(0),
        ),
        // The cases do not show the time of the records (docs/design/logging.md 6.1) unless
        // they ask for it (`log-time=utc`)
        log: puy_core::log::LogConfig {
            time: cfg
                .log_time
                .as_deref()
                .map(|v| puy_core::log::LogTime::parse(v).expect("checked by parse_config"))
                .unwrap_or(puy_core::log::LogTime::None),
            levels: cfg
                .log_level
                .as_deref()
                .map(|v| puy_core::log::LogLevels::parse(v).expect("checked by parse_config"))
                .unwrap_or_default(),
            format: cfg
                .log_format
                .as_deref()
                .map(|v| puy_core::log::LogFormat::parse(v).expect("checked by parse_config"))
                .unwrap_or_default(),
            ..Default::default()
        },
        shutdown_grace: std::time::Duration::from_secs(3),
        parallel_tests: false,
        random_seed: (!cfg.no_random_seed).then(|| cfg.random_seed.unwrap_or(0) as u64),
        settings: Default::default(),
        resources: example_resources(case),
        probe: None,
    };
    let mut iso = Isolate::new(module, host, config).expect("isolate");
    #[cfg(not(target_arch = "wasm32"))]
    let waiter = puy_runtime_native::Waiter::new(&iso, reactor);
    let mut args = vec![path.to_string()];
    if let Some(a) = case.file("args") {
        args.extend(String::from_utf8_lossy(a).lines().map(|l| l.to_string()));
    }
    iso.start_main(args).expect("start");
    let run = |iso: &mut Isolate| loop {
        match iso.run(10_000) {
            RunOutcome::Finished(st) => break st,
            RunOutcome::BudgetExhausted => continue,
            // A timer on the stopped clock: it moves on to the earliest timer of the isolates
            // instead of waiting, once none of them runs (`docs/spec/isolates.md` 13.6) and none
            // waits for I/O it did less than `IO_WAIT_LIMIT` ago (`docs/design/testing.md` 3.2)
            RunOutcome::Waiting => {
                if let Some(time) = &time
                    && !iso.isolates_running()
                    && let Some(others) = board.waits()
                    && let Some(at) = earliest(iso.next_timer(), others.next_timer)
                    && at > time.mono()
                {
                    #[cfg(not(target_arch = "wasm32"))]
                    let io = others.io.max(waiter.last_io_while_waiting());
                    #[cfg(target_arch = "wasm32")]
                    let io = others.io;
                    if io.is_none_or(|since| since.elapsed() >= IO_WAIT_LIMIT) {
                        time.reach(at);
                        continue;
                    }
                }
                // An isolate the case started, or I/O, wakes the wait for its result (a short
                // limit keeps a case that waits on nothing from hanging)
                #[cfg(not(target_arch = "wasm32"))]
                waiter
                    .wait(
                        iso,
                        Some(std::time::Instant::now() + std::time::Duration::from_millis(10)),
                    )
                    .unwrap_or_else(|e| panic!("fatal: {}", e.message));
            }
            RunOutcome::Fatal(e) => panic!("fatal: {}", e.message),
        }
    };
    let status = run(&mut iso);
    iso.finish();
    let last = run(&mut iso);
    // What the program wrote to stderr (`ErrOutput`), then the reports, built the same way as the
    // runtime loop
    let mut err_text: Vec<u8> = lock(&stderr).clone();
    if let ExitKind::UncaughtException(rep) = &status.kind {
        err_text.extend_from_slice(rep.render().as_bytes());
    }
    for rep in &status.halt_exceptions {
        err_text.extend_from_slice(rep.render_halt().as_bytes());
    }
    if let Some(rep) = &status.unfinished {
        err_text.extend_from_slice(rep.render().as_bytes());
    }
    for rep in &last.fini_exceptions {
        err_text.extend_from_slice(rep.render().as_bytes());
    }
    for rep in &last.halt_exceptions {
        err_text.extend_from_slice(rep.render_halt().as_bytes());
    }
    if let Some(e) = status.stdout_error.as_ref().or(last.stdout_error.as_ref()) {
        err_text.extend_from_slice(
            format!("error: failed to write to stdout: {}\n", e.message).as_bytes(),
        );
    }
    let out = lock(&stdout).clone();
    (out, err_text, status, last)
}

fn expected_path(case: &Case, ext: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(puy_testsuite::TESTS_DIR).join(case.group);
    if case.package {
        // `<group>/…/<name>/<stem>.<ext>`: find the package directory by its `puy.toml`
        let pkg = find_dir(&dir, case.name).unwrap_or_else(|| dir.join(case.name));
        return pkg.join(format!("{}.{ext}", case.stem));
    }
    // Case in a subfolder: find where the .pas is
    let want = format!("{}.pas", case.name);
    let found = find_file(&dir, &want).unwrap_or_else(|| dir.join(&want));
    found.with_file_name(format!("{}.{ext}", case.name))
}

fn find_dir(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == name) && p.join("puy.toml").is_file() {
                return Some(p);
            }
            if let Some(f) = find_dir(&p, name) {
                return Some(f);
            }
        }
    }
    None
}

fn find_file(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_file(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

fn write_expected(case: &Case, ext: &str, bytes: &[u8]) {
    let p = expected_path(case, ext);
    if bytes.is_empty() && ext != "out" {
        let _ = std::fs::remove_file(&p);
        return;
    }
    std::fs::write(&p, bytes).unwrap_or_else(|e| panic!("cannot write {}: {e}", p.display()));
}

/// Compares byte-for-byte with the expectation file if it exists (otherwise does not compare).
/// With `create`, under `PUY_UPDATE_GOLDEN=1` the expectation file is created even if missing (unless empty).
fn compare_text(
    case: &Case,
    ext: &str,
    actual: &[u8],
    update: bool,
    create: bool,
    failures: &mut Vec<String>,
) {
    match case.file(ext) {
        Some(expected) => {
            if expected != actual {
                if update {
                    write_expected(case, ext, actual);
                } else {
                    failures.push(diff_message(ext, expected, actual));
                }
            }
        }
        None => {
            if update && create && !actual.is_empty() {
                write_expected(case, ext, actual);
            }
        }
    }
}

/// Compares the result of `puy fix` on a unit of a package with `<path without .pas>.fixed.pas`.
/// A unit rewritten without an expectation is a failure (written under `PUY_UPDATE_GOLDEN=1`), so
/// that a case cannot rewrite a unit unnoticed.
fn compare_unit_fixed(
    case: &Case,
    unit: &str,
    expected: Option<&[u8]>,
    actual: &[u8],
    update: bool,
    failures: &mut Vec<String>,
) {
    let rel = format!("{}.fixed.pas", unit.strip_suffix(".pas").unwrap_or(unit));
    if expected == Some(actual) {
        return;
    }
    if update {
        let pkg = std::path::Path::new(puy_testsuite::TESTS_DIR).join(case.group);
        let pkg = find_dir(&pkg, case.name).unwrap_or_else(|| pkg.join(case.name));
        let p = pkg.join(&rel);
        std::fs::write(&p, actual).unwrap_or_else(|e| panic!("cannot write {}: {e}", p.display()));
        return;
    }
    match expected {
        Some(e) => failures.push(diff_message_for(&rel, e, actual)),
        None => failures.push(format!(
            "`puy fix` rewrites `{unit}` but there is no `{rel}`:\n{}",
            String::from_utf8_lossy(actual)
        )),
    }
}

/// If there is no expectation file, requires the output to be empty (`.diag`, `.err`).
fn compare_text_required(
    case: &Case,
    ext: &str,
    actual: &[u8],
    update: bool,
    failures: &mut Vec<String>,
) {
    let expected: &[u8] = case.file(ext).unwrap_or(b"");
    if expected != actual {
        if update {
            write_expected(case, ext, actual);
        } else {
            failures.push(diff_message(ext, expected, actual));
        }
    }
}

fn compare_json(case: &Case, parts: &[String], update: bool, failures: &mut Vec<String>) {
    let actual: Vec<serde_json::Value> = parts
        .iter()
        .map(|p| serde_json::from_str(p).expect("valid JSON"))
        .collect();
    match case.file("json") {
        Some(expected_bytes) => {
            let expected: serde_json::Value = match serde_json::from_slice(expected_bytes) {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!(".json is not valid JSON: {e}"));
                    return;
                }
            };
            let actual_v = serde_json::Value::Array(actual.clone());
            if expected != actual_v {
                if update {
                    write_expected(case, "json", pretty_json(&actual).as_bytes());
                } else {
                    failures.push(diff_message(
                        "json",
                        serde_json::to_string_pretty(&expected).unwrap().as_bytes(),
                        pretty_json(&actual).as_bytes(),
                    ));
                }
            }
        }
        None => {
            // No .json means no comparison
        }
    }
}

/// A single JSON array in emission order, pretty-printed with 2-space indent (keys in the order of the chapter 7 table).
fn pretty_json(parts: &[serde_json::Value]) -> String {
    let mut s = serde_json::to_string_pretty(&serde_json::Value::Array(parts.to_vec())).unwrap();
    s.push('\n');
    s
}

fn diff_message(ext: &str, expected: &[u8], actual: &[u8]) -> String {
    diff_message_for(&format!(".{ext}"), expected, actual)
}

/// The difference between an expectation file (`what`) and the actual output.
fn diff_message_for(what: &str, expected: &[u8], actual: &[u8]) -> String {
    let e = String::from_utf8_lossy(expected);
    let a = String::from_utf8_lossy(actual);
    let mut msg =
        format!("{what} differs\n--- expected\n{e}\n--- actual\n{a}\n--- first difference:\n");
    let el: Vec<&str> = e.lines().collect();
    let al: Vec<&str> = a.lines().collect();
    for i in 0..el.len().max(al.len()) {
        let x = el.get(i).copied().unwrap_or("<missing>");
        let y = al.get(i).copied().unwrap_or("<missing>");
        if x != y {
            msg.push_str(&format!(
                "line {}:\n  expected: {x}\n  actual:   {y}\n",
                i + 1
            ));
            break;
        }
    }
    msg
}

#[cfg(test)]
mod leak_tests {
    use super::*;

    const LEAK_TEXT: &[u8] =
        b"warning: 3 heap blocks were not freed\n  Hello.TNode: 2\n  string: 1\n";

    fn leaks() -> Vec<(String, u64)> {
        vec![("Hello.TNode".into(), 2), ("string".into(), 1)]
    }

    fn check(case: &Case, leaks: &[(String, u64)]) -> Vec<String> {
        let mut failures = Vec::new();
        compare_leaks(case, leaks, false, &mut failures);
        failures
    }

    // A lifetime/ case passes when the report matches its .leak byte for byte.
    #[test]
    fn leak_matches_expectation() {
        let case = Case {
            group: "lifetime",
            name: "cycle",
            stem: "cycle",
            package: false,
            files: &[("cycle.leak", LEAK_TEXT)],
        };
        assert_eq!(check(&case, &leaks()), Vec::<String>::new());
    }

    // A different report (count or type) fails against .leak, and so does no leak at all.
    #[test]
    fn leak_differs_from_expectation() {
        let case = Case {
            group: "lifetime",
            name: "cycle",
            stem: "cycle",
            package: false,
            files: &[("cycle.leak", LEAK_TEXT)],
        };
        let fewer = vec![("Hello.TNode".into(), 1), ("string".into(), 1)];
        assert_eq!(check(&case, &fewer).len(), 1);
        assert_eq!(check(&case, &[]).len(), 1);
    }

    // Without .leak a lifetime/ case must leave no block.
    #[test]
    fn missing_leak_file_requires_no_leaks() {
        let case = Case {
            group: "lifetime",
            name: "plain",
            stem: "plain",
            package: false,
            files: &[],
        };
        assert_eq!(check(&case, &[]), Vec::<String>::new());
        assert_eq!(check(&case, &leaks()).len(), 1);
    }

    // golden/ and diff/ cases must leave no block and may not carry a .leak file.
    #[test]
    fn other_groups_require_no_leaks() {
        for group in ["golden", "diff"] {
            let plain = Case {
                group,
                name: "plain",
                stem: "plain",
                package: false,
                files: &[],
            };
            assert_eq!(check(&plain, &[]), Vec::<String>::new(), "{group}");
            assert_eq!(check(&plain, &leaks()).len(), 1, "{group}");
            let with_file = Case {
                group,
                name: "cycle",
                stem: "cycle",
                package: false,
                files: &[("cycle.leak", LEAK_TEXT)],
            };
            assert_eq!(check(&with_file, &leaks()).len(), 2, "{group}");
        }
    }
}
