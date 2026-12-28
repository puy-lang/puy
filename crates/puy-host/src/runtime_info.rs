//! The runtime information (requirements §9.6; `docs/design/logging.md` 7): what the runtime
//! is, the settings it uses, the TLS trust, and the memory and tasks of the process and of the
//! isolate that asks. `puy-core` collects it in one place; `TRuntime.Snapshot` and
//! `TRuntime.SnapshotJson` (`docs/spec/stdlib/Puy.Runtime/README.md` 5) are its two outputs.

use crate::RuntimeSettings;

/// How the running program was built (`TRuntime.BuildInfo`; `docs/spec/build.md` 1.4): what the
/// compiler put in section 8 of its `.puyc`. A module without that section (an embedder's) has
/// the default: debug, and every text empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildInfo {
    /// Built for release (`puy build`), not debug (`puy run`, `puy build --debug`).
    pub release: bool,
    /// The package's name and version; empty without a package.
    pub package: String,
    pub package_version: String,
    /// The name of the program; empty for a program without a file.
    pub program: String,
    /// The version of the toolchain that compiled it, the full hash of its commit (empty when
    /// it was built outside Git), and whether its working tree had changes.
    pub toolchain_version: String,
    pub toolchain_commit: String,
    pub toolchain_dirty: bool,
}

/// The name and version of the JSON form (`"schema"`).
pub const RUNTIME_INFO_SCHEMA: &str = "puy.runtime-info/1";

/// The version of the JSON form, as `TRuntimeSnapshot.SchemaVersion`.
pub const RUNTIME_INFO_SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeInfo {
    pub runtime: RuntimeSection,
    pub settings: RuntimeSettings,
    pub tls: TlsSection,
    pub process: ProcessSection,
    /// `None` where no isolate can be read (the fatal end of the runtime).
    pub isolate: Option<IsolateSection>,
    pub logging: LoggingSection,
}

/// What the runtime is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSection {
    /// The version of Puy (`TRuntime.Version`).
    pub version: String,
    /// [`runtime_target`].
    pub target: String,
    /// [`runtime_build`].
    pub build: String,
}

/// The TLS trust of the process (`docs/design/net.md` 12.5–12.7). Every field but `available`
/// is empty where TLS is not available.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TlsSection {
    pub available: bool,
    /// `os` (the OS store), `bundled` (the bundled Mozilla roots, in place of an empty OS store
    /// or as the replacement) or `replaced` (certificates replace the store).
    pub store: String,
    /// The SHA-256 of the certificates added to the store, in lowercase hex.
    pub added: Vec<String>,
    /// The SHA-256 excluded (certificates and public keys), in lowercase hex.
    pub excluded: Vec<String>,
    pub blocklist_version: String,
    /// The blocklist files the runtime settings added (`PUY_TLS_BLOCKLIST`).
    pub blocklist_files: Vec<String>,
}

/// The process. The memory values are bytes, `-1` where unknown ([`byte_count`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSection {
    pub memory_used: i64,
    pub memory_peak: i64,
    pub memory_limit: i64,
    /// The isolates of the program alive (the main one counted).
    pub isolates: i32,
}

/// The isolate that asks. The memory values are bytes, `-1` where unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolateSection {
    /// Its number (0: the main isolate; `docs/spec/isolates.md` 12.7).
    pub id: i64,
    pub memory_used: i64,
    pub memory_peak: i64,
    pub memory_limit: i64,
    /// The tasks alive (`TTaskStats.TaskCount`).
    pub tasks: i32,
    /// `TTaskStats.AbandonedOperations`.
    pub abandoned_operations: i64,
}

/// The effective settings of the log (`docs/design/logging.md` 5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggingSection {
    pub level: String,
    pub format: String,
    /// `stderr`, `stdout` or a path; empty where the runtime did not say.
    pub output: String,
}

/// A count of bytes as the runtime information and `TMemory` give it: `-1` when unknown or out
/// of the range of `Int64`.
pub fn byte_count(value: Option<usize>) -> i64 {
    value.and_then(|n| i64::try_from(n).ok()).unwrap_or(-1)
}

/// The target the runtime was built for: `native-<os>-<arch>` (the names of
/// `std::env::consts`, such as `native-linux-x86_64`), `wasi` or `web`.
pub fn runtime_target() -> String {
    if cfg!(target_os = "wasi") {
        "wasi".into()
    } else if cfg!(target_family = "wasm") {
        "web".into()
    } else {
        format!("native-{}-{}", std::env::consts::OS, std::env::consts::ARCH)
    }
}

/// How a runtime of Linux is linked, as its description says (`docs/spec/build.md` 1.3): `gnu`
/// (glibc), `musl` (the shared library of musl) or `musl-static`. The two linked dynamically load
/// shared libraries of their libc. `None` on the other systems.
pub fn runtime_libc() -> Option<&'static str> {
    if !cfg!(target_os = "linux") {
        None
    } else if cfg!(target_env = "gnu") {
        Some("gnu")
    } else if cfg!(target_feature = "crt-static") {
        Some("musl-static")
    } else {
        Some("musl")
    }
}

/// How the runtime itself was built: `debug` (with debug assertions) or `release`.
pub fn runtime_build() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

/// The name of the setting of the grace period of the end of the program (`PUY_SHUTDOWN_GRACE`;
/// `docs/spec/diagnostics.md` 4.9), which `TSignals.ShutdownGrace` changes.
pub const SHUTDOWN_GRACE_SETTING: &str = "shutdown-grace";

/// The grace period in milliseconds as `TSignals.ShutdownGrace` reads it: `High(Integer)` past
/// the range of `Integer` (as without a limit).
pub fn grace_millis(grace: std::time::Duration) -> i32 {
    i32::try_from(grace.as_millis()).unwrap_or(i32::MAX)
}

/// Lowercase hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(out, "{b:02x}").expect("writing to a String does not fail");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Unknown counts and counts past `Int64` are -1, as `TMemory` reads them.
    #[test]
    fn byte_count_of_unknown_and_large_values() {
        assert_eq!(byte_count(Some(42)), 42);
        assert_eq!(byte_count(None), -1);
        if usize::BITS == 64 {
            assert_eq!(byte_count(Some(usize::MAX)), -1);
        }
    }

    // The grace period is read in milliseconds, `High(Integer)` without a limit.
    #[test]
    fn grace_in_milliseconds() {
        assert_eq!(grace_millis(std::time::Duration::from_millis(250)), 250);
        assert_eq!(grace_millis(std::time::Duration::MAX), i32::MAX);
    }

    // Fingerprints are written in lowercase hex with two digits per byte.
    #[test]
    fn hex_pads_and_lowercases() {
        assert_eq!(hex(&[0x00, 0x0a, 0xff]), "000aff");
    }
}
