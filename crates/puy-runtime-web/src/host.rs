//! The `HostSet` of the browser (`docs/design/stdlib.md` 3.4.1, `docs/design/wasm.md` 4.4, 4.5;
//! `docs/spec/web.md` 4).
//!
//! The capabilities that reach JavaScript go through the glue's imports: `Console` (the glue
//! hands the output on line by line; the standard input is the one the glue passed when it
//! started), `Clock` (`Date.now()`, `performance.now()`, the time zone of `Intl`), `Random`
//! (`crypto.getRandomValues`), the language tags of `Os` (`navigator.languages`) and the writer of
//! the log (standard error). `Env` has the variables the glue passed (none by default; Q62).
//! The browser has no file system (`None` as `Unsupported`), and its `Os` gives the fixed values
//! of requirements §5.8. The glue's option `process` gives it a `Process` (the section `process`).
//! An embedder can hand it a file system ([`host_set_with_fs`], such as the one in memory of
//! [`crate::memory_fs`]); the glue's option `network` gives it a `Net` (the section `sockets`; `docs/spec/web.md` 6.2).

use std::cell::RefCell;
use std::sync::Arc;

use puy_host::{
    AbsentSet, Clock, Console, Env, Fs, HostError, HostErrorKind, HostFuture, HostSet, LocalZone,
    LogSink, Os, OsVersion, OutStream, Random, UserInfo, ready,
};

thread_local! {
    // What the glue passed when the run started, shared by every isolate of the page
    static STDIN: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static ENV: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Keeps the standard input and the environment variables the glue passed, for the
/// capabilities of every isolate of the run.
pub fn set_input(stdin: Vec<u8>, env: Vec<(String, String)>) {
    STDIN.set(stdin);
    ENV.set(env);
}

/// The `HostSet` of the browser runtime: its capabilities, and the isolates, which run in turns
/// on the thread of the root (`docs/spec/isolates.md` 16). It has no file system.
pub fn host_set() -> HostSet {
    HostSet {
        isolates: Some(puy_core::vm::LocalIsolates::new(Box::new(capabilities))),
        ..capabilities()
    }
}

/// [`host_set`] with the file system `make_fs` gives (`docs/spec/web.md` 6.1): the embedder's,
/// such as [`crate::memory_fs`]. Every isolate of the run gets its own from `make_fs`; to share
/// the files, it hands out handles on one tree (`move || Box::new(fs.clone())`).
pub fn host_set_with_fs(make_fs: impl Fn() -> Box<dyn Fs> + Send + Sync + 'static) -> HostSet {
    root_and_isolates(Arc::new(make_fs)).0
}

/// The maker of an isolate's file system that an embedder hands.
type MakeFs = Arc<dyn Fn() -> Box<dyn Fs> + Send + Sync>;

/// The `HostSet` of the root with the embedder's file system, and the maker of the capabilities
/// of its isolates.
fn root_and_isolates(
    make_fs: MakeFs,
) -> (
    HostSet,
    impl Fn() -> HostSet + Clone + Send + Sync + 'static,
) {
    let make_host = move || HostSet {
        fs: Some(make_fs()),
        ..capabilities()
    };
    let root = HostSet {
        isolates: Some(puy_core::vm::LocalIsolates::new(Box::new(
            make_host.clone(),
        ))),
        ..make_host()
    };
    (root, make_host)
}

/// The capabilities of [`host_set`], without the isolates. The sections of the features add
/// theirs (`docs/spec/web.md` 2).
fn capabilities() -> HostSet {
    let mut host = HostSet {
        console: Some(Box::new(JsConsole)),
        env: Some(Box::new(PassedEnv)),
        clock: Some(Box::new(JsClock)),
        random: Some(Box::new(JsRandom)),
        os: Some(Box::new(BrowserOs)),
        log: Some(Box::new(StderrLog)),
        #[cfg(all(
            target_arch = "wasm32",
            target_os = "unknown",
            feature = "counting-allocator"
        ))]
        memory: Some(Box::new(crate::alloc::WebMemory)),
        absent: AbsentSet::unsupported(),
        ..HostSet::empty()
    };
    crate::fetch::install(&mut host);
    crate::websocket::install(&mut host);
    crate::call::install(&mut host);
    crate::sqlite::install(&mut host);
    crate::serve::install(&mut host);
    crate::sockets::install(&mut host);
    crate::clock::install(&mut host);
    crate::stdin::install(&mut host);
    crate::signals::install(&mut host);
    crate::process::install(&mut host);
    crate::listeners::install(&mut host);
    crate::pipes::install(&mut host);
    crate::canvas::install(&mut host);
    host
}

/// Writes to the glue's standard output or standard error.
fn write(stream: OutStream, bytes: &[u8]) {
    let stream = match stream {
        OutStream::Stdout => 1,
        OutStream::Stderr => 2,
    };
    // SAFETY: the glue reads `len` bytes at the pointer during the call
    unsafe { crate::imports::puy_write(stream, bytes.as_ptr(), bytes.len()) }
}

/// Standard output and error to the glue; the standard input the glue passed, read as it is
/// asked for, then the end (`docs/design/wasm.md` 4.4).
pub struct JsConsole;

impl Console for JsConsole {
    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        write(stream, bytes);
        ready(Ok(()))
    }

    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        let bytes = STDIN.with_borrow_mut(|input| {
            let n = input.len().min(max);
            input.drain(..n).collect()
        });
        ready(Ok(bytes))
    }
}

/// The environment variables the glue passed.
pub struct PassedEnv;

impl Env for PassedEnv {
    fn get(&mut self, name: &str) -> Result<Option<String>, HostError> {
        Ok(ENV.with_borrow(|env| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())))
    }

    fn vars(&mut self) -> Result<Vec<(String, String)>, HostError> {
        Ok(ENV.with_borrow(Vec::clone))
    }
}

/// The records of the log, to standard error (the console of the browser).
pub struct StderrLog;

impl LogSink for StderrLog {
    fn write_record(&mut self, bytes: &[u8]) -> Result<(), HostError> {
        write(OutStream::Stderr, bytes);
        Ok(())
    }
}

/// The current time zone as `Intl` names it, and its zone in the bundled data: taken once.
struct Local {
    name: LocalZone,
    zone: Option<puy_stdlib_ext::tz::Zone>,
}

thread_local! {
    static LOCAL: std::cell::OnceCell<Local> = const { std::cell::OnceCell::new() };
}

fn with_local<R>(f: impl FnOnce(&Local) -> R) -> R {
    LOCAL.with(|l| {
        f(l.get_or_init(|| {
            let name = local_zone_named(&crate::imports::read_text(crate::imports::puy_time_zone));
            let zone = puy_stdlib_ext::tz::local_zone(&name);
            Local { name, zone }
        }))
    })
}

/// The offset in seconds east of UTC of the local zone at `unix_seconds`, as [`JsClock`] reads it
/// (UTC when the bundled data lacks the zone).
#[cfg_attr(
    not(all(target_arch = "wasm32", target_os = "unknown")),
    allow(dead_code)
)]
pub(crate) fn local_offset(unix_seconds: i64) -> i32 {
    with_local(|l| {
        l.zone
            .as_ref()
            .map_or(0, |z| z.local_type_at(unix_seconds).utc_offset)
    })
}

/// The zone of the name `Intl` gives (empty when it gives none).
fn local_zone_named(name: &str) -> LocalZone {
    if name.is_empty() {
        LocalZone::Unknown
    } else {
        LocalZone::Name(name.to_string())
    }
}

/// The clocks of JavaScript (`docs/design/wasm.md` 4.5): the wall clock in milliseconds, the
/// monotonic clock at the precision the browser gives; the offsets of the local time from the
/// bundled time zone data, in the zone `Intl` names (UTC when the data lacks it).
pub struct JsClock;

impl Clock for JsClock {
    fn wall_nanos(&mut self) -> Result<i64, HostError> {
        // SAFETY: an import without pointers
        Ok(millis_to_nanos(unsafe { crate::imports::puy_clock_wall() }))
    }

    fn monotonic_nanos(&mut self) -> Result<u64, HostError> {
        // SAFETY: an import without pointers
        Ok(millis_to_nanos(unsafe { crate::imports::puy_clock_monotonic() }).max(0) as u64)
    }

    fn local_offset(&mut self, utc_nanos: i64) -> Result<Option<i32>, HostError> {
        let secs = utc_nanos.div_euclid(1_000_000_000);
        Ok(with_local(|l| {
            l.zone.as_ref().map(|z| z.local_type_at(secs).utc_offset)
        }))
    }

    fn local_zone(&mut self) -> Result<LocalZone, HostError> {
        Ok(with_local(|l| l.name.clone()))
    }
}

/// Milliseconds of JavaScript (a `Number`, perhaps with a fraction) as whole nanoseconds.
fn millis_to_nanos(ms: f64) -> i64 {
    // `as` saturates, and a NaN is 0
    (ms * 1_000_000.0).round() as i64
}

/// `crypto.getRandomValues` (requirements §8.9): a failure is a `HostError`, which the VM turns
/// into the fatal error.
pub struct JsRandom;

impl Random for JsRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), HostError> {
        // SAFETY: the glue writes `len` bytes at the pointer during the call
        match unsafe { crate::imports::puy_random_fill(buf.as_mut_ptr(), buf.len()) } {
            0 => Ok(()),
            _ => Err(HostError::new(
                HostErrorKind::Other,
                "crypto.getRandomValues failed",
            )),
        }
    }
}

/// The OS information of the browser: no process and one processor unless the run may start
/// processes (`crate::process`), no home or temporary directory, `/` as the working directory,
/// which cannot be changed.
pub struct BrowserOs;

impl Os for BrowserOs {
    fn process_id(&mut self) -> Result<u32, HostError> {
        Ok(crate::process::own_pid())
    }

    fn cpu_count(&mut self) -> Result<u32, HostError> {
        Ok(crate::process::cpu_count())
    }

    fn self_command(&mut self) -> Result<Vec<String>, HostError> {
        Ok(crate::process::self_command())
    }

    fn temp_dir(&mut self) -> Result<String, HostError> {
        Ok(String::new())
    }

    fn home_dir(&mut self) -> Result<String, HostError> {
        Ok(String::new())
    }

    fn user_info(&mut self) -> Result<UserInfo, HostError> {
        Ok(UserInfo::default())
    }

    fn host_name(&mut self) -> Result<String, HostError> {
        Ok(String::new())
    }

    fn executable_path(&mut self, _resolve_links: bool) -> Result<String, HostError> {
        Ok(String::new())
    }

    fn current_dir(&mut self) -> Result<String, HostError> {
        Ok("/".to_string())
    }

    fn set_current_dir(&mut self, _path: &str) -> Result<(), HostError> {
        Err(HostError::unsupported(
            "changing the working directory is not available in the browser",
        ))
    }

    fn preferred_languages(&mut self) -> Result<Vec<String>, HostError> {
        let text = crate::imports::read_text(crate::imports::puy_languages);
        Ok(puy_host::distinct_language_tags(
            text.lines().map(str::to_string).collect(),
        ))
    }

    fn os_version(&mut self) -> Result<OsVersion, HostError> {
        Ok(OsVersion {
            platform: "browser".to_string(),
            arch: std::env::consts::ARCH.to_string(),
            name: "Browser".to_string(),
            major: 0,
            minor: 0,
            build: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Milliseconds of `Date.now()` and `performance.now()` become nanoseconds, the fraction of
    // a millisecond kept; a value out of range saturates rather than wrapping.
    #[test]
    fn milliseconds_become_nanoseconds() {
        for (idx, (ms, nanos)) in [
            (0.0, 0),
            (1.5, 1_500_000),
            (1_781_000_000_000.0, 1_781_000_000_000_000_000),
            (-2.0, -2_000_000),
            (f64::MAX, i64::MAX),
            (f64::NAN, 0),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(millis_to_nanos(ms), nanos, "{idx}");
        }
    }

    // `Intl` names the zone; without a name the zone is unknown (UTC).
    #[test]
    fn local_zone_of_the_name() {
        assert_eq!(
            local_zone_named("Asia/Tokyo"),
            LocalZone::Name("Asia/Tokyo".into())
        );
        assert_eq!(local_zone_named(""), LocalZone::Unknown);
    }
    use puy_host::{Absent, Capability, HostErrorKind};

    // The browser cannot resolve names through the native network capability.
    #[test]
    fn browser_network_is_unsupported() {
        assert_eq!(
            host_set().absent(Capability::Net),
            Some(Absent::Unsupported)
        );
    }

    /// The result of a `HostFuture` that completes at once.
    fn poll_now<T>(mut f: HostFuture<T>) -> Result<T, HostError> {
        use std::task::{Context, Poll, Waker};
        match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(r) => r,
            Poll::Pending => unreachable!("the memory file system completes at once"),
        }
    }

    // An embedder's file system is the root's and every isolate's: all of them see one tree.
    #[test]
    fn embedder_fs_is_shared_with_the_isolates() {
        let mem = crate::memory_fs();
        mem.write_file("/in.txt", b"seed").unwrap();
        let handle = mem.clone();
        let (mut root, make_host) = root_and_isolates(Arc::new(move || Box::new(handle.clone())));
        assert!(root.isolates.is_some());
        let mut child = make_host();
        for (idx, host) in [&mut root, &mut child].into_iter().enumerate() {
            let fs = host.fs().unwrap();
            let mut f = poll_now(fs.open("/in.txt", puy_host::OpenOptions::read())).unwrap();
            assert_eq!(poll_now(f.read(10)).unwrap(), b"seed", "{idx}");
            poll_now(fs.create_dir(&format!("/made{idx}"), false)).unwrap();
        }
        assert!(mem.is_dir("/made0") && mem.is_dir("/made1"));
    }

    // The browser has no file system, as a capability the target lacks; its `Os` gives the fixed
    // values and refuses to change the working directory.
    #[test]
    fn browser_has_no_fs_and_a_fixed_os() {
        let mut host = host_set();
        assert_eq!(host.absent(Capability::Fs), Some(Absent::Unsupported));
        assert_eq!(host.absent(Capability::Process), Some(Absent::Unsupported));
        assert_eq!(
            host.fs().err().map(|e| e.kind),
            Some(HostErrorKind::Unsupported)
        );
        assert_eq!(host.absent(Capability::Os), None);
        let os = host.os().unwrap();
        assert_eq!(os.process_id().unwrap(), 0);
        assert_eq!(os.cpu_count().unwrap(), 1);
        assert_eq!(os.temp_dir().unwrap(), "");
        assert_eq!(os.home_dir().unwrap(), "");
        assert_eq!(os.user_info().unwrap(), UserInfo::default());
        assert_eq!(os.host_name().unwrap(), "");
        assert_eq!(os.executable_path(false).unwrap(), "");
        assert_eq!(os.executable_path(true).unwrap(), "");
        assert_eq!(os.current_dir().unwrap(), "/");
        assert_eq!(
            os.set_current_dir("/tmp").unwrap_err().kind,
            HostErrorKind::Unsupported
        );
        let v = os.os_version().unwrap();
        assert_eq!((v.platform.as_str(), v.major), ("browser", 0));
    }
}
