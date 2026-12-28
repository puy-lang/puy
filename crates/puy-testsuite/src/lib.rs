//! Runner for the differential, golden, and lifetime tests (`docs/design/testing.md`).
//!
//! Cases are embedded at build time (`build.rs`). The comparison is done by this crate's integration test (`tests/cases.rs`),
//! which calls `puy-core`'s `compile` and `Isolate` directly (no process is spawned).

pub mod ext;
pub mod fuzz;
pub mod kept_formatted;
pub mod loopback;
pub mod memfs;
pub mod pipes;
pub mod slowfs;

/// One case (a set of files sharing the same stem).
#[derive(Debug)]
pub struct Case {
    /// `diff` / `golden` / `lifetime` / `examples` / `web` (the cases of the browser runtime, which
    /// only `check-web` runs; `docs/design/testing.md` 3.12)
    pub group: &'static str,
    pub name: &'static str,
    /// The stem of the source and expectation files: the case name, or for a package `main`
    /// (or the path of its one test unit, `src/Calc_test`).
    pub stem: &'static str,
    /// A directory with `puy.toml` (`docs/design/testing.md` 3.6): `files` are named by their
    /// path inside it, and the file compiled is `main.pas` (or the test unit).
    pub package: bool,
    /// (file name, contents)
    pub files: &'static [(&'static str, &'static [u8])],
}

/// One case of the formatter (`tests/fmt/`; `docs/design/testing.md` 3.2): `<name>.pas` and its
/// expectations.
#[derive(Debug)]
pub struct FmtCase {
    pub name: &'static str,
    /// The directory of the case under `tests/` (`fmt/program`).
    pub dir: &'static str,
    /// (file name, contents)
    pub files: &'static [(&'static str, &'static [u8])],
}

impl FmtCase {
    /// The file `<name>.<ext>`.
    pub fn file(&self, ext: &str) -> Option<&'static [u8]> {
        let want = format!("{}.{ext}", self.name);
        self.files.iter().find(|(n, _)| *n == want).map(|(_, b)| *b)
    }
}

include!(concat!(env!("OUT_DIR"), "/cases.rs"));

impl Case {
    pub fn file(&self, ext: &str) -> Option<&'static [u8]> {
        let want = format!("{}.{ext}", self.stem);
        self.files.iter().find(|(n, _)| *n == want).map(|(_, b)| *b)
    }

    pub fn source(&self) -> &'static [u8] {
        self.file("pas").expect("case has a .pas file")
    }

    /// The files the compiler can read besides the program: the `.inc` files (`<stem>.inc`,
    /// `<stem>.*.inc`), and for a package every file inside it except the expected results of
    /// `puy fix` (`*.fixed.pas`).
    pub fn includes(&self) -> Vec<(&'static str, &'static [u8])> {
        self.files
            .iter()
            .filter(|(n, _)| {
                if self.package {
                    !n.ends_with(".fixed.pas")
                } else {
                    n.ends_with(".inc")
                }
            })
            .copied()
            .collect()
    }
}

impl Case {
    /// The units of a package with an expected result of `puy fix`: (the unit's path, the
    /// expectation `<path without .pas>.fixed.pas`). The program's is `file("fixed.pas")`.
    pub fn fixed_units(&self) -> Vec<(String, &'static [u8])> {
        if !self.package {
            return Vec::new();
        }
        let main = format!("{}.fixed.pas", self.stem);
        self.files
            .iter()
            .filter(|(n, _)| *n != main)
            .filter_map(|(n, b)| {
                n.strip_suffix(".fixed.pas")
                    .map(|stem| (format!("{stem}.pas"), *b))
            })
            .collect()
    }
}

/// How a case is compiled (the same for every runner): the path of the program, the sources the
/// compiler can read, and the options with `extensions`.
pub fn compile_options(
    case: &Case,
    cfg: &CaseConfig,
    extensions: puy_core::ext::ExtensionSet,
) -> (
    String,
    puy_core::source::MemorySourceProvider,
    puy_core::driver::CompileOptions,
) {
    let path = format!("{}.pas", case.stem);
    let mut provider = puy_core::source::MemorySourceProvider::new();
    for (name, bytes) in case.includes() {
        provider = provider.with_file(name, bytes.to_vec());
    }
    let opts = puy_core::driver::CompileOptions {
        build: puy_core::directives::BuildConfig {
            release: cfg.release,
            test: false,
            defines: cfg.defines.clone(),
            ..Default::default()
        },
        extra_diagnostics: Vec::new(),
        script_name: Some(script_name(case.stem)),
        extra_files: Vec::new(),
        // The passed file is `main.pas` at the root, or a test unit under `src/`
        package: case.package.then(|| puy_core::driver::PackageRoot {
            levels: path.matches('/').count() as u32,
            file: Some(path.clone()),
            // The runner does not read `puy.toml`: E2509 is checked through `puy` (`tests/cli/`)
            unit_prefix: None,
            ..Default::default()
        }),
        extensions,
        variable_dump: cfg.variable_dump,
        ..Default::default()
    };
    (path, provider, opts)
}

/// The name a case's program is compiled with: the stem when it is an identifier, else `Script`.
fn script_name(name: &str) -> String {
    let b = name.as_bytes();
    let ident = !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && puy_core::syntax::SyntaxKind::reserved_word(&name.to_ascii_lowercase()).is_none();
    if ident {
        name.to_string()
    } else {
        "Script".to_string()
    }
}

pub fn find_case(name: &str) -> Option<&'static Case> {
    CASES.iter().find(|c| c.name == name)
}

pub fn find_fmt_case(name: &str) -> Option<&'static FmtCase> {
    FMT_CASES.iter().find(|c| c.name == name)
}

/// Case settings (`// puy-test: item, …` at the top of the `.pas`; 3.2).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CaseConfig {
    pub native_only: bool,
    /// `skip-web`: the case cannot run with the browser runtime (`check-web`;
    /// `docs/design/testing.md` 3.12). The other runners ignore it.
    pub skip_web: bool,
    pub release: bool,
    /// `variable-dump`: the reports of uncaught exceptions show the arguments and local variables
    /// (`CompileOptions::variable_dump` and `IsolateConfig::variable_dump`).
    pub variable_dump: bool,
    pub defines: Vec<String>,
    pub no_console: bool,
    pub no_env: bool,
    pub stack_limit: Option<usize>,
    pub memory_limit: Option<usize>,
    /// `stdout-buffering=line|full|none` (`IsolateConfig.stdout_buffering`; `full` if not given).
    pub stdout_buffering: Option<String>,
    /// `log-level=SPEC`: the levels of the log (`PUY_LOG_LEVEL`, the items separated by `;`
    /// rather than `,`, which separates the settings of the case; `info` if not given).
    pub log_level: Option<String>,
    /// `log-format=text|json`: the form of the records of the log (`PUY_LOG_FORMAT`; `text` if not
    /// given).
    pub log_format: Option<String>,
    /// `log-time=utc|none`: how the time of the records is written (`PUY_LOG_TIME`; `none` if not
    /// given). `local` is not taken: its offset is that of the machine.
    pub log_time: Option<String>,
    /// `long-host-operation=MILLISECONDS`: the time a call of the host may wait before the
    /// warning of a long operation (W0029; `IsolateConfig.long_host_operation`). Without it the
    /// warning is off: the runner moves the fixed clock to the time to warn at whenever the
    /// isolate waits.
    pub long_host_operation_ms: Option<u64>,
    /// `merge-stderr`: standard error goes into the same capture as standard output, in the
    /// order of the host writes (`.out` shows the interleaving, like `2>&1`).
    pub merge_stderr: bool,
    /// `test-ext`: the program is compiled and run with the test extensions ([`ext`];
    /// `docs/design/testing.md` 3.2). The `puy` command has none, so it does not run the case.
    pub test_ext: bool,
    /// `test-fs`: the `Fs` and `Os` of the `HostSet` are a file system in memory and a fixed OS
    /// ([`memfs`]); without it both are `None`.
    pub test_fs: bool,
    /// `test-fs=slow`: a write to a file waits while the isolate has another task, until the
    /// program creates a directory ([`slowfs`]).
    pub slow_fs: bool,
    /// `no-fs`: the case depends on `Fs` and `Os` being `None`, as the runner leaves them without
    /// `test-fs` (the `puy` command, which has them, does not run it).
    pub no_fs: bool,
    /// `no-process`: the case depends on `Process` being `None` (the CLI skips it).
    pub no_process: bool,
    /// `test-net` or `test-net=resolve`: the case depends on the runner's network (the CLI skips it).
    pub test_net: bool,
    /// `test-net=resolve`: the runner's Net only implements name resolution.
    pub resolve_only: bool,
    /// `test-net=native`: the runner's Net is the native one (real sockets on the loopback).
    pub native_net: bool,
    /// `tls`: runs on TLS targets with a test CA in the native verifier (the CLI skips it).
    pub tls: bool,
    /// `no-net`: the case depends on `Net` being `None` (the CLI skips it).
    pub no_net: bool,
    /// `test-pipes` or `test-pipes=windows`: named pipes and FIFOs of the runner's `Process`
    /// are in memory ([`pipes`]; the CLI skips the case).
    pub test_pipes: bool,
    /// Supply the native child fixture and its path to the case.
    pub test_child: bool,
    /// `test-pipes=windows`: the named pipes have the Windows namespace and there are no FIFOs.
    pub windows_pipes: bool,
    /// `os=NAME`: the kind of OS the fixed `Os` of `test-fs` reports (`linux` if not given).
    pub os: Option<String>,
    /// `absent=unsupported`: a missing capability is one the target does not have
    /// (`Absent::Unsupported`) rather than one not granted.
    pub absent_unsupported: bool,
    /// `clock=NANOS`: the `HostSet` has a clock stopped at `NANOS` nanoseconds since the UNIX
    /// epoch ([`FixedClock`]); without it the clock is `None`.
    pub clock: Option<i64>,
    /// `tz=NAME`: the fixed clock names the current time zone (`Clock::local_zone`) and takes
    /// its offsets from the bundled data, as a runtime does (`docs/design/apps.md` 4.4). A name
    /// the data lacks leaves the offsets to `tz-offset=` and `tz-change=`, as the OS's.
    pub tz: Option<String>,
    /// `tz-posix=RULE`: the fixed clock gives the current time zone as a POSIX TZ rule
    /// (`LocalZone::Posix`, as a runtime does for `TZ=JST-9`) and takes its offsets from the
    /// rule. The rule cannot hold a comma (the settings are separated by commas), so only the
    /// forms without a rule of the dates (`JST-9`, `EST5EDT`).
    pub tz_posix: Option<String>,
    /// `tz-offset=SECONDS`: the offset of the local time from UTC the fixed clock reports
    /// (east positive); without it the clock cannot tell (`None`, so UTC).
    pub tz_offset: Option<i32>,
    /// `tz-change=NANOS:SECONDS` (may be repeated): from the instant `NANOS` (nanoseconds since
    /// the UNIX epoch) on, the fixed clock reports the offset `SECONDS` instead, so that a case
    /// can cross a change of daylight saving time. Written in the order of time (an error
    /// otherwise); the latest change at or before an instant wins.
    pub tz_changes: Vec<(i64, i32)>,
    /// `mono=NANOS`: the first reading of the monotonic clock of the fixed clock (0 if not
    /// given).
    pub mono: u64,
    /// `mono-step=NANOS`: how far the monotonic clock of the fixed clock moves after each
    /// reading (0 if not given: it stays stopped), so that a case can see time pass.
    pub mono_step: u64,
    /// `no-clock`: the case depends on the clock being `None`, as the runner leaves it without
    /// `clock=` (the `puy` command, which has one, does not run it).
    pub no_clock: bool,
    /// `random=SEED`: the `HostSet` has a source of random numbers that gives the 8 bytes of
    /// `SEED` (little-endian) over and over ([`FixedRandom`]); without it the source is `None`.
    pub random: Option<i64>,
    /// `no-random`: the case depends on the source of random numbers being `None`, as the runner
    /// leaves it without `random=` (the `puy` command, which has one, does not run it).
    pub no_random: bool,
    /// `random-sequence=SEED` sets it with `random` (and the runner sets it for the examples;
    /// `docs/design/testing.md` 3.11): the source of random numbers then gives a sequence that
    /// does not repeat ([`SequenceRandom`] seeded with `random`) instead of [`FixedRandom`], so
    /// that two IDs or two nonces a case draws differ.
    pub random_sequence: bool,
    /// `random-seed=SEED`: the random seed of the root isolate (`IsolateConfig::random_seed`;
    /// `docs/spec/isolates.md` 15.3), as `PUY_RANDOM_SEED` fixes it; 0 if not given. The `puy`
    /// command runs the case with `PUY_RANDOM_SEED` set to it.
    pub random_seed: Option<i64>,
    /// `random-seed=none`: the root isolate has no random seed, which it then takes from its
    /// source of random numbers (the `puy` command, whose seed is not fixed then, does not run
    /// it).
    pub no_random_seed: bool,
}

/// `random=` and `random-sequence=` both name the source of random numbers: one of them, once.
fn check_random_unset(cfg: &CaseConfig) -> Result<(), String> {
    if cfg.random.is_some() {
        return Err(
            "the source of random numbers is named twice (random= / random-sequence=)".into(),
        );
    }
    Ok(())
}

/// Parses the settings. Unknown items are an `Err`.
pub fn parse_config(src: &[u8]) -> Result<CaseConfig, String> {
    let mut cfg = CaseConfig::default();
    let mut i = 0;
    if src.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }
    if src[i..].starts_with(b"#!") {
        while i < src.len() && !matches!(src[i], b'\n' | b'\r') {
            i += 1;
        }
        if src.get(i) == Some(&b'\r') {
            i += 1;
        }
        if src.get(i) == Some(&b'\n') {
            i += 1;
        }
    }
    let rest = &src[i..];
    let Some(line_end) = rest
        .iter()
        .position(|b| matches!(b, b'\n' | b'\r'))
        .or(Some(rest.len()))
    else {
        return Ok(cfg);
    };
    let line = String::from_utf8_lossy(&rest[..line_end]);
    let Some(items) = line.trim().strip_prefix("// puy-test:") else {
        return Ok(cfg);
    };
    for item in items.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        match item {
            "native-only" => cfg.native_only = true,
            "skip-web" => cfg.skip_web = true,
            "release" => cfg.release = true,
            "variable-dump" => cfg.variable_dump = true,
            "no-console" => cfg.no_console = true,
            "no-env" => cfg.no_env = true,
            "merge-stderr" => cfg.merge_stderr = true,
            "test-ext" => cfg.test_ext = true,
            "test-fs" => cfg.test_fs = true,
            "test-fs=slow" => {
                cfg.test_fs = true;
                cfg.slow_fs = true;
            }
            "no-fs" => cfg.no_fs = true,
            "no-process" => cfg.no_process = true,
            "test-net" => cfg.test_net = true,
            "test-net=resolve" => {
                cfg.test_net = true;
                cfg.resolve_only = true;
            }
            "test-net=native" => {
                cfg.test_net = true;
                cfg.native_net = true;
            }
            "tls" => cfg.tls = true,
            "no-net" => cfg.no_net = true,
            "test-child" => cfg.test_child = true,
            "test-pipes" => cfg.test_pipes = true,
            "test-pipes=windows" => {
                cfg.test_pipes = true;
                cfg.windows_pipes = true;
            }
            "no-clock" => cfg.no_clock = true,
            "no-random" => cfg.no_random = true,
            "absent=unsupported" => cfg.absent_unsupported = true,
            _ => {
                if let Some(name) = item.strip_prefix("define=") {
                    cfg.defines.push(name.to_string());
                } else if let Some(v) = item.strip_prefix("stack-limit=") {
                    cfg.stack_limit = Some(parse_size(v)?);
                } else if let Some(v) = item.strip_prefix("clock=") {
                    cfg.clock = Some(v.parse().map_err(|_| format!("invalid clock `{v}`"))?);
                } else if let Some(v) = item.strip_prefix("mono=") {
                    cfg.mono = v.parse().map_err(|_| format!("invalid mono `{v}`"))?;
                } else if let Some(v) = item.strip_prefix("mono-step=") {
                    cfg.mono_step = v.parse().map_err(|_| format!("invalid mono-step `{v}`"))?;
                } else if let Some(v) = item.strip_prefix("tz=") {
                    cfg.tz = Some(v.to_string());
                } else if let Some(v) = item.strip_prefix("tz-posix=") {
                    puy_stdlib_ext::tz::Zone::from_posix(v)
                        .map_err(|_| format!("invalid tz-posix `{v}`"))?;
                    cfg.tz_posix = Some(v.to_string());
                } else if let Some(v) = item.strip_prefix("tz-offset=") {
                    cfg.tz_offset =
                        Some(v.parse().map_err(|_| format!("invalid tz-offset `{v}`"))?);
                } else if let Some(v) = item.strip_prefix("tz-change=") {
                    let change = v
                        .split_once(':')
                        .and_then(|(at, off)| Some((at.parse().ok()?, off.parse().ok()?)))
                        .ok_or_else(|| format!("invalid tz-change `{v}`"))?;
                    // In the order of time, so that the offset at an instant is the latest
                    // change at or before it
                    if cfg.tz_changes.last().is_some_and(|(at, _)| *at >= change.0) {
                        return Err(format!("tz-change `{v}` is not after the one before it"));
                    }
                    cfg.tz_changes.push(change);
                } else if let Some(v) = item.strip_prefix("os=") {
                    cfg.os = Some(v.to_string());
                } else if item == "random-seed=none" {
                    cfg.no_random_seed = true;
                } else if let Some(v) = item.strip_prefix("random-seed=") {
                    cfg.random_seed = Some(
                        v.parse()
                            .map_err(|_| format!("invalid random-seed `{v}`"))?,
                    );
                } else if let Some(v) = item.strip_prefix("random-sequence=") {
                    check_random_unset(&cfg)?;
                    cfg.random = Some(
                        v.parse()
                            .map_err(|_| format!("invalid random-sequence `{v}`"))?,
                    );
                    cfg.random_sequence = true;
                } else if let Some(v) = item.strip_prefix("random=") {
                    check_random_unset(&cfg)?;
                    cfg.random = Some(v.parse().map_err(|_| format!("invalid random `{v}`"))?);
                } else if let Some(v) = item.strip_prefix("long-host-operation=") {
                    cfg.long_host_operation_ms = Some(
                        v.parse()
                            .map_err(|_| format!("invalid long-host-operation `{v}`"))?,
                    );
                } else if let Some(v) = item.strip_prefix("memory-limit=") {
                    cfg.memory_limit = Some(parse_size(v)?);
                } else if let Some(v) = item.strip_prefix("log-level=") {
                    let spec = v.replace(';', ",");
                    if puy_core::log::LogLevels::parse(&spec).is_none() {
                        return Err(format!("invalid log-level `{v}`"));
                    }
                    cfg.log_level = Some(spec);
                } else if let Some(v) = item.strip_prefix("log-format=") {
                    if puy_core::log::LogFormat::parse(v).is_none() {
                        return Err(format!("invalid log-format `{v}`"));
                    }
                    cfg.log_format = Some(v.to_string());
                } else if let Some(v) = item.strip_prefix("log-time=") {
                    if !matches!(v, "utc" | "none") {
                        return Err(format!("invalid log-time `{v}`"));
                    }
                    cfg.log_time = Some(v.to_string());
                } else if let Some(v) = item.strip_prefix("stdout-buffering=") {
                    if !matches!(v, "line" | "full" | "none") {
                        return Err(format!("invalid stdout-buffering `{v}`"));
                    }
                    cfg.stdout_buffering = Some(v.to_string());
                } else {
                    return Err(format!("unknown puy-test item `{item}`"));
                }
            }
        }
    }
    if cfg.tls && (!cfg.test_ext || !cfg.native_net || cfg.no_net) {
        return Err("tls needs test-ext and test-net=native".into());
    }
    // The settings of the fixed clock mean nothing without it: a slip of the case, not a choice
    let clock_settings = cfg.tz.is_some()
        || cfg.tz_posix.is_some()
        || cfg.tz_offset.is_some()
        || !cfg.tz_changes.is_empty()
        || cfg.mono != 0
        || cfg.mono_step != 0;
    if clock_settings && cfg.clock.is_none() {
        return Err("tz, tz-posix, tz-offset, tz-change, mono and mono-step need clock=".into());
    }
    if cfg.tz_posix.is_some() && cfg.tz.is_some() {
        return Err("tz= and tz-posix= name the current time zone twice".into());
    }
    // The offsets of a zone the data has are the zone's: tz-offset and tz-change would go unused
    let offsets = cfg.tz_offset.is_some() || !cfg.tz_changes.is_empty();
    if offsets && let Some(rule) = &cfg.tz_posix {
        return Err(format!(
            "tz-offset and tz-change are unused with tz-posix={rule}, which gives the offsets"
        ));
    }
    if offsets
        && let Some(name) = &cfg.tz
        && puy_stdlib_ext::tz::Zone::named(name).is_some()
    {
        return Err(format!(
            "tz-offset and tz-change are unused with tz={name}, which the bundled data has"
        ));
    }
    Ok(cfg)
}

/// A clock stopped at one instant (`clock=NANOS`, `tz=NAME`, `tz-offset=SECONDS`,
/// `tz-change=NANOS:SECONDS`, `mono=NANOS`, `mono-step=NANOS`; `docs/design/testing.md` 3.2):
/// every read of the wall clock gives the same time, and the monotonic clock moves by a fixed
/// step at each read, so that a case that prints the time is deterministic. The runner waits for the isolates' timers by moving it
/// on ([`FixedTime::reach`]), so that a case that sleeps on the real clock is quick. The isolates
/// a case starts share its time.
pub struct FixedClock {
    /// The wall clock and the monotonic clock, shared with the runner and the other isolates
    pub time: std::sync::Arc<FixedTime>,
    /// The name of the current time zone (`tz=`), or its POSIX TZ rule (`tz-posix=`)
    pub zone_name: Option<String>,
    /// Whether `zone_name` is a POSIX TZ rule (`LocalZone::Posix`) rather than a name
    pub zone_is_posix: bool,
    /// Its zone in the bundled data, which gives the offsets when there is one
    pub zone: Option<puy_stdlib_ext::tz::Zone>,
    /// The offset before the first change, without a zone (`None`: the clock cannot tell)
    pub offset: Option<i32>,
    /// The instants (UNIX nanoseconds) from which the offset is another
    pub changes: Vec<(i64, i32)>,
    /// How far the monotonic clock moves after each reading
    pub mono_step: u64,
}

/// The time of a [`FixedClock`].
pub struct FixedTime {
    /// The wall clock (UNIX nanoseconds)
    pub nanos: std::sync::atomic::AtomicI64,
    /// The next reading of the monotonic clock
    pub mono: std::sync::atomic::AtomicU64,
}

impl FixedTime {
    pub fn new(nanos: i64, mono: u64) -> std::sync::Arc<FixedTime> {
        std::sync::Arc::new(FixedTime {
            nanos: std::sync::atomic::AtomicI64::new(nanos),
            mono: std::sync::atomic::AtomicU64::new(mono),
        })
    }

    /// The next reading of the monotonic clock, without moving it.
    pub fn mono(&self) -> u64 {
        self.mono.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Waits for a timer at `at` (`Isolate::next_timer`) without waiting: both clocks move on
    /// until the monotonic one reads `at`, as if that time had passed.
    pub fn reach(&self, at: u64) {
        use std::sync::atomic::Ordering::SeqCst;
        let mut now = self.mono.load(SeqCst);
        while at > now {
            match self.mono.compare_exchange(now, at, SeqCst, SeqCst) {
                Ok(_) => {
                    self.nanos.fetch_add((at - now) as i64, SeqCst);
                    return;
                }
                Err(read) => now = read,
            }
        }
    }
}

impl puy_host::Clock for FixedClock {
    fn wall_nanos(&mut self) -> Result<i64, puy_host::HostError> {
        Ok(self.time.nanos.load(std::sync::atomic::Ordering::SeqCst))
    }

    fn monotonic_nanos(&mut self) -> Result<u64, puy_host::HostError> {
        Ok(self
            .time
            .mono
            .fetch_add(self.mono_step, std::sync::atomic::Ordering::SeqCst))
    }

    fn local_offset(&mut self, utc_nanos: i64) -> Result<Option<i32>, puy_host::HostError> {
        if let Some(zone) = &self.zone {
            let secs = utc_nanos.div_euclid(1_000_000_000);
            return Ok(Some(zone.local_type_at(secs).utc_offset));
        }
        Ok(self
            .changes
            .iter()
            .rev()
            .find(|(at, _)| *at <= utc_nanos)
            .map_or(self.offset, |(_, offset)| Some(*offset)))
    }

    fn local_zone(&mut self) -> Result<puy_host::LocalZone, puy_host::HostError> {
        Ok(match self.zone_name.clone() {
            None => puy_host::LocalZone::Unknown,
            Some(rule) if self.zone_is_posix => puy_host::LocalZone::Posix(rule),
            Some(name) => puy_host::LocalZone::Name(name),
        })
    }
}

/// The source of random numbers of a case: none without `random=`, [`FixedRandom`] with it, and
/// [`SequenceRandom`] from the same seed with `random-sequence=` and for the examples
/// (`CaseConfig::random_sequence`).
pub fn random_source(cfg: &CaseConfig) -> Option<Box<dyn puy_host::Random>> {
    let seed = cfg.random?;
    Some(if cfg.random_sequence {
        Box::new(SequenceRandom::new(seed))
    } else {
        Box::new(FixedRandom(seed))
    })
}

/// A source of random numbers that does not repeat but is the same on every run: SplitMix64
/// from a seed, each output written little-endian (`docs/design/testing.md` 3.11). The examples
/// get it, because they draw several values that must differ (session IDs, nonces of tickets).
pub struct SequenceRandom {
    state: u64,
    // The bytes of the last output not handed out yet
    pending: Vec<u8>,
}

impl SequenceRandom {
    pub fn new(seed: i64) -> Self {
        SequenceRandom {
            state: u64::from_le_bytes(seed.to_le_bytes()),
            pending: Vec::new(),
        }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl puy_host::Random for SequenceRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), puy_host::HostError> {
        for b in buf.iter_mut() {
            if self.pending.is_empty() {
                let next = self.next().to_le_bytes();
                self.pending.extend(next.iter().rev());
            }
            *b = self.pending.pop().expect("refilled above when empty");
        }
        Ok(())
    }
}

/// A source of random numbers that repeats one value (`random=SEED`; `docs/design/testing.md`
/// 3.2): `fill` writes the 8 bytes of the value, little-endian, over and over, so that a seed
/// taken from it is the value itself.
pub struct FixedRandom(pub i64);

impl puy_host::Random for FixedRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), puy_host::HostError> {
        let bytes = self.0.to_le_bytes();
        for (b, v) in buf.iter_mut().zip(bytes.iter().cycle()) {
            *b = *v;
        }
        Ok(())
    }
}

/// A size such as `64k` or `1m`.
pub fn parse_size(s: &str) -> Result<usize, String> {
    let (num, mul) = if let Some(n) = s.strip_suffix('k') {
        (n, 1024)
    } else if let Some(n) = s.strip_suffix('m') {
        (n, 1024 * 1024)
    } else {
        (s, 1)
    };
    num.parse::<usize>()
        .map(|n| n * mul)
        .map_err(|_| format!("invalid size `{s}`"))
}

/// The switches put before a `diff/` case when it is compiled by FPC or Delphi
/// (`docs/design/testing.md` 3.3): Puy's debug defaults, or all off for `release`.
pub fn diff_switches(cfg: &CaseConfig) -> &'static str {
    if cfg.release {
        "{$R-,Q-,C-}"
    } else {
        "{$R+,Q+,C+}"
    }
}

/// Normalizes the exit code of a `diff/` case built by FPC or Delphi to Puy's
/// (`docs/design/testing.md` 3.3): 217 (unhandled exception), and any other non-zero code with a
/// runtime error reported on standard error (one of `error_markers`), become 1.
pub fn normalize_exit_code(code: i32, stderr: &str, error_markers: &[&str]) -> i32 {
    let runtime_error = error_markers.iter().any(|m| stderr.contains(m));
    if code == 217 || (code != 0 && runtime_error) {
        1
    } else {
        code
    }
}

/// Replaces `pat` in `text` (ASCII case-insensitive) with `rep`.
pub fn replace_ascii_case_insensitive(text: &str, pat: &str, rep: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let pat_lower = pat.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(off) = lower[i..].find(&pat_lower) {
        out.push_str(&text[i..i + off]);
        out.push_str(rep);
        i += off + pat.len();
    }
    out.push_str(&text[i..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // The examples' source gives SplitMix64 from the seed, little-endian, across calls of any
    // size, so the values an example draws differ but are the same on every run.
    #[test]
    fn sequence_random_is_splitmix64() {
        use puy_host::Random;
        let mut r = SequenceRandom::new(12345);
        let mut first = [0u8; 3];
        let mut rest = [0u8; 13];
        r.fill(&mut first).unwrap();
        r.fill(&mut rest).unwrap();
        let all: Vec<u8> = first.iter().chain(rest.iter()).copied().collect();
        let hex: String = all.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "a011d1a958821122edf813f7e5dc6e34");
    }

    // `tz-change=` may be repeated in the order of time; a malformed one, or one not after the
    // one before it, is an error.
    #[test]
    fn tz_change_parsing() {
        let c = parse_config(
            b"// puy-test: clock=1, tz-offset=3600, tz-change=-5:7200, tz-change=10:0\n",
        )
        .unwrap();
        assert_eq!(c.tz_changes, [(-5, 7200), (10, 0)]);
        for bad in [
            "tz-change=10",
            "tz-change=x:1",
            "tz-change=1:y",
            "tz-change=10:7200, tz-change=-5:0",
            "tz-change=10:7200, tz-change=10:0",
        ] {
            let src = format!("// puy-test: {bad}\n");
            assert!(parse_config(src.as_bytes()).is_err(), "{bad}");
        }
    }

    // The settings of the fixed clock are an error without `clock=`, which they configure.
    #[test]
    fn clock_settings_need_a_clock() {
        let c = parse_config(b"// puy-test: clock=0, mono=5, mono-step=7\n").unwrap();
        assert_eq!((c.mono, c.mono_step), (5, 7));
        for bad in [
            "tz=Asia/Tokyo",
            "tz-offset=3600",
            "tz-change=1:0",
            "mono=5",
            "mono-step=7",
        ] {
            let src = format!("// puy-test: {bad}\n");
            assert!(parse_config(src.as_bytes()).is_err(), "{bad}");
        }
    }

    // `tz=` with a name the bundled data has takes its offsets from the data, so `tz-offset=` and
    // `tz-change=` beside it are a slip of the case; with a name the data lacks they are the
    // fallback.
    #[test]
    fn tz_offsets_only_with_unknown_zone() {
        let c = parse_config(b"// puy-test: clock=0, tz=Not/AZone, tz-offset=3600\n").unwrap();
        assert_eq!(
            (c.tz.as_deref(), c.tz_offset),
            (Some("Not/AZone"), Some(3600))
        );
        for bad in ["tz-offset=3600", "tz-change=1:0"] {
            let src = format!("// puy-test: clock=0, tz=Asia/Tokyo, {bad}\n");
            assert!(parse_config(src.as_bytes()).is_err(), "{bad}");
        }
    }

    // `tz-posix=` gives a POSIX TZ rule that parses, not beside `tz=` or the offsets of the
    // clock.
    #[test]
    fn tz_posix_settings() {
        let c = parse_config(b"// puy-test: clock=0, tz-posix=EST5EDT\n").unwrap();
        assert_eq!(c.tz_posix.as_deref(), Some("EST5EDT"));
        for bad in [
            "clock=0, tz-posix=5",
            "tz-posix=EST5EDT",
            "clock=0, tz-posix=EST5EDT, tz=Asia/Tokyo",
            "clock=0, tz-posix=EST5EDT, tz-offset=3600",
        ] {
            let src = format!("// puy-test: {bad}\n");
            assert!(parse_config(src.as_bytes()).is_err(), "{bad}");
        }
    }

    // `random-sequence=` gives the source that does not repeat from its seed; beside `random=`,
    // which names the other source, it is an error in either order.
    #[test]
    fn random_sequence_setting() {
        let c = parse_config(b"// puy-test: random-sequence=7\n").unwrap();
        assert_eq!((c.random, c.random_sequence), (Some(7), true));
        let c = parse_config(b"// puy-test: random=7\n").unwrap();
        assert_eq!((c.random, c.random_sequence), (Some(7), false));
        for bad in [
            "random-sequence=x",
            "random=1, random-sequence=2",
            "random-sequence=2, random=1",
            "random=1, random=2",
        ] {
            let src = format!("// puy-test: {bad}\n");
            assert!(parse_config(src.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn config_parsing() {
        let c = parse_config(b"// puy-test: native-only, release, define=FOO, stack-limit=64k\nx")
            .unwrap();
        assert!(c.native_only && c.release);
        assert_eq!(c.defines, ["FOO"]);
        assert_eq!(c.stack_limit, Some(65536));
        assert!(parse_config(b"// puy-test: bogus\n").is_err());
        assert!(
            parse_config(b"#!/usr/bin/env puy\n// puy-test: no-env\n")
                .unwrap()
                .no_env
        );
        assert_eq!(parse_config(b"program X;").unwrap(), CaseConfig::default());
    }

    #[test]
    fn stdio_config_items() {
        // `stdout-buffering=` takes the three fixed modes only; `merge-stderr` is a flag
        let c = parse_config(b"// puy-test: merge-stderr, stdout-buffering=line\n").unwrap();
        assert!(c.merge_stderr);
        assert_eq!(c.stdout_buffering.as_deref(), Some("line"));
        assert!(parse_config(b"// puy-test: stdout-buffering=auto\n").is_err());
    }

    #[test]
    fn log_config_items() {
        // `log-level=` separates its items by `;` (the case's settings are separated by `,`)
        let c =
            parse_config(b"// puy-test: log-level=warn;server=debug, log-format=json\n").unwrap();
        assert_eq!(c.log_level.as_deref(), Some("warn,server=debug"));
        assert_eq!(c.log_format.as_deref(), Some("json"));
        assert!(parse_config(b"// puy-test: log-level=loud\n").is_err());
        assert!(parse_config(b"// puy-test: log-format=xml\n").is_err());
        let c = parse_config(b"// puy-test: log-time=utc\n").unwrap();
        assert_eq!(c.log_time.as_deref(), Some("utc"));
        assert!(parse_config(b"// puy-test: log-time=local\n").is_err());
    }

    #[test]
    fn cases_embedded() {
        assert!(find_case("hello").is_some());
    }
}
