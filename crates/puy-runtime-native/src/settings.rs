//! The runtime settings (requirements §9.8): [`read_settings`] reads them all when the runtime
//! starts, checks them (a value that cannot be used is the message of F0006) and makes the table
//! of their names, effective values and sources that the isolates get
//! (`IsolateConfig::settings`; `docs/design/logging.md` 7.2).
//!
//! [`SETTINGS`] lists them once: the environment variables and the keys of `[runtime]`
//! (`docs/spec/packages.md` 2.2) are both made from it. Only [`VARIABLE_DUMP_VAR`],
//! [`PROFILE_VAR`], [`PROFILE_OUT_VAR`], [`PROFILE_WAITS_OUT_VAR`] and those of the trace
//! ([`TRACE_VAR`] and the others) are not in it: `[runtime]` does not take them.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::sync::Arc;
use std::time::Duration;

use puy_core::log::{
    LOG_LEVELS_EXPECTED, LogConfig, LogFormat, LogLevels, LogTime, RUNTIME_WARNINGS_EXPECTED,
    RuntimeWarnings, RuntimeWarningsError,
};
use puy_core::vm::{
    DEFAULT_TRACE_LIMIT, StdoutBuffering, TRACE_EVENTS_EXPECTED, TraceEvents, TraceOptions,
    split_trace_names,
};
use puy_host::{RuntimeSettings, SettingSource};

use crate::io_backend::{self, IO_BACKEND_VAR, IoBackendSetting};
use crate::log::LogOutput;
use crate::profile::{PROFILE_OUT_VAR, PROFILE_VAR, PROFILE_WAITS_OUT_VAR, ProfileOutput};
use crate::runtime_info::{
    RUNTIME_INFO_FILE_VAR, RUNTIME_INFO_VAR, RuntimeInfoOutput, RuntimeInfoWhen, open_to_overwrite,
    runtime_info_when_from,
};
use crate::trace::{
    TRACE_EVENTS_VAR, TRACE_FORMAT_VAR, TRACE_LIMIT_VAR, TRACE_OUT_VAR, TRACE_REFS_VAR,
    TRACE_VALUES_VAR, TRACE_VAR, TraceOutput,
};

/// The environment variable of the buffering of standard output (`docs/spec/semantics.md` 6.1).
pub const STDOUT_BUFFERING_VAR: &str = "PUY_STDOUT_BUFFERING";
/// The environment variable that fixes the random seed (`docs/spec/equality.md` 7.1).
pub const RANDOM_SEED_VAR: &str = "PUY_RANDOM_SEED";
/// The environment variable of the grace period of the end of the program
/// (`docs/design/process.md` 7.3).
pub const SHUTDOWN_GRACE_VAR: &str = "PUY_SHUTDOWN_GRACE";

/// The environment variables of the log (`docs/design/logging.md` 5.3).
pub const LOG_LEVEL_VAR: &str = "PUY_LOG_LEVEL";
pub const LOG_FORMAT_VAR: &str = "PUY_LOG_FORMAT";
pub const LOG_OUTPUT_VAR: &str = "PUY_LOG_OUTPUT";
pub const LOG_TIME_VAR: &str = "PUY_LOG_TIME";

/// The environment variables of the runtime warnings (`docs/spec/tasks.md` 10.0): the time of
/// the warning of a long operation (W0029), and the warnings turned off.
pub const LONG_HOST_OPERATION_VAR: &str = "PUY_LONG_HOST_OPERATION";
pub const RUNTIME_WARNINGS_VAR: &str = "PUY_RUNTIME_WARNINGS";

/// The environment variable that shows the arguments and local variables of the frames in the
/// report of an uncaught exception (`docs/spec/exceptions.md` 7.3). Not in [`SETTINGS`]: the
/// values may be secrets, so `[runtime]` cannot turn it on for everyone who runs the program.
pub const VARIABLE_DUMP_VAR: &str = "PUY_VARIABLE_DUMP";

/// The grace period without [`SHUTDOWN_GRACE_VAR`].
const DEFAULT_SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// The time of the warning of a long operation without [`LONG_HOST_OPERATION_VAR`].
const DEFAULT_LONG_HOST_OPERATION: Duration = Duration::from_secs(10);

/// The name of the setting of the environment variable `var` in the table: without `PUY_`, in
/// lower case, with `-` for `_` (`PUY_IO_THREADS` is `io-threads`; the form of the keys of
/// `[runtime]`).
pub fn setting_name(var: &str) -> String {
    var.strip_prefix("PUY_")
        .unwrap_or(var)
        .to_ascii_lowercase()
        .replace('_', "-")
}

/// The message of F0006 for a value of the setting `var` (`detail` says what is wrong with it).
/// [`setting_message_parts`] reads it back.
pub fn invalid_setting(var: &str, detail: impl std::fmt::Display) -> String {
    format!("invalid runtime setting `{var}`: {detail}")
}

/// The setting and the detail of a message of [`invalid_setting`].
pub fn setting_message_parts(message: &str) -> Option<(&str, &str)> {
    let rest = message.strip_prefix("invalid runtime setting `")?;
    rest.split_once("`: ")
}

/// The values of `[runtime]` (`docs/spec/packages.md` 2.2), by the names of the settings, written
/// as the environment variables take them.
pub type RuntimeConfig = BTreeMap<String, String>;

/// The runtime settings a module carries (section 8 of `.puyc`; `docs/spec/build.md` 1.4) as
/// [`RuntimeConfig`]: they stand where `[runtime]` stands (requirements §9.8). A name that is not
/// a setting, or a value that cannot be used, is the message of F0006 (`puy` checks both when it
/// builds, so only a module changed by hand has them).
pub fn config_of_module(settings: &[(String, String)]) -> Result<RuntimeConfig, String> {
    let mut config = RuntimeConfig::new();
    for (name, value) in settings {
        let shown = format!("runtime.{name}");
        let Some(spec) = setting_spec(name) else {
            return Err(invalid_setting(&shown, "not a runtime setting"));
        };
        if let Err(message) = spec.check(value) {
            let detail = setting_message_parts(&message).map_or(message.as_str(), |(_, d)| d);
            return Err(invalid_setting(&shown, detail));
        }
        config.insert(name.clone(), value.clone());
    }
    Ok(config)
}

/// The TOML values a key of `[runtime]` takes besides a string (`docs/spec/packages.md` 2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigValue {
    /// Only a string.
    Text,
    /// An integer too, written in decimal.
    Integer,
    /// A boolean too, written `1` or `0`.
    Flag,
}

/// One runtime setting: the environment variable it is read from (the key of `[runtime]` is its
/// [`setting_name`]), the TOML values `[runtime]` takes, and the check of a value that needs
/// nothing but the value (`None`: the value names a file or a directory, read when the runtime
/// starts).
#[derive(Debug)]
pub struct SettingSpec {
    pub var: &'static str,
    pub value: ConfigValue,
    check: Option<CheckValue>,
}

/// The check of a value of [`SettingSpec`]: the message of F0006 when it cannot be used.
type CheckValue = fn(&OsStr) -> Result<(), String>;

impl SettingSpec {
    /// The name of the setting (the key of `[runtime]`).
    pub fn name(&self) -> String {
        setting_name(self.var)
    }

    /// Checks `value` as far as it can be checked without the file system: the message of F0006
    /// when it cannot be used.
    pub fn check(&self, value: &str) -> Result<(), String> {
        self.check.map_or(Ok(()), |check| check(OsStr::new(value)))
    }
}

/// The runtime settings, in the order of their names. Those a target does not have (the threads,
/// TLS and the time zone data on WASM) are listed all the same, so that one `puy.toml` serves
/// every target; that target ignores them.
pub static SETTINGS: &[SettingSpec] = &[
    SettingSpec {
        var: IO_BACKEND_VAR,
        value: ConfigValue::Text,
        // Whether this OS has the backend is checked when the runtime starts (F0006)
        check: Some(|v| io_backend::parse_io_backend(v).map(drop)),
    },
    SettingSpec {
        var: "PUY_IO_THREADS",
        value: ConfigValue::Integer,
        check: Some(check_io_threads),
    },
    SettingSpec {
        var: LOG_FORMAT_VAR,
        value: ConfigValue::Text,
        check: Some(|v| log_format_from(v).map(drop)),
    },
    SettingSpec {
        var: LOG_LEVEL_VAR,
        value: ConfigValue::Text,
        check: Some(|v| log_levels_from(v).map(drop)),
    },
    SettingSpec {
        var: LOG_OUTPUT_VAR,
        value: ConfigValue::Text,
        check: None,
    },
    SettingSpec {
        var: LOG_TIME_VAR,
        value: ConfigValue::Text,
        check: Some(|v| log_time_from(v).map(drop)),
    },
    SettingSpec {
        var: LONG_HOST_OPERATION_VAR,
        value: ConfigValue::Integer,
        check: Some(|v| long_host_operation_from(Some(v)).map(drop)),
    },
    SettingSpec {
        var: "PUY_PARALLEL_THREADS",
        value: ConfigValue::Integer,
        check: Some(check_parallel_threads),
    },
    SettingSpec {
        var: RANDOM_SEED_VAR,
        value: ConfigValue::Integer,
        check: Some(|v| random_seed_from(Some(v)).map(drop)),
    },
    SettingSpec {
        var: crate::REAP_ORPHANS_VAR,
        value: ConfigValue::Flag,
        check: Some(|v| crate::reap_orphans_setting(Some(v)).map(drop)),
    },
    SettingSpec {
        var: RUNTIME_INFO_VAR,
        value: ConfigValue::Text,
        check: Some(|v| runtime_info_when_from(v).map(drop)),
    },
    SettingSpec {
        var: RUNTIME_INFO_FILE_VAR,
        value: ConfigValue::Text,
        check: None,
    },
    SettingSpec {
        var: RUNTIME_WARNINGS_VAR,
        value: ConfigValue::Text,
        check: Some(|v| runtime_warnings_from(v).map(drop)),
    },
    SettingSpec {
        var: SHUTDOWN_GRACE_VAR,
        value: ConfigValue::Integer,
        check: Some(|v| shutdown_grace_from(Some(v)).map(drop)),
    },
    SettingSpec {
        var: STDOUT_BUFFERING_VAR,
        value: ConfigValue::Text,
        check: Some(|v| stdout_buffering_from(v).map(drop)),
    },
    SettingSpec {
        var: "PUY_TLS_BLOCKLIST",
        value: ConfigValue::Text,
        check: None,
    },
    SettingSpec {
        var: "PUY_TLS_REQUIRE_OS_STORE",
        value: ConfigValue::Flag,
        check: Some(check_require_os_store),
    },
    SettingSpec {
        var: "PUY_TLS_TRUST_ADD",
        value: ConfigValue::Text,
        check: None,
    },
    SettingSpec {
        var: "PUY_TLS_TRUST_EXCLUDE",
        value: ConfigValue::Text,
        check: Some(check_trust_exclude),
    },
    SettingSpec {
        var: "PUY_TLS_TRUST_REPLACE",
        value: ConfigValue::Text,
        check: None,
    },
    SettingSpec {
        var: "PUY_TZDATA",
        value: ConfigValue::Text,
        check: None,
    },
];

/// The setting whose name (the key of `[runtime]`) is `name`.
pub fn setting_spec(name: &str) -> Option<&'static SettingSpec> {
    SETTINGS.iter().find(|s| s.name() == name)
}

fn check_io_threads(v: &OsStr) -> Result<(), String> {
    #[cfg(not(target_family = "wasm"))]
    crate::pool::io_threads_setting(Some(v))?;
    #[cfg(target_family = "wasm")]
    let _ = v;
    Ok(())
}

fn check_parallel_threads(v: &OsStr) -> Result<(), String> {
    #[cfg(not(target_family = "wasm"))]
    crate::parallel_threads_setting(Some(v))?;
    #[cfg(target_family = "wasm")]
    let _ = v;
    Ok(())
}

fn check_require_os_store(v: &OsStr) -> Result<(), String> {
    #[cfg(not(target_family = "wasm"))]
    crate::tls::require_os_store_from(v)?;
    #[cfg(target_family = "wasm")]
    let _ = v;
    Ok(())
}

fn check_trust_exclude(v: &OsStr) -> Result<(), String> {
    #[cfg(not(target_family = "wasm"))]
    crate::tls::excluded_from(v)?;
    #[cfg(target_family = "wasm")]
    let _ = v;
    Ok(())
}

/// Where [`read_settings`] reads the settings from: the environment variables over `[runtime]`
/// (requirements §9.8; the arguments come with [`SettingsFor`]).
struct Lookup<'a, F> {
    env: F,
    config: &'a RuntimeConfig,
}

impl<F: Fn(&str) -> Option<OsString>> Lookup<'_, F> {
    /// The value of the setting of the environment variable `var`, if it is given.
    fn get(&self, var: &str) -> Option<OsString> {
        (self.env)(var).or_else(|| self.config.get(&setting_name(var)).map(OsString::from))
    }

    /// Where the value [`Lookup::get`] gives comes from.
    fn source(&self, var: &str) -> SettingSource {
        if (self.env)(var).is_some() {
            SettingSource::Environment
        } else if self.config.contains_key(&setting_name(var)) {
            SettingSource::Config
        } else {
            SettingSource::Default
        }
    }

    /// The message of F0006 `message` as it names the setting: the environment variable, or
    /// `runtime.<name>` when the value came from `[runtime]`.
    fn named(&self, message: String) -> String {
        match setting_message_parts(&message) {
            Some((var, detail)) if self.source(var) == SettingSource::Config => {
                invalid_setting(&format!("runtime.{}", setting_name(var)), detail)
            }
            _ => message,
        }
    }
}

/// The value of `--stdout-buffering` or `PUY_STDOUT_BUFFERING`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferingSetting {
    Auto,
    Line,
    Full,
    None,
}

impl BufferingSetting {
    /// `auto` / `line` / `full` / `none` (the same for the argument and the variable).
    pub fn parse(v: &str) -> Option<BufferingSetting> {
        Some(match v {
            "auto" => BufferingSetting::Auto,
            "line" => BufferingSetting::Line,
            "full" => BufferingSetting::Full,
            "none" => BufferingSetting::None,
            _ => return None,
        })
    }
}

/// The name of a mode of buffering, as the setting takes it.
fn buffering_name(mode: StdoutBuffering) -> &'static str {
    match mode {
        StdoutBuffering::Line => "line",
        StdoutBuffering::Full => "full",
        StdoutBuffering::None => "none",
    }
}

/// The settings of the log the command gives (`--log-level`, `--log-format`, `--log-output`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogArgs {
    pub level: Option<LogLevels>,
    pub format: Option<LogFormat>,
    /// `stderr`, `stdout` or the path of a file.
    pub output: Option<String>,
    /// `--format json`: the records are JSON unless `--log-format` or `PUY_LOG_FORMAT` says
    /// otherwise.
    pub json_by_default: bool,
}

/// Whether the command reads the runtime information's settings (`PUY_RUNTIME_INFO`,
/// `PUY_RUNTIME_INFO_FILE`; `docs/spec/stdlib/Puy.Runtime/README.md` 5.6): only `puy run` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeInfoArg {
    /// Not read: no rows in the table, and nothing is written.
    Ignored,
    /// Read, with the value of `--runtime-info` if given.
    Read(Option<RuntimeInfoWhen>),
}

/// Whether the command shows the variables in the report of an uncaught exception
/// (`docs/spec/exceptions.md` 7.3): `puy run`, `puy test` and the executables of `puy build` can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableDumpArg {
    /// `PUY_VARIABLE_DUMP` is not read: no row in the table, and nothing is shown.
    Ignored,
    /// Read, unless `--variable-dump` is given (`true`).
    Read(bool),
}

/// The profile the command asks for (`docs/spec/profile.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileArgs {
    /// `--profile`.
    pub on: bool,
    /// `--profile-out`, the path of a file.
    pub out: Option<String>,
    /// `--profile-waits-out`, the path of a file.
    pub waits_out: Option<String>,
}

/// The trace the command asks for (`docs/spec/trace.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraceArgs {
    /// `--trace`, with or without names.
    pub on: bool,
    /// The names of every `--trace=NAME`.
    pub names: Vec<String>,
    /// `--trace-events`.
    pub events: Option<TraceEvents>,
    /// `--trace-limit`.
    pub limit: Option<u64>,
    /// `--trace-format`.
    pub format: Option<LogFormat>,
    /// `--trace-out`, the path of a file.
    pub out: Option<String>,
    /// `--trace-values`.
    pub values: bool,
    /// The names of every `--trace-refs`, which traces without `--trace` too.
    pub refs: Vec<String>,
    /// `--format json`: the records are JSON unless `--trace-format` or `PUY_TRACE_FORMAT` says
    /// otherwise.
    pub json_by_default: bool,
}

/// What the runtime is started for: the settings that come from the command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsFor {
    /// A program (`puy run`, `puy serve`).
    Program {
        /// `--stdout-buffering`, if given.
        stdout_buffering: Option<BufferingSetting>,
        /// `auto` writes line by line even when standard output is not a terminal (`puy serve`).
        line_by_default: bool,
        log: LogArgs,
        /// `puy run` reads the runtime information's settings; `puy serve` does not.
        runtime_info: RuntimeInfoArg,
        variable_dump: VariableDumpArg,
        /// `puy run` and the executables of `puy build` read `PUY_PROFILE`, `PUY_PROFILE_OUT` and
        /// `PUY_PROFILE_WAITS_OUT` below the arguments; with `None` (`puy serve`) nothing is
        /// read or measured.
        profile: Option<ProfileArgs>,
        /// The same for the trace, `PUY_TRACE` and the others.
        trace: Option<TraceArgs>,
    },
    /// The tests of `puy test` (`docs/spec/test.md`): standard output is captured whole, and the
    /// random seed is the run's (`--seed`, else from the random source), so
    /// `PUY_STDOUT_BUFFERING` and `PUY_RANDOM_SEED` are not read. The records of the log go to
    /// the standard error of each test, so `PUY_LOG_OUTPUT` is not read either.
    Tests {
        /// The seed of the run.
        seed: i64,
        /// It was given with `--seed`.
        from_argument: bool,
        /// The level and the form of the records (the output is not used).
        log: LogArgs,
        /// `puy test` reads it; `puy bench` does not.
        variable_dump: VariableDumpArg,
        /// The arguments only: the environment variables are not read, and have no row in the
        /// table.
        profile: ProfileArgs,
        /// The same for the trace.
        trace: TraceArgs,
    },
}

/// The runtime settings [`read_settings`] read.
#[derive(Debug)]
pub struct StartupSettings {
    /// The table the isolates get.
    pub table: Arc<RuntimeSettings>,
    /// The buffering of standard output, `auto` resolved.
    pub stdout_buffering: StdoutBuffering,
    /// The random seed fixed (`PUY_RANDOM_SEED`, or the seed of the run of `puy test`).
    pub random_seed: Option<u64>,
    pub shutdown_grace: Duration,
    /// The time of the warning of a long operation (`IsolateConfig::long_host_operation`; zero:
    /// never).
    pub long_host_operation: Duration,
    /// `PUY_REAP_ORPHANS=1` asked for the reaping of orphans (`docs/design/process.md` 5.4).
    pub reap_orphans: bool,
    /// The level, the form and the time of the records of the log, and the runtime warnings
    /// turned off (`IsolateConfig::log`).
    pub log: LogConfig,
    /// The report of an uncaught exception shows the variables of its frames
    /// (`IsolateConfig::variable_dump`), when the module was compiled for it
    /// (`CompileOptions::variable_dump`).
    pub variable_dump: bool,
    /// Where and when the runtime information is written (`None`: it is not).
    pub runtime_info: Option<RuntimeInfoOutput>,
    /// The run is profiled, and where the profile is written.
    pub profile: Option<ProfileOutput>,
    /// The run is traced, and how. Never together with `profile`.
    pub trace: Option<TraceOutput>,
    /// Where the records go (`None`: standard error, as for `puy test`, whose isolates write to
    /// their test's).
    log_output: Option<LogOutput>,
    #[cfg(not(target_family = "wasm"))]
    io_threads: Option<usize>,
    #[cfg(not(target_family = "wasm"))]
    parallel_threads: Option<usize>,
    io_backend: Option<IoBackendSetting>,
    #[cfg(not(target_family = "wasm"))]
    tls: Option<crate::tls::TlsSettings>,
    /// The directory of `PUY_TZDATA` (`docs/design/apps.md` 4.3).
    #[cfg(not(target_family = "wasm"))]
    tzdata: Option<std::path::PathBuf>,
    /// Where `Puy.Resources` reads the files when the module has none embedded (`puy run`
    /// reads them from the disk; `docs/spec/build.md` 5.3). Not a setting of the environment:
    /// the one who starts the run sets it.
    pub resources: Option<Arc<dyn puy_host::Resources>>,
}

impl StartupSettings {
    /// Whether the module is to be compiled with the information of its variables
    /// (`CompileOptions::variable_dump`), for the reports or for the trace.
    pub fn needs_variables(&self) -> bool {
        let traced = self.trace.as_ref();
        self.variable_dump || traced.is_some_and(|t| t.options.needs_variables())
    }

    /// Makes the settings of the process (the pools, the I/O backend, the TLS host, the time
    /// zone data) the ones read. The reaping of orphans is left to the caller, as starting it can fail (F0001).
    pub fn install(&mut self) {
        if let Some(output) = self.log_output.take() {
            crate::log::set_log_output(output);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            if let Some(n) = self.io_threads {
                crate::pool::set_io_threads(n);
            }
            if let Some(n) = self.parallel_threads {
                crate::set_parallel_threads(n);
            }
            if let Some(tls) = self.tls.take() {
                tls.install();
            }
            if let Some(dir) = self.tzdata.take() {
                crate::tzdata::install(dir);
            }
        }
        if let Some(setting) = self.io_backend {
            io_backend::set_io_backend(setting)
                .expect("the backend was checked when the setting was read");
        }
    }
}

/// The table being made: each setting is set once, with the source of its value.
struct Table(RuntimeSettings);

impl Table {
    /// The row of the setting of the environment variable `var`, from where `lookup` found it.
    fn env<F: Fn(&str) -> Option<OsString>>(
        &mut self,
        lookup: &Lookup<'_, F>,
        var: &str,
        value: impl Into<String>,
    ) {
        self.0.set(&setting_name(var), value, lookup.source(var));
    }
}

/// Reads the runtime settings through `var` (the environment variables) and `config` (`[runtime]`),
/// with those `run` gives (requirements §9.8: arguments over environment variables over
/// `[runtime]` over the defaults), and makes their table. `stdout_is_terminal` resolves `auto`. A
/// value that cannot be used is the message of F0006; it names the setting `runtime.<name>` when
/// the value came from `[runtime]`.
pub fn read_settings(
    var: impl Fn(&str) -> Option<OsString>,
    config: &RuntimeConfig,
    run: &SettingsFor,
    stdout_is_terminal: bool,
) -> Result<StartupSettings, String> {
    let lookup = Lookup { env: var, config };
    read_from(&lookup, run, stdout_is_terminal).map_err(|m| lookup.named(m))
}

fn read_from<F: Fn(&str) -> Option<OsString>>(
    lookup: &Lookup<'_, F>,
    run: &SettingsFor,
    stdout_is_terminal: bool,
) -> Result<StartupSettings, String> {
    let var = |name: &str| lookup.get(name);
    let mut table = Table(RuntimeSettings::new());
    // The threads (`docs/spec/tasks.md` 3, `docs/spec/isolates.md` 17.6)
    #[cfg(not(target_family = "wasm"))]
    let (io_threads, parallel_threads) = {
        let io = var(crate::pool::IO_THREADS_VAR);
        let io_threads = crate::pool::io_threads_setting(io.as_deref())?;
        table.env(
            lookup,
            crate::pool::IO_THREADS_VAR,
            io_threads
                .unwrap_or_else(crate::pool::default_io_threads)
                .to_string(),
        );
        let parallel = var(crate::PARALLEL_THREADS_VAR);
        let parallel_threads = crate::parallel_threads_setting(parallel.as_deref())?;
        table.env(
            lookup,
            crate::PARALLEL_THREADS_VAR,
            parallel_threads
                .unwrap_or_else(crate::default_parallel_threads)
                .to_string(),
        );
        (io_threads, parallel_threads)
    };
    // The I/O backend (`docs/spec/tasks.md` 3)
    let backend = var(IO_BACKEND_VAR);
    let io_backend = io_backend::io_backend_setting(backend.as_deref())?;
    let selected = io_backend::selected_backend(io_backend.unwrap_or_default())?;
    table.env(lookup, IO_BACKEND_VAR, io_backend::backend_name(selected));
    // TLS trust and blocklists (`docs/design/net.md` 12.5–12.7)
    #[cfg(not(target_family = "wasm"))]
    let tls = {
        let tls = crate::tls::TlsSettings::from_env(var)?;
        table.env(
            lookup,
            crate::tls::REQUIRE_OS_STORE_VAR,
            if tls.requires_os_store() { "1" } else { "0" },
        );
        for name in [
            crate::tls::BLOCKLIST_VAR,
            crate::tls::TRUST_ADD_VAR,
            crate::tls::TRUST_EXCLUDE_VAR,
            crate::tls::TRUST_REPLACE_VAR,
        ] {
            let value = var(name);
            table.env(
                lookup,
                name,
                value.map_or_else(String::new, |v| v.to_string_lossy().into_owned()),
            );
        }
        Some(tls)
    };
    // The time zone data (`docs/design/apps.md` 4.3)
    #[cfg(not(target_family = "wasm"))]
    let tzdata = {
        let value = var(crate::tzdata::TZDATA_VAR);
        let tzdata = crate::tzdata::tzdata_setting(value.as_deref())?;
        table.env(
            lookup,
            crate::tzdata::TZDATA_VAR,
            value.map_or_else(String::new, |v| v.to_string_lossy().into_owned()),
        );
        tzdata
    };
    // Orphans (`docs/design/process.md` 5.4)
    let reap = var(crate::REAP_ORPHANS_VAR);
    let reap_orphans = crate::reap_orphans_setting(reap.as_deref())? == Some(true);
    table.env(
        lookup,
        crate::REAP_ORPHANS_VAR,
        if reap_orphans { "1" } else { "0" },
    );
    // Standard output and the random seed: from the command for the tests
    let (stdout_buffering, random_seed) = match *run {
        SettingsFor::Program {
            stdout_buffering,
            line_by_default,
            ..
        } => {
            let env = var(STDOUT_BUFFERING_VAR);
            let (setting, source) = match (stdout_buffering, &env) {
                (Some(b), _) => (b, SettingSource::Argument),
                (None, Some(v)) => (
                    stdout_buffering_from(v)?,
                    lookup.source(STDOUT_BUFFERING_VAR),
                ),
                (None, None) => (BufferingSetting::Auto, SettingSource::Default),
            };
            let mode = match setting {
                BufferingSetting::Auto if line_by_default || stdout_is_terminal => {
                    StdoutBuffering::Line
                }
                BufferingSetting::Auto => StdoutBuffering::Full,
                BufferingSetting::Line => StdoutBuffering::Line,
                BufferingSetting::Full => StdoutBuffering::Full,
                BufferingSetting::None => StdoutBuffering::None,
            };
            table.0.set(
                &setting_name(STDOUT_BUFFERING_VAR),
                buffering_name(mode),
                source,
            );
            let seed = var(RANDOM_SEED_VAR);
            let random_seed = random_seed_from(seed.as_deref())?;
            table.env(
                lookup,
                RANDOM_SEED_VAR,
                random_seed.map_or_else(String::new, |r| (r as i64).to_string()),
            );
            (mode, random_seed)
        }
        SettingsFor::Tests {
            seed,
            from_argument,
            ..
        } => {
            let mode = StdoutBuffering::Full;
            table.0.set(
                &setting_name(STDOUT_BUFFERING_VAR),
                buffering_name(mode),
                SettingSource::Default,
            );
            let source = if from_argument {
                SettingSource::Argument
            } else {
                SettingSource::Default
            };
            table
                .0
                .set(&setting_name(RANDOM_SEED_VAR), seed.to_string(), source);
            (mode, Some(seed as u64))
        }
    };
    // The end of the program (`docs/design/process.md` 7.3)
    let grace = var(SHUTDOWN_GRACE_VAR);
    let shutdown_grace = shutdown_grace_from(grace.as_deref())?.unwrap_or(DEFAULT_SHUTDOWN_GRACE);
    table.env(
        lookup,
        SHUTDOWN_GRACE_VAR,
        puy_host::grace_millis(shutdown_grace).to_string(),
    );
    // The runtime warnings (`docs/spec/tasks.md` 10.0)
    let long = var(LONG_HOST_OPERATION_VAR);
    let long_host_operation =
        long_host_operation_from(long.as_deref())?.unwrap_or(DEFAULT_LONG_HOST_OPERATION);
    table.env(
        lookup,
        LONG_HOST_OPERATION_VAR,
        long_host_operation.as_millis().to_string(),
    );
    let warnings = match var(RUNTIME_WARNINGS_VAR) {
        Some(v) => runtime_warnings_from(&v)?,
        None => RuntimeWarnings::default(),
    };
    table.env(lookup, RUNTIME_WARNINGS_VAR, warnings.to_string());
    let variable_dump = read_variable_dump(lookup, run, &mut table)?;
    // The log, last: it opens its file
    let (mut log, log_output) = read_log_settings(lookup, run, &mut table)?;
    log.warnings = warnings;
    // The runtime information, after the log: it opens its file too
    let runtime_info = match *run {
        SettingsFor::Program {
            runtime_info: RuntimeInfoArg::Read(argument),
            ..
        } => read_runtime_info_settings(lookup, argument, &mut table)?,
        _ => None,
    };
    let profile = read_profile_settings(lookup, run, &mut table)?;
    let trace = read_trace_settings(lookup, run, profile.is_some(), &mut table)?;
    Ok(StartupSettings {
        table: Arc::new(table.0),
        stdout_buffering,
        random_seed,
        shutdown_grace,
        long_host_operation,
        reap_orphans,
        log,
        variable_dump,
        runtime_info,
        profile,
        trace,
        log_output,
        #[cfg(not(target_family = "wasm"))]
        io_threads,
        #[cfg(not(target_family = "wasm"))]
        parallel_threads,
        io_backend,
        #[cfg(not(target_family = "wasm"))]
        tls,
        #[cfg(not(target_family = "wasm"))]
        tzdata,
        resources: None,
    })
}

/// Whether the reports show the variables (`docs/spec/exceptions.md` 7.3): the argument over
/// `PUY_VARIABLE_DUMP`; `[runtime]` is not looked at.
fn read_variable_dump<F: Fn(&str) -> Option<OsString>>(
    lookup: &Lookup<'_, F>,
    run: &SettingsFor,
    table: &mut Table,
) -> Result<bool, String> {
    let (SettingsFor::Program { variable_dump, .. } | SettingsFor::Tests { variable_dump, .. }) =
        run;
    let VariableDumpArg::Read(argument) = *variable_dump else {
        return Ok(false);
    };
    let (on, source) = if argument {
        (true, SettingSource::Argument)
    } else {
        match flag_from(
            VARIABLE_DUMP_VAR,
            (lookup.env)(VARIABLE_DUMP_VAR).as_deref(),
        )? {
            Some(on) => (on, SettingSource::Environment),
            None => (false, SettingSource::Default),
        }
    };
    table.0.set(
        &setting_name(VARIABLE_DUMP_VAR),
        if on { "1" } else { "0" },
        source,
    );
    Ok(on)
}

/// Whether the run is profiled (`docs/spec/profile.md`): the arguments over `PUY_PROFILE`,
/// `PUY_PROFILE_OUT` and `PUY_PROFILE_WAITS_OUT`; `[runtime]` is not looked at. The files are opened
/// only when the run is profiled (one that cannot be opened, or one file for both, is F0006).
fn read_profile_settings<F: Fn(&str) -> Option<OsString>>(
    lookup: &Lookup<'_, F>,
    run: &SettingsFor,
    table: &mut Table,
) -> Result<Option<ProfileOutput>, String> {
    let (args, env) = match run {
        SettingsFor::Program { profile: None, .. } => return Ok(None),
        SettingsFor::Program {
            profile: Some(args),
            ..
        } => (args, true),
        SettingsFor::Tests { profile, .. } => (profile, false),
    };
    let var = |name: &str| (lookup.env)(name).filter(|_| env);
    let (on, on_source) = if args.on {
        (true, SettingSource::Argument)
    } else {
        match flag_from(PROFILE_VAR, var(PROFILE_VAR).as_deref())? {
            Some(on) => (on, SettingSource::Environment),
            None => (false, SettingSource::Default),
        }
    };
    // The path of a file, and the option or the variable it came from
    let file_of = |argument: &Option<String>, option, variable| match (argument, var(variable)) {
        (Some(path), _) => (Some(OsString::from(path)), option, SettingSource::Argument),
        (None, Some(path)) => (Some(path), variable, SettingSource::Environment),
        (None, None) => (None, variable, SettingSource::Default),
    };
    let out = file_of(&args.out, "--profile-out", PROFILE_OUT_VAR);
    let waits = file_of(
        &args.waits_out,
        "--profile-waits-out",
        PROFILE_WAITS_OUT_VAR,
    );
    let shown = |path: &OsString| path.to_string_lossy().into_owned();
    if env {
        table.0.set(
            &setting_name(PROFILE_VAR),
            if on { "1" } else { "0" },
            on_source,
        );
        for (variable, (path, _, source)) in
            [(PROFILE_OUT_VAR, &out), (PROFILE_WAITS_OUT_VAR, &waits)]
        {
            table.0.set(
                &setting_name(variable),
                path.as_ref().map(shown).unwrap_or_default(),
                *source,
            );
        }
    }
    if !on {
        return Ok(None);
    }
    let open = |(path, name, _): &(Option<OsString>, &str, _)| match path {
        Some(path) => {
            let file = open_to_overwrite(path).map_err(|e| invalid_setting(name, e))?;
            Ok::<_, String>(Some((shown(path), file)))
        }
        None => Ok(None),
    };
    let output = ProfileOutput {
        paths: open(&out)?,
        waits: open(&waits)?,
    };
    // Each would be written over the other (but not in a device)
    if let (Some((_, file)), Some((path, _))) = (&output.paths, &output.waits)
        && let (Some(a), Some(b)) = (&out.0, &waits.0)
        && let (Ok(a), Ok(b)) = (std::fs::canonicalize(a), std::fs::canonicalize(b))
        && a == b
        && file.metadata().is_ok_and(|m| m.is_file())
    {
        let why = format!("`{path}` is the file of `{}` too", out.1);
        return Err(invalid_setting(waits.1, why));
    }
    Ok(Some(output))
}

/// Whether the run is traced, and how (`docs/spec/trace.md` 1): the arguments over `PUY_TRACE`,
/// `PUY_TRACE_REFS` and the others; `[runtime]` is not looked at. The others are checked, and the
/// file is opened, only when the run is traced (the events and the values only by `--trace` or
/// `PUY_TRACE`).
fn read_trace_settings<F: Fn(&str) -> Option<OsString>>(
    lookup: &Lookup<'_, F>,
    run: &SettingsFor,
    profiled: bool,
    table: &mut Table,
) -> Result<Option<TraceOutput>, String> {
    let (args, env) = match run {
        SettingsFor::Program { trace: None, .. } => return Ok(None),
        SettingsFor::Program {
            trace: Some(args), ..
        } => (args, true),
        SettingsFor::Tests { trace, .. } => (trace, false),
    };
    let var = |name: &str| (lookup.env)(name).filter(|_| env);
    // The names, when the run is traced
    let (names, name, source) = match var(TRACE_VAR) {
        _ if args.on => (Some(args.names.clone()), "--trace", SettingSource::Argument),
        Some(v) => (trace_names_from(&v)?, TRACE_VAR, SettingSource::Environment),
        None => (None, TRACE_VAR, SettingSource::Default),
    };
    let (refs, refs_name, refs_source) = match var(TRACE_REFS_VAR) {
        _ if !args.refs.is_empty() => (args.refs.clone(), "--trace-refs", SettingSource::Argument),
        Some(v) => (
            trace_refs_from(&v)?,
            TRACE_REFS_VAR,
            SettingSource::Environment,
        ),
        None => (Vec::new(), TRACE_REFS_VAR, SettingSource::Default),
    };
    let calls = names.is_some();
    let on = calls || !refs.is_empty();
    let shown_names = match &names {
        None => "0".to_string(),
        Some(names) if names.is_empty() => "1".to_string(),
        Some(names) => names.join(","),
    };
    // A setting: the argument if there is one, the variable (which counts only when the run is
    // traced), or the default
    fn setting<T>(
        argument: Option<T>,
        value: Option<OsString>,
        read: impl Fn(&OsStr) -> Result<T, String>,
        default: T,
    ) -> Result<(T, SettingSource), String> {
        Ok(match (argument, value) {
            (Some(v), _) => (v, SettingSource::Argument),
            (None, Some(v)) => (read(&v)?, SettingSource::Environment),
            (None, None) => (default, SettingSource::Default),
        })
    }
    let used = |name: &str| var(name).filter(|_| on);
    let (events, events_source) = setting(
        args.events,
        used(TRACE_EVENTS_VAR).filter(|_| calls),
        trace_events_from,
        TraceEvents::default(),
    )?;
    let (limit, limit_source) = setting(
        args.limit,
        used(TRACE_LIMIT_VAR),
        trace_limit_from,
        DEFAULT_TRACE_LIMIT,
    )?;
    let by_default = args.json_by_default.then_some(LogFormat::Json);
    let format_argument = match used(TRACE_FORMAT_VAR) {
        Some(_) => args.format,
        None => args.format.or(by_default),
    };
    let (format, format_source) = setting(
        format_argument,
        used(TRACE_FORMAT_VAR),
        trace_format_from,
        LogFormat::Text,
    )?;
    let (out, out_name, out_source) = match (&args.out, used(TRACE_OUT_VAR)) {
        (Some(path), _) => (
            Some(OsString::from(path)),
            "--trace-out",
            SettingSource::Argument,
        ),
        (None, Some(path)) => (Some(path), TRACE_OUT_VAR, SettingSource::Environment),
        (None, None) => (None, TRACE_OUT_VAR, SettingSource::Default),
    };
    let (values, values_source) = setting(
        args.values.then_some(true),
        used(TRACE_VALUES_VAR).filter(|_| calls),
        |v| Ok(flag_from(TRACE_VALUES_VAR, Some(v))?.unwrap_or_default()),
        false,
    )?;
    let out_path = out.as_ref().map(|p| p.to_string_lossy().into_owned());
    if env {
        for (variable, value, source) in [
            (TRACE_VAR, shown_names, source),
            (TRACE_EVENTS_VAR, events.to_string(), events_source),
            (TRACE_FORMAT_VAR, format.name().to_string(), format_source),
            (TRACE_LIMIT_VAR, limit.to_string(), limit_source),
            (
                TRACE_OUT_VAR,
                out_path.clone().unwrap_or_default(),
                out_source,
            ),
            (
                TRACE_VALUES_VAR,
                u8::from(values).to_string(),
                values_source,
            ),
            (TRACE_REFS_VAR, refs.join(","), refs_source),
        ] {
            table.0.set(&setting_name(variable), value, source);
        }
    }
    if !on {
        return Ok(None);
    }
    if profiled {
        // Each would slow down what the other measures
        return Err(invalid_setting(
            if calls { name } else { refs_name },
            "cannot be combined with the profile (`--profile`, `PUY_PROFILE`)",
        ));
    }
    let file = match (out, out_path) {
        (Some(path), Some(shown)) => {
            let file = open_to_overwrite(&path).map_err(|e| invalid_setting(out_name, e))?;
            Some(Arc::new((shown, file)))
        }
        _ => None,
    };
    Ok(Some(TraceOutput {
        options: TraceOptions {
            events: if calls { events } else { TraceEvents::NONE },
            names: names.unwrap_or_default(),
            limit,
            json: format == LogFormat::Json,
            values,
            refs,
        },
        file,
    }))
}

/// The names to trace from the value of `PUY_TRACE`: none of them for `1`; `None` for `0`.
fn trace_names_from(v: &OsStr) -> Result<Option<Vec<String>>, String> {
    match text_of(v) {
        Some("0") => Ok(None),
        Some("1") => Ok(Some(Vec::new())),
        text => text.and_then(split_trace_names).map(Some).ok_or_else(|| {
            invalid(
                TRACE_VAR,
                "expected `0`, `1` or the names of units and functions, separated by commas",
                v,
            )
        }),
    }
}

/// The classes whose reference counts are written from the value of `PUY_TRACE_REFS`.
fn trace_refs_from(v: &OsStr) -> Result<Vec<String>, String> {
    text_of(v).and_then(split_trace_names).ok_or_else(|| {
        invalid(
            TRACE_REFS_VAR,
            "expected the names of classes, separated by commas",
            v,
        )
    })
}

/// The kinds of the records of the trace from the value of `PUY_TRACE_EVENTS`.
fn trace_events_from(v: &OsStr) -> Result<TraceEvents, String> {
    text_of(v)
        .and_then(TraceEvents::parse)
        .ok_or_else(|| invalid(TRACE_EVENTS_VAR, TRACE_EVENTS_EXPECTED, v))
}

/// The limit of the trace from the value of `PUY_TRACE_LIMIT`.
fn trace_limit_from(v: &OsStr) -> Result<u64, String> {
    text_of(v)
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| invalid(TRACE_LIMIT_VAR, TRACE_LIMIT_EXPECTED, v))
}

/// What `--trace-limit` and `PUY_TRACE_LIMIT` take.
pub const TRACE_LIMIT_EXPECTED: &str = "expected a number of records, or 0 for no limit";

/// The form of the trace from the value of `PUY_TRACE_FORMAT`.
fn trace_format_from(v: &OsStr) -> Result<LogFormat, String> {
    text_of(v)
        .and_then(LogFormat::parse)
        .ok_or_else(|| invalid(TRACE_FORMAT_VAR, "expected `text` or `json`", v))
}

/// The settings of the log (`docs/design/logging.md` 5.3): the arguments over the environment
/// variables over `[runtime]` over the defaults (`info`, `text` or `json` after `--format json`,
/// `stderr`, `utc`), with their rows in the table. The output is opened here (a file that cannot
/// be opened is F0006); `None` for the tests, which do not read it.
fn read_log_settings<F: Fn(&str) -> Option<OsString>>(
    lookup: &Lookup<'_, F>,
    run: &SettingsFor,
    table: &mut Table,
) -> Result<(LogConfig, Option<LogOutput>), String> {
    let (args, program) = match run {
        SettingsFor::Program { log, .. } => (log, true),
        SettingsFor::Tests { log, .. } => (log, false),
    };
    let level_var = lookup.get(LOG_LEVEL_VAR);
    let (levels, source) = match (&args.level, &level_var) {
        (Some(l), _) => (l.clone(), SettingSource::Argument),
        (None, Some(v)) => (log_levels_from(v)?, lookup.source(LOG_LEVEL_VAR)),
        (None, None) => (LogLevels::default(), SettingSource::Default),
    };
    table
        .0
        .set(&setting_name(LOG_LEVEL_VAR), levels.to_string(), source);
    let format_var = lookup.get(LOG_FORMAT_VAR);
    let (format, source) = match (args.format, &format_var) {
        (Some(f), _) => (f, SettingSource::Argument),
        (None, Some(v)) => (log_format_from(v)?, lookup.source(LOG_FORMAT_VAR)),
        (None, None) if args.json_by_default => (LogFormat::Json, SettingSource::Argument),
        (None, None) => (LogFormat::Text, SettingSource::Default),
    };
    table
        .0
        .set(&setting_name(LOG_FORMAT_VAR), format.name(), source);
    let time = match &lookup.get(LOG_TIME_VAR) {
        Some(v) => log_time_from(v)?,
        None => LogTime::Utc,
    };
    table.env(lookup, LOG_TIME_VAR, time.name());
    let output = if program {
        let output_var = lookup.get(LOG_OUTPUT_VAR);
        let (value, name, source) = match (&args.output, &output_var) {
            (Some(o), _) => (o.clone(), "--log-output", SettingSource::Argument),
            (None, Some(v)) => (
                v.to_string_lossy().into_owned(),
                LOG_OUTPUT_VAR,
                lookup.source(LOG_OUTPUT_VAR),
            ),
            (None, None) => ("stderr".to_string(), LOG_OUTPUT_VAR, SettingSource::Default),
        };
        let output = LogOutput::open(&value).map_err(|e| invalid_setting(name, e))?;
        table.0.set(&setting_name(LOG_OUTPUT_VAR), value, source);
        Some(output)
    } else {
        table.0.set(
            &setting_name(LOG_OUTPUT_VAR),
            "stderr",
            SettingSource::Default,
        );
        None
    };
    let config = LogConfig {
        levels,
        format,
        time,
        ..LogConfig::default()
    };
    Ok((config, output))
}

/// The levels of the log from the value of `PUY_LOG_LEVEL`.
fn log_levels_from(v: &OsStr) -> Result<LogLevels, String> {
    text_of(v)
        .and_then(LogLevels::parse)
        .ok_or_else(|| invalid(LOG_LEVEL_VAR, LOG_LEVELS_EXPECTED, v))
}

/// The form of the records from the value of `PUY_LOG_FORMAT`.
fn log_format_from(v: &OsStr) -> Result<LogFormat, String> {
    text_of(v)
        .and_then(LogFormat::parse)
        .ok_or_else(|| invalid(LOG_FORMAT_VAR, "expected `text` or `json`", v))
}

/// The time of the records from the value of `PUY_LOG_TIME`.
fn log_time_from(v: &OsStr) -> Result<LogTime, String> {
    text_of(v)
        .and_then(LogTime::parse)
        .ok_or_else(|| invalid(LOG_TIME_VAR, "expected `utc`, `local` or `none`", v))
}

/// The settings of the runtime information (`docs/spec/stdlib/Puy.Runtime/README.md` 5.6): the
/// argument over `PUY_RUNTIME_INFO` over `[runtime]`, and the file of `PUY_RUNTIME_INFO_FILE`,
/// opened to overwrite only when the information is asked for (a file that cannot be opened is
/// F0006).
fn read_runtime_info_settings<F: Fn(&str) -> Option<OsString>>(
    lookup: &Lookup<'_, F>,
    argument: Option<RuntimeInfoWhen>,
    table: &mut Table,
) -> Result<Option<RuntimeInfoOutput>, String> {
    let when_var = lookup.get(RUNTIME_INFO_VAR);
    let (when, source) = match (argument, &when_var) {
        (Some(w), _) => (Some(w), SettingSource::Argument),
        (None, Some(v)) => (
            Some(runtime_info_when_from(v)?),
            lookup.source(RUNTIME_INFO_VAR),
        ),
        (None, None) => (None, SettingSource::Default),
    };
    table.0.set(
        &setting_name(RUNTIME_INFO_VAR),
        when.map_or("", RuntimeInfoWhen::name),
        source,
    );
    let file = lookup.get(RUNTIME_INFO_FILE_VAR);
    table.env(
        lookup,
        RUNTIME_INFO_FILE_VAR,
        file.as_deref()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned()),
    );
    let Some(when) = when else {
        return Ok(None);
    };
    RuntimeInfoOutput::open(when, file.as_deref())
        .map(Some)
        .map_err(|e| invalid_setting(RUNTIME_INFO_FILE_VAR, e))
}

/// The value of an environment variable as text (`None`: not valid Unicode).
fn text_of(v: &OsStr) -> Option<&str> {
    v.to_str()
}

/// The message of F0006 for the value `found` of `var`.
fn invalid(var: &str, expected: &str, found: &OsStr) -> String {
    invalid_setting(
        var,
        format!("{expected}, found `{}`", found.to_string_lossy()),
    )
}

/// The value of a setting that is on or off: `1` on, `0` off; `None` without the variable.
pub(crate) fn flag_from(var: &str, value: Option<&OsStr>) -> Result<Option<bool>, String> {
    match value.map(|v| (v, v.to_str())) {
        None => Ok(None),
        Some((_, Some("1"))) => Ok(Some(true)),
        Some((_, Some("0"))) => Ok(Some(false)),
        Some((v, _)) => Err(invalid(var, "expected `0` or `1`", v)),
    }
}

/// The buffering from the value of `PUY_STDOUT_BUFFERING`.
fn stdout_buffering_from(v: &OsStr) -> Result<BufferingSetting, String> {
    v.to_str().and_then(BufferingSetting::parse).ok_or_else(|| {
        invalid(
            STDOUT_BUFFERING_VAR,
            "expected `auto`, `line`, `full` or `none`",
            v,
        )
    })
}

/// The grace period from the value of `PUY_SHUTDOWN_GRACE`: milliseconds from 0 (no waiting) to
/// `High(Integer)`, as `TSignals.ShutdownGrace` takes; `None` without the variable.
fn shutdown_grace_from(value: Option<&OsStr>) -> Result<Option<Duration>, String> {
    millis_from(SHUTDOWN_GRACE_VAR, value)
}

/// The time of the warning of a long operation from the value of `PUY_LONG_HOST_OPERATION`:
/// milliseconds from 0 (never) to `High(Integer)`; `None` without the variable.
fn long_host_operation_from(value: Option<&OsStr>) -> Result<Option<Duration>, String> {
    millis_from(LONG_HOST_OPERATION_VAR, value)
}

/// A time from the value of `var`: milliseconds from 0 to `High(Integer)`; `None` without the
/// variable.
fn millis_from(var: &str, value: Option<&OsStr>) -> Result<Option<Duration>, String> {
    let Some(v) = value else {
        return Ok(None);
    };
    match v.to_str().and_then(|t| t.parse::<u32>().ok()) {
        Some(ms) if i32::try_from(ms).is_ok() => Ok(Some(Duration::from_millis(u64::from(ms)))),
        _ => Err(invalid(
            var,
            &format!("expected milliseconds from 0 to {}", i32::MAX),
            v,
        )),
    }
}

/// The runtime warnings turned off from the value of `PUY_RUNTIME_WARNINGS`.
fn runtime_warnings_from(v: &OsStr) -> Result<RuntimeWarnings, String> {
    let text =
        text_of(v).ok_or_else(|| invalid(RUNTIME_WARNINGS_VAR, RUNTIME_WARNINGS_EXPECTED, v))?;
    RuntimeWarnings::parse(text).map_err(|e| match e {
        RuntimeWarningsError::Form => invalid(RUNTIME_WARNINGS_VAR, RUNTIME_WARNINGS_EXPECTED, v),
        RuntimeWarningsError::Unknown(name) => {
            let names: Vec<String> = puy_core::diagnostics::codes::RUNTIME_WARNINGS
                .iter()
                .filter_map(|&c| puy_core::diagnostics::codes::warning_name(c))
                .map(|n| format!("`{n}`"))
                .collect();
            invalid_setting(
                RUNTIME_WARNINGS_VAR,
                format!(
                    "`{name}` is not a runtime warning (the runtime warnings are {})",
                    names.join(", ")
                ),
            )
        }
    })
}

/// The random seed from the value of `PUY_RANDOM_SEED` (`docs/spec/equality.md` 7.1,
/// `docs/spec/isolates.md` 15.3): a decimal `Int64`, as its 64 bits; `None` without the variable
/// (taken from the random source).
fn random_seed_from(value: Option<&OsStr>) -> Result<Option<u64>, String> {
    let Some(v) = value else {
        return Ok(None);
    };
    match v.to_str().and_then(|t| t.parse::<i64>().ok()) {
        Some(r) => Ok(Some(r as u64)),
        None => Err(invalid(
            RANDOM_SEED_VAR,
            &format!("expected an integer from {} to {}", i64::MIN, i64::MAX),
            v,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_LOG_ARGS: LogArgs = LogArgs {
        level: None,
        format: None,
        output: None,
        json_by_default: false,
    };

    const PROGRAM: SettingsFor = SettingsFor::Program {
        stdout_buffering: None,
        line_by_default: false,
        log: NO_LOG_ARGS,
        runtime_info: RuntimeInfoArg::Read(None),
        variable_dump: VariableDumpArg::Read(false),
        profile: None,
        trace: None,
    };

    /// Reads the settings from the environment variables `vars` only.
    fn read(vars: &[(&str, &str)], run: &SettingsFor) -> Result<StartupSettings, String> {
        read_with(vars, &[], run)
    }

    /// Reads the settings from the environment variables `vars` and the keys of `[runtime]`
    /// `config`.
    fn read_with(
        vars: &[(&str, &str)],
        config: &[(&str, &str)],
        run: &SettingsFor,
    ) -> Result<StartupSettings, String> {
        let config: RuntimeConfig = config
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        read_settings(
            |name| {
                vars.iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| OsString::from(v))
            },
            &config,
            run,
            false,
        )
    }

    // `[runtime]` is below the environment variables and the arguments and above the defaults
    // (requirements §9.8), and its rows say `config`.
    #[test]
    fn config_is_between_the_environment_and_the_defaults() {
        let config = [("stdout-buffering", "line"), ("shutdown-grace", "250")];
        let settings = read_with(&[], &config, &PROGRAM).unwrap();
        assert_eq!(row(&settings, "stdout-buffering"), "line (config)");
        assert_eq!(row(&settings, "shutdown-grace"), "250 (config)");
        assert_eq!(settings.shutdown_grace, Duration::from_millis(250));
        let env = [(STDOUT_BUFFERING_VAR, "none")];
        let settings = read_with(&env, &config, &PROGRAM).unwrap();
        assert_eq!(row(&settings, "stdout-buffering"), "none (environment)");
        assert_eq!(row(&settings, "shutdown-grace"), "250 (config)");
        let argument = SettingsFor::Program {
            stdout_buffering: Some(BufferingSetting::Full),
            line_by_default: false,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Read(None),
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            trace: None,
        };
        let settings = read_with(&[], &config, &argument).unwrap();
        assert_eq!(row(&settings, "stdout-buffering"), "full (argument)");
    }

    /// The settings of a run of `puy test` with `variable_dump`.
    fn tests_with(variable_dump: VariableDumpArg) -> SettingsFor {
        SettingsFor::Tests {
            seed: 1,
            from_argument: false,
            log: NO_LOG_ARGS,
            variable_dump,
            profile: ProfileArgs::default(),
            trace: TraceArgs::default(),
        }
    }

    // `--variable-dump` goes over `PUY_VARIABLE_DUMP`, and without both it is off
    // (docs/spec/exceptions.md 7.3).
    #[test]
    fn variable_dump_argument_goes_over_the_environment() {
        for (vars, argument, on, shown) in [
            (&[][..], false, false, "0 (default)"),
            (
                &[(VARIABLE_DUMP_VAR, "1")][..],
                false,
                true,
                "1 (environment)",
            ),
            (&[(VARIABLE_DUMP_VAR, "0")][..], true, true, "1 (argument)"),
        ] {
            let settings = read(vars, &tests_with(VariableDumpArg::Read(argument))).unwrap();
            assert_eq!(settings.variable_dump, on, "{shown}");
            assert_eq!(row(&settings, "variable-dump"), shown);
        }
    }

    // `[runtime]` cannot turn the values of the variables on (docs/spec/exceptions.md 7.3).
    #[test]
    fn variable_dump_is_not_read_from_config() {
        let settings = read_with(&[], &[("variable-dump", "1")], &PROGRAM).unwrap();
        assert!(!settings.variable_dump);
        assert_eq!(row(&settings, "variable-dump"), "0 (default)");
        assert!(setting_spec("variable-dump").is_none());
    }

    // `PUY_VARIABLE_DUMP` takes `0` and `1` only.
    #[test]
    fn invalid_variable_dump_is_an_error() {
        assert_eq!(
            read(&[(VARIABLE_DUMP_VAR, "yes")], &PROGRAM).unwrap_err(),
            "invalid runtime setting `PUY_VARIABLE_DUMP`: expected `0` or `1`, found `yes`"
        );
    }

    // A command that shows no variables (`puy bench`) does not look at the value, and has no row.
    #[test]
    fn variable_dump_ignored_by_the_command() {
        let env = [(VARIABLE_DUMP_VAR, "yes")];
        let settings = read(&env, &tests_with(VariableDumpArg::Ignored)).unwrap();
        assert!(!settings.variable_dump);
        assert!(settings.table.iter().all(|s| s.name != "variable-dump"));
    }

    fn program_with(profile: Option<ProfileArgs>) -> SettingsFor {
        SettingsFor::Program {
            stdout_buffering: None,
            line_by_default: false,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Ignored,
            variable_dump: VariableDumpArg::Ignored,
            profile,
            trace: None,
        }
    }

    /// A program whose command gives the arguments `trace` of the trace.
    fn traced(trace: TraceArgs) -> SettingsFor {
        SettingsFor::Program {
            stdout_buffering: None,
            line_by_default: false,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Ignored,
            variable_dump: VariableDumpArg::Ignored,
            profile: Some(ProfileArgs::default()),
            trace: Some(trace),
        }
    }

    // The arguments of the trace go over its variables, `[runtime]` is not looked at, and a run
    // that is not traced ignores the variables but `PUY_TRACE` (docs/spec/trace.md 1).
    #[test]
    fn trace_arguments_go_over_the_environment() {
        let rows = |vars: &[(&str, &str)], args: TraceArgs| {
            let settings = read_with(vars, &[("trace", "1")], &traced(args)).unwrap();
            let names = [
                "", "-events", "-format", "-limit", "-out", "-values", "-refs",
            ];
            let shown = names.map(|n| row(&settings, &format!("trace{n}")));
            (settings.trace.is_some(), shown.join(", "))
        };
        let off = "0 (default), calls,tasks,init,template (default), text (default), \
                   100000 (default),  (default), 0 (default),  (default)";
        assert_eq!(rows(&[], TraceArgs::default()), (false, off.to_string()));
        let env = [
            (TRACE_EVENTS_VAR, "init"),
            (TRACE_FORMAT_VAR, "json"),
            (TRACE_LIMIT_VAR, "5"),
            (TRACE_VALUES_VAR, "1"),
            // Not opened in a run that is not traced
            (TRACE_OUT_VAR, "no-such-directory/trace.txt"),
        ];
        assert_eq!(rows(&env, TraceArgs::default()), (false, off.to_string()));
        let on = [env[0], env[1], env[2], env[3], (TRACE_VAR, "A, B.*")];
        let expected = "A,B.* (environment), init (environment), json (environment), \
                        5 (environment),  (default), 1 (environment),  (default)";
        assert_eq!(
            rows(&on, TraceArgs::default()),
            (true, expected.to_string())
        );
        let args = TraceArgs {
            on: true,
            limit: Some(0),
            json_by_default: true,
            ..Default::default()
        };
        let expected = "1 (argument), init (environment), json (environment), 0 (argument),  (default), \
             1 (environment),  (default)";
        assert_eq!(rows(&on, args.clone()), (true, expected.to_string()));
        let expected = "1 (argument), calls,tasks,init,template (default), json (argument), \
                        0 (argument),  (default), 1 (argument),  (default)";
        let args = TraceArgs {
            values: true,
            ..args
        };
        assert_eq!(rows(&[], args), (true, expected.to_string()));
        // The classes alone trace too, without what is of the calls, the tasks and the units
        let refs = [env[0], env[2], env[3], (TRACE_REFS_VAR, "A.TB, A.TC<X,Y>")];
        let expected = "0 (default), calls,tasks,init,template (default), text (default), \
                        5 (environment),  (default), 0 (default), A.TB,A.TC<X,Y> (environment)";
        assert_eq!(
            rows(&refs, TraceArgs::default()),
            (true, expected.to_string())
        );
        let args = TraceArgs {
            refs: vec!["A.TD".into()],
            ..Default::default()
        };
        let expected = "0 (default), calls,tasks,init,template (default), text (default), \
                        5 (environment),  (default), 0 (default), A.TD (argument)";
        assert_eq!(rows(&refs, args), (true, expected.to_string()));
        for name in [
            "trace",
            "trace-events",
            "trace-format",
            "trace-limit",
            "trace-out",
            "trace-values",
            "trace-refs",
        ] {
            assert!(setting_spec(name).is_none(), "{name}");
        }
    }

    // A value that cannot be used is F0006 in a run that is traced, and so is the trace of a run
    // that is profiled.
    #[test]
    fn trace_variables_are_checked() {
        let expected_names =
            "expected `0`, `1` or the names of units and functions, separated by commas";
        for (var, value, detail) in [
            (TRACE_VAR, "", format!("{expected_names}, found ``")),
            (TRACE_VAR, "A,", format!("{expected_names}, found `A,`")),
            (
                TRACE_EVENTS_VAR,
                "refs",
                format!("{TRACE_EVENTS_EXPECTED}, found `refs`"),
            ),
            (
                TRACE_FORMAT_VAR,
                "xml",
                "expected `text` or `json`, found `xml`".into(),
            ),
            (
                TRACE_LIMIT_VAR,
                "-1",
                format!("{TRACE_LIMIT_EXPECTED}, found `-1`"),
            ),
            (
                TRACE_VALUES_VAR,
                "yes",
                "expected `0` or `1`, found `yes`".into(),
            ),
            (
                TRACE_REFS_VAR,
                "A,,B",
                "expected the names of classes, separated by commas, found `A,,B`".into(),
            ),
        ] {
            // The first of a name counts
            let error = read(
                &[(var, value), (TRACE_VAR, "1")],
                &traced(TraceArgs::default()),
            );
            assert_eq!(error.unwrap_err(), invalid_setting(var, detail), "{var}");
        }
        let missing = "no-such-directory/trace.txt";
        let vars = [(TRACE_VAR, "1"), (TRACE_OUT_VAR, missing)];
        let error = read(&vars, &traced(TraceArgs::default())).unwrap_err();
        let expected =
            format!("invalid runtime setting `PUY_TRACE_OUT`: cannot open `{missing}`: ");
        assert!(error.starts_with(&expected), "{error}");
        let args = TraceArgs {
            on: true,
            ..Default::default()
        };
        let error = read(&[(PROFILE_VAR, "1")], &traced(args)).unwrap_err();
        assert_eq!(
            error,
            "invalid runtime setting `--trace`: cannot be combined with the profile \
             (`--profile`, `PUY_PROFILE`)"
        );
        let vars = [(PROFILE_VAR, "1"), (TRACE_REFS_VAR, "A.TB")];
        let error = read(&vars, &traced(TraceArgs::default())).unwrap_err();
        assert_eq!(
            error,
            "invalid runtime setting `PUY_TRACE_REFS`: cannot be combined with the profile \
             (`--profile`, `PUY_PROFILE`)"
        );
    }

    // `--profile` goes over `PUY_PROFILE`, and `[runtime]` does not turn it on
    // (docs/spec/profile.md 1).
    #[test]
    fn profile_argument_goes_over_the_environment() {
        for (vars, argument, on, shown) in [
            (&[][..], false, false, "0 (default)"),
            (&[(PROFILE_VAR, "1")][..], false, true, "1 (environment)"),
            (&[(PROFILE_VAR, "0")][..], true, true, "1 (argument)"),
        ] {
            let run = program_with(Some(ProfileArgs {
                on: argument,
                ..Default::default()
            }));
            let settings = read_with(vars, &[("profile", "1")], &run).unwrap();
            assert_eq!(settings.profile.is_some(), on, "{shown}");
            assert_eq!(row(&settings, "profile"), shown);
            assert_eq!(row(&settings, "profile-out"), " (default)", "{shown}");
            assert_eq!(row(&settings, "profile-waits-out"), " (default)", "{shown}");
        }
        for name in ["profile", "profile-out", "profile-waits-out"] {
            assert!(setting_spec(name).is_none(), "{name}");
        }
    }

    // The files are opened only for a run that is profiled; one that cannot be opened names the
    // argument or the variable it came from.
    #[test]
    fn profile_file_is_opened_when_asked_for() {
        let path = "no-such-directory/profile.txt";
        let env = (PROFILE_OUT_VAR, path);
        let waits_env = (PROFILE_WAITS_OUT_VAR, path);
        let run = program_with(Some(ProfileArgs::default()));
        let settings = read(&[env, waits_env], &run).unwrap();
        assert!(settings.profile.is_none());
        for name in ["profile-out", "profile-waits-out"] {
            assert_eq!(row(&settings, name), format!("{path} (environment)"));
        }
        let asked = program_with(Some(ProfileArgs {
            on: true,
            out: Some(path.to_string()),
            waits_out: None,
        }));
        let asked_waits = program_with(Some(ProfileArgs {
            on: true,
            out: None,
            waits_out: Some(path.to_string()),
        }));
        let on = (PROFILE_VAR, "1");
        for (vars, run, name) in [
            (&[on, env][..], &run, PROFILE_OUT_VAR),
            (&[], &asked, "--profile-out"),
            (&[on, waits_env], &run, PROFILE_WAITS_OUT_VAR),
            (&[], &asked_waits, "--profile-waits-out"),
        ] {
            let error = read(vars, run).unwrap_err();
            let expected = format!("invalid runtime setting `{name}`: cannot open `{path}`: ");
            assert!(error.starts_with(&expected), "{error}");
        }
    }

    // One file for the calls and the waits is refused, wherever each path came from; a device takes
    // both.
    #[test]
    fn profile_files_are_two_files() {
        let name = format!("puy-profile-{}", std::process::id());
        let path = std::env::temp_dir().join(&name);
        let path = path.to_str().expect("a UTF-8 path").to_string();
        // The same file by another path
        let around = std::env::temp_dir().join(".").join(&name);
        let around = around.to_str().expect("a UTF-8 path").to_string();
        let asked = |path: &str| {
            program_with(Some(ProfileArgs {
                on: true,
                out: None,
                waits_out: Some(path.to_string()),
            }))
        };
        for waits in [&path, &around] {
            let error = read(&[(PROFILE_OUT_VAR, &path)], &asked(waits)).unwrap_err();
            assert_eq!(
                error,
                format!(
                    "invalid runtime setting `--profile-waits-out`: `{waits}` is the file of \
                     `PUY_PROFILE_OUT` too"
                )
            );
        }
        std::fs::remove_file(&path).expect("the file was made");
        #[cfg(unix)]
        {
            let device = "/dev/null";
            let settings = read(&[(PROFILE_OUT_VAR, device)], &asked(device)).unwrap();
            assert!(settings.profile.is_some());
        }
    }

    // `PUY_PROFILE` takes `0` and `1` only; the commands that do not read it (`puy serve`,
    // `puy test`) do not look at it, and have no row.
    #[test]
    fn profile_variable_is_checked_where_it_is_read() {
        let env = [(PROFILE_VAR, "yes")];
        assert_eq!(
            read(&env, &program_with(Some(ProfileArgs::default()))).unwrap_err(),
            "invalid runtime setting `PUY_PROFILE`: expected `0` or `1`, found `yes`"
        );
        let tests = tests_with(VariableDumpArg::Ignored);
        for (idx, run) in [program_with(None), tests].iter().enumerate() {
            let settings = read(&env, run).unwrap();
            assert!(settings.profile.is_none(), "{idx}");
            assert!(
                settings
                    .table
                    .iter()
                    .all(|s| !s.name.starts_with("profile")),
                "{idx}"
            );
        }
    }

    // The settings of the runtime warnings: the time of W0029 (10 s by default, in milliseconds
    // in the table) and the warnings turned off, which the log of the isolates carries
    // (docs/spec/tasks.md 10.0).
    #[test]
    fn runtime_warning_settings() {
        let settings = read(&[], &PROGRAM).unwrap();
        assert_eq!(row(&settings, "long-host-operation"), "10000 (default)");
        assert_eq!(row(&settings, "runtime-warnings"), " (default)");
        assert_eq!(settings.long_host_operation, Duration::from_secs(10));
        let config = [
            ("long-host-operation", "0"),
            ("runtime-warnings", "tls-verification-disabled=off"),
        ];
        let env = [(RUNTIME_WARNINGS_VAR, "log-handler-failed=off")];
        let settings = read_with(&env, &config, &PROGRAM).unwrap();
        assert_eq!(row(&settings, "long-host-operation"), "0 (config)");
        assert_eq!(
            row(&settings, "runtime-warnings"),
            "log-handler-failed=off (environment)"
        );
        assert_eq!(settings.long_host_operation, Duration::ZERO);
        assert!(!settings.log.warnings.enabled("log-handler-failed"));
        assert!(settings.log.warnings.enabled("tls-verification-disabled"));
        assert_eq!(
            read(&[(LONG_HOST_OPERATION_VAR, "10s")], &PROGRAM).unwrap_err(),
            "invalid runtime setting `PUY_LONG_HOST_OPERATION`: expected milliseconds from 0 to 2147483647, found `10s`"
        );
        assert_eq!(
            read(
                &[(RUNTIME_WARNINGS_VAR, "tls-verification-disabled")],
                &PROGRAM
            )
            .unwrap_err(),
            "invalid runtime setting `PUY_RUNTIME_WARNINGS`: expected `name=on` and `name=off` items, separated by `,`, found `tls-verification-disabled`"
        );
    }

    // A value of `[runtime]` that cannot be used names the key, not the environment variable; one
    // of the variable still names the variable.
    #[test]
    fn errors_of_config_name_the_key() {
        let config = [("log-format", "logfmt")];
        assert_eq!(
            read_with(&[], &config, &PROGRAM).unwrap_err(),
            "invalid runtime setting `runtime.log-format`: expected `text` or `json`, found `logfmt`"
        );
        let env = [(LOG_FORMAT_VAR, "xml")];
        assert_eq!(
            read_with(&env, &config, &PROGRAM).unwrap_err(),
            "invalid runtime setting `PUY_LOG_FORMAT`: expected `text` or `json`, found `xml`"
        );
    }

    // `SETTINGS` lists, in the order of their names, the settings the runtime reads: the rows of
    // the table of `puy run` (which reads them all), but for the one `[runtime]` does not take.
    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn settings_list_the_rows_of_the_table() {
        let settings = read(&[], &PROGRAM).unwrap();
        let rows: Vec<String> = settings.table.iter().map(|r| r.name.clone()).collect();
        let mut listed: Vec<String> = SETTINGS.iter().map(SettingSpec::name).collect();
        listed.push("variable-dump".into());
        assert_eq!(listed, rows);
    }

    // The check of a value needs nothing but the value; settings that name a file have none.
    #[test]
    fn values_are_checked_without_the_file_system() {
        let spec = |name| setting_spec(name).expect(name);
        assert_eq!(
            spec("shutdown-grace").check("-1"),
            Err(
                "invalid runtime setting `PUY_SHUTDOWN_GRACE`: expected milliseconds from 0 to 2147483647, found `-1`"
                    .to_string()
            )
        );
        assert_eq!(spec("log-level").check("info,server=debug"), Ok(()));
        assert_eq!(spec("log-output").check("/no/such/dir/x.log"), Ok(()));
        // A backend another OS has is checked when the runtime starts
        assert_eq!(spec("io-backend").check("iocp"), Ok(()));
        assert_eq!(spec("io-backend").check("kqueue"), Ok(()));
        assert!(spec("io-backend").check("bogus").is_err());
        assert!(setting_spec("PUY_LOG_LEVEL").is_none());
    }

    /// The row of `name` as `value (source)`.
    fn row(settings: &StartupSettings, name: &str) -> String {
        let row = settings.table.get(name).expect(name);
        format!("{} ({})", row.value, row.source.name())
    }

    // The names of the settings are those of their variables in the form of the keys of
    // `[runtime]`.
    #[test]
    fn setting_names_follow_the_variables() {
        for (var, name) in [
            ("PUY_STDOUT_BUFFERING", "stdout-buffering"),
            ("PUY_TLS_REQUIRE_OS_STORE", "tls-require-os-store"),
            ("PUY_IO_THREADS", "io-threads"),
        ] {
            assert_eq!(setting_name(var), name, "{var}");
        }
        // The runtime information names the row `TSignals.ShutdownGrace` changes the same way
        assert_eq!(
            setting_name(SHUTDOWN_GRACE_VAR),
            puy_host::SHUTDOWN_GRACE_SETTING
        );
    }

    // An argument wins over the environment variable, which wins over the default
    // (requirements §9.8), and the row says where the value came from.
    #[test]
    fn arguments_win_over_the_environment_over_the_defaults() {
        let argument = SettingsFor::Program {
            stdout_buffering: Some(BufferingSetting::None),
            line_by_default: false,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Read(None),
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            trace: None,
        };
        let env = [(STDOUT_BUFFERING_VAR, "line")];
        for (idx, (vars, run, expected, mode)) in [
            (
                &env[..],
                &argument,
                "none (argument)",
                StdoutBuffering::None,
            ),
            (
                &env[..],
                &PROGRAM,
                "line (environment)",
                StdoutBuffering::Line,
            ),
            (&[][..], &PROGRAM, "full (default)", StdoutBuffering::Full),
        ]
        .into_iter()
        .enumerate()
        {
            let settings = read(vars, run).unwrap();
            assert_eq!(row(&settings, "stdout-buffering"), expected, "{idx}");
            assert_eq!(settings.stdout_buffering, mode, "{idx}");
        }
    }

    // The variable is not read when the argument is given, so a value of it that cannot be used
    // does not stop the start; without the argument it does.
    #[test]
    fn an_argument_hides_an_unusable_variable() {
        let argument = SettingsFor::Program {
            stdout_buffering: Some(BufferingSetting::Full),
            line_by_default: false,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Read(None),
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            trace: None,
        };
        let settings = read(&[(STDOUT_BUFFERING_VAR, "fast")], &argument).unwrap();
        assert_eq!(row(&settings, "stdout-buffering"), "full (argument)");
        let error = read(&[(STDOUT_BUFFERING_VAR, "fast")], &PROGRAM).unwrap_err();
        assert_eq!(
            error,
            "invalid runtime setting `PUY_STDOUT_BUFFERING`: expected `auto`, `line`, `full` or `none`, found `fast`"
        );
    }

    // `auto` is written as the mode it resolves to: line by line on a terminal and for
    // `puy serve`, else in full.
    #[test]
    fn auto_is_written_as_the_resolved_mode() {
        let serve = SettingsFor::Program {
            stdout_buffering: Some(BufferingSetting::Auto),
            line_by_default: true,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Read(None),
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            trace: None,
        };
        let settings = read(&[], &serve).unwrap();
        assert_eq!(row(&settings, "stdout-buffering"), "line (argument)");
        let terminal = read_settings(|_| None, &RuntimeConfig::new(), &PROGRAM, true).unwrap();
        assert_eq!(row(&terminal, "stdout-buffering"), "line (default)");
    }

    // Without variables every setting the runtime reads has its default in the table.
    #[test]
    fn defaults_fill_the_table() {
        let settings = read(&[], &PROGRAM).unwrap();
        assert_eq!(row(&settings, "random-seed"), " (default)");
        assert_eq!(row(&settings, "shutdown-grace"), "3000 (default)");
        assert_eq!(row(&settings, "reap-orphans"), "0 (default)");
        assert_eq!(settings.random_seed, None);
        assert_eq!(settings.shutdown_grace, Duration::from_secs(3));
        #[cfg(not(target_family = "wasm"))]
        {
            assert_eq!(row(&settings, "tls-require-os-store"), "0 (default)");
            assert_eq!(row(&settings, "tls-trust-add"), " (default)");
            assert_eq!(row(&settings, "tzdata"), " (default)");
            assert_eq!(settings.tzdata, None);
            let threads = settings.table.get("io-threads").expect("io-threads");
            assert_eq!(threads.source, SettingSource::Default);
            assert!(threads.value.parse::<usize>().unwrap() >= 4);
        }
        assert!(
            settings
                .table
                .iter()
                .all(|r| r.source == SettingSource::Default)
        );
    }

    // The values the variables give are written as the runtime uses them.
    #[test]
    fn variables_give_the_values() {
        let settings = read(
            &[
                (RANDOM_SEED_VAR, "+42"),
                (SHUTDOWN_GRACE_VAR, "250"),
                (crate::REAP_ORPHANS_VAR, "0"),
                (IO_BACKEND_VAR, "auto"),
            ],
            &PROGRAM,
        )
        .unwrap();
        assert_eq!(row(&settings, "random-seed"), "42 (environment)");
        assert_eq!(row(&settings, "shutdown-grace"), "250 (environment)");
        assert_eq!(row(&settings, "reap-orphans"), "0 (environment)");
        assert_eq!(
            settings.table.get("io-backend").map(|r| r.source),
            Some(SettingSource::Environment)
        );
        // `auto` is written as the backend chosen
        #[cfg(target_os = "linux")]
        assert_eq!(row(&settings, "io-backend"), "epoll (environment)");
        assert_eq!(settings.random_seed, Some(42));
        assert_eq!(settings.shutdown_grace, Duration::from_millis(250));
        #[cfg(not(target_family = "wasm"))]
        {
            let settings = read(
                &[
                    (crate::pool::IO_THREADS_VAR, "3"),
                    (crate::PARALLEL_THREADS_VAR, "2"),
                    (crate::tls::REQUIRE_OS_STORE_VAR, "true"),
                    (crate::tzdata::TZDATA_VAR, "."),
                ],
                &PROGRAM,
            )
            .unwrap();
            assert_eq!(row(&settings, "io-threads"), "3 (environment)");
            assert_eq!(row(&settings, "parallel-threads"), "2 (environment)");
            assert_eq!(row(&settings, "tls-require-os-store"), "1 (environment)");
            // The table has the value as given; the runtime uses it made absolute
            assert_eq!(row(&settings, "tzdata"), ". (environment)");
            assert!(settings.tzdata.as_deref().is_some_and(|p| p.is_absolute()));
        }
    }

    // `puy test` does not read the buffering and the random seed: its own values are in the
    // table, the seed from the argument when `--seed` gave it.
    #[test]
    fn tests_use_their_own_buffering_and_seed() {
        let vars = [(STDOUT_BUFFERING_VAR, "fast"), (RANDOM_SEED_VAR, "x")];
        for (idx, (from_argument, expected)) in [(true, "-5 (argument)"), (false, "-5 (default)")]
            .into_iter()
            .enumerate()
        {
            let run = SettingsFor::Tests {
                seed: -5,
                from_argument,
                log: NO_LOG_ARGS,
                variable_dump: VariableDumpArg::Read(false),
                profile: ProfileArgs::default(),
                trace: TraceArgs::default(),
            };
            let settings = read(&vars, &run).unwrap();
            assert_eq!(row(&settings, "random-seed"), expected, "{idx}");
            assert_eq!(
                row(&settings, "stdout-buffering"),
                "full (default)",
                "{idx}"
            );
            assert_eq!(settings.random_seed, Some(-5i64 as u64), "{idx}");
        }
    }

    // The settings of the log: the defaults, the variables, and the arguments over them;
    // `--format json` makes the records JSON unless the variable says otherwise.
    #[test]
    fn log_settings_follow_arguments_and_variables() {
        let settings = read(&[], &PROGRAM).unwrap();
        assert_eq!(row(&settings, "log-level"), "info (default)");
        assert_eq!(row(&settings, "log-format"), "text (default)");
        assert_eq!(row(&settings, "log-output"), "stderr (default)");
        assert_eq!(row(&settings, "log-time"), "utc (default)");
        assert_eq!(settings.log, LogConfig::default());
        let vars = [
            (LOG_LEVEL_VAR, "warn,server=debug"),
            (LOG_FORMAT_VAR, "json"),
            (LOG_OUTPUT_VAR, "stdout"),
            (LOG_TIME_VAR, "none"),
        ];
        let settings = read(&vars, &PROGRAM).unwrap();
        assert_eq!(
            row(&settings, "log-level"),
            "warn,server=debug (environment)"
        );
        assert_eq!(row(&settings, "log-format"), "json (environment)");
        assert_eq!(row(&settings, "log-output"), "stdout (environment)");
        assert_eq!(row(&settings, "log-time"), "none (environment)");
        assert_eq!(settings.log.format, LogFormat::Json);
        assert_eq!(settings.log.time, LogTime::None);
        let arguments = SettingsFor::Program {
            stdout_buffering: None,
            line_by_default: false,
            runtime_info: RuntimeInfoArg::Read(None),
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            log: LogArgs {
                level: LogLevels::parse("error"),
                format: Some(LogFormat::Text),
                output: Some("stderr".to_string()),
                json_by_default: true,
            },
            trace: None,
        };
        let settings = read(&vars, &arguments).unwrap();
        assert_eq!(row(&settings, "log-level"), "error (argument)");
        assert_eq!(row(&settings, "log-format"), "text (argument)");
        assert_eq!(row(&settings, "log-output"), "stderr (argument)");
        let json = SettingsFor::Program {
            stdout_buffering: None,
            line_by_default: false,
            runtime_info: RuntimeInfoArg::Read(None),
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            log: LogArgs {
                json_by_default: true,
                ..LogArgs::default()
            },
            trace: None,
        };
        assert_eq!(
            row(&read(&[], &json).unwrap(), "log-format"),
            "json (argument)"
        );
        let text = [(LOG_FORMAT_VAR, "text")];
        assert_eq!(
            row(&read(&text, &json).unwrap(), "log-format"),
            "text (environment)"
        );
    }

    /// A `PUY_RUNTIME_INFO_FILE` that cannot be opened.
    const MISSING_INFO_FILE: (&str, &str) = (RUNTIME_INFO_FILE_VAR, "/no/such/dir/info.jsonl");

    // `puy run` has the rows of the runtime information: the argument over the variable, empty
    // by default; the file is opened only when the information is asked for.
    #[test]
    fn runtime_info_rows_and_sources() {
        let missing = MISSING_INFO_FILE;
        let settings = read(&[missing], &PROGRAM).unwrap();
        assert_eq!(row(&settings, "runtime-info"), " (default)");
        assert_eq!(
            row(&settings, "runtime-info-file"),
            "/no/such/dir/info.jsonl (environment)"
        );
        assert!(settings.runtime_info.is_none());
        let env = [(RUNTIME_INFO_VAR, "startup")];
        let settings = read(&env, &PROGRAM).unwrap();
        assert_eq!(row(&settings, "runtime-info"), "startup (environment)");
        assert_eq!(row(&settings, "runtime-info-file"), " (default)");
        assert!(settings.runtime_info.is_some());
        let argument = SettingsFor::Program {
            stdout_buffering: None,
            line_by_default: false,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Read(Some(RuntimeInfoWhen::Both)),
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            trace: None,
        };
        let bogus = [(RUNTIME_INFO_VAR, "bogus")];
        let settings = read(&bogus, &argument).unwrap();
        assert_eq!(row(&settings, "runtime-info"), "both (argument)");
    }

    // An invalid `PUY_RUNTIME_INFO` and a `PUY_RUNTIME_INFO_FILE` that cannot be opened are the
    // messages of F0006, naming the variable.
    #[test]
    fn runtime_info_invalid_settings() {
        let missing = MISSING_INFO_FILE;
        let bogus = [(RUNTIME_INFO_VAR, "bogus")];
        assert_eq!(
            read(&bogus, &PROGRAM).unwrap_err(),
            "invalid runtime setting `PUY_RUNTIME_INFO`: expected `startup`, `exit` or `both`, found `bogus`"
        );
        let error = read(&[(RUNTIME_INFO_VAR, "exit"), missing], &PROGRAM).unwrap_err();
        assert!(
            error.starts_with(
                "invalid runtime setting `PUY_RUNTIME_INFO_FILE`: cannot open `/no/such/dir/info.jsonl`: "
            ),
            "{error}"
        );
    }

    // `puy serve` and `puy test` neither read nor list the settings of the runtime information,
    // so an invalid value is not F0006 there.
    #[test]
    fn runtime_info_not_read_by_serve_or_test() {
        let missing = MISSING_INFO_FILE;
        let serve = SettingsFor::Program {
            stdout_buffering: None,
            line_by_default: true,
            log: NO_LOG_ARGS,
            runtime_info: RuntimeInfoArg::Ignored,
            variable_dump: VariableDumpArg::Read(false),
            profile: None,
            trace: None,
        };
        let tests = SettingsFor::Tests {
            seed: 1,
            from_argument: false,
            log: NO_LOG_ARGS,
            variable_dump: VariableDumpArg::Read(false),
            profile: ProfileArgs::default(),
            trace: TraceArgs::default(),
        };
        for (idx, run) in [serve, tests].iter().enumerate() {
            let settings = read(&[(RUNTIME_INFO_VAR, "bogus"), missing], run).unwrap();
            assert!(settings.table.get("runtime-info").is_none(), "{idx}");
            assert!(settings.table.get("runtime-info-file").is_none(), "{idx}");
            assert!(settings.runtime_info.is_none(), "{idx}");
        }
    }

    // `puy test` reads the level, the form and the time, but not the output: the records go to
    // each test's standard error, and a path in the variable is not opened.
    #[test]
    fn tests_do_not_read_the_log_output() {
        let run = SettingsFor::Tests {
            seed: 1,
            from_argument: false,
            log: NO_LOG_ARGS,
            variable_dump: VariableDumpArg::Read(false),
            profile: ProfileArgs::default(),
            trace: TraceArgs::default(),
        };
        let vars = [
            (LOG_LEVEL_VAR, "error"),
            (LOG_OUTPUT_VAR, "/no/such/dir/log.txt"),
        ];
        let settings = read(&vars, &run).unwrap();
        assert_eq!(row(&settings, "log-level"), "error (environment)");
        assert_eq!(row(&settings, "log-output"), "stderr (default)");
    }

    // A value that cannot be read is the message of F0006, naming the variable.
    #[test]
    fn unusable_values_are_errors() {
        for (idx, (var, value, message)) in [
            (
                RANDOM_SEED_VAR,
                "9223372036854775808",
                "invalid runtime setting `PUY_RANDOM_SEED`: expected an integer from -9223372036854775808 to 9223372036854775807, found `9223372036854775808`",
            ),
            (
                RANDOM_SEED_VAR,
                " 1",
                "invalid runtime setting `PUY_RANDOM_SEED`: expected an integer from -9223372036854775808 to 9223372036854775807, found ` 1`",
            ),
            (
                SHUTDOWN_GRACE_VAR,
                "2147483648",
                "invalid runtime setting `PUY_SHUTDOWN_GRACE`: expected milliseconds from 0 to 2147483647, found `2147483648`",
            ),
            (
                crate::REAP_ORPHANS_VAR,
                "yes",
                "invalid runtime setting `PUY_REAP_ORPHANS`: expected `0` or `1`, found `yes`",
            ),
            (
                LOG_LEVEL_VAR,
                "loud",
                "invalid runtime setting `PUY_LOG_LEVEL`: expected a level (`trace`, `debug`, `info`, `warn` or `error`) and `name=level` items, separated by `,`, found `loud`",
            ),
            (
                LOG_FORMAT_VAR,
                "logfmt",
                "invalid runtime setting `PUY_LOG_FORMAT`: expected `text` or `json`, found `logfmt`",
            ),
            (
                LOG_TIME_VAR,
                "UTC",
                "invalid runtime setting `PUY_LOG_TIME`: expected `utc`, `local` or `none`, found `UTC`",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(read(&[(var, value)], &PROGRAM).unwrap_err(), message, "{idx}");
        }
        // A file of the log that cannot be opened
        let missing = std::env::temp_dir()
            .join(format!("puy-no-such-dir-{}", std::process::id()))
            .join("log.txt");
        let missing = missing.to_str().unwrap();
        let error = read(&[(LOG_OUTPUT_VAR, missing)], &PROGRAM).unwrap_err();
        assert!(
            error.starts_with(&format!(
                "invalid runtime setting `PUY_LOG_OUTPUT`: cannot open `{missing}`: "
            )),
            "{error}"
        );
    }
}
