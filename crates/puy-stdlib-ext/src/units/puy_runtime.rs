//! The Rust part of `Puy.Runtime`, which reads the host and isolate memory usage and the runtime
//! information (`docs/spec/stdlib/Puy.Runtime/README.md` 5).

#[puy_ext::pascal_module(unit = "Puy.Runtime.Native")]
pub mod native {
    use puy_ext::prelude::*;

    use super::available;
    use puy_ext::byte_count as bytes;

    #[pascal_function]
    pub fn process_used(ctx: &mut CallCtx<'_>) -> i64 {
        bytes(ctx.host().memory.as_deref().and_then(|stats| stats.current()))
    }

    #[pascal_function]
    pub fn process_peak(ctx: &mut CallCtx<'_>) -> i64 {
        bytes(ctx.host().memory.as_deref().and_then(|stats| stats.peak()))
    }

    #[pascal_function]
    pub fn process_limit(ctx: &mut CallCtx<'_>) -> i64 {
        bytes(ctx.host().memory.as_deref().and_then(|stats| stats.limit()))
    }

    #[pascal_function]
    pub fn process_available(ctx: &mut CallCtx<'_>) -> i64 {
        ctx.host().memory.as_deref().map_or(-1, available)
    }

    #[pascal_function]
    pub fn isolate_used(ctx: &mut CallCtx<'_>) -> i64 {
        bytes(Some(ctx.isolate_memory().used))
    }

    #[pascal_function]
    pub fn isolate_peak(ctx: &mut CallCtx<'_>) -> i64 {
        bytes(Some(ctx.isolate_memory().peak))
    }

    #[pascal_function]
    pub fn isolate_limit(ctx: &mut CallCtx<'_>) -> i64 {
        bytes(ctx.isolate_memory().limit)
    }

    /// The version of Puy (the version of the workspace crates).
    #[pascal_function]
    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    #[pascal_function]
    pub fn reset_isolate_peak(ctx: &mut CallCtx<'_>) {
        ctx.reset_isolate_peak();
    }

    #[pascal_record(name = "TNativeMemoryTypeUsage")]
    pub struct MemoryTypeUsage {
        pub type_name: String,
        pub count: i64,
        pub bytes: i64,
    }

    /// A row of the table of the runtime settings. `Source` is the ordinal of
    /// `TRuntimeSettingSource`.
    #[pascal_record(name = "TNativeRuntimeSetting")]
    pub struct RuntimeSetting {
        pub name: String,
        pub value: String,
        pub source: i32,
    }

    /// The runtime information with its sections flattened; `Puy.Runtime` copies it into
    /// `TRuntimeSnapshot`.
    #[pascal_record(name = "TNativeRuntimeSnapshot")]
    pub struct RuntimeSnapshot {
        pub schema_version: i32,
        pub version: String,
        pub target: String,
        pub build: String,
        pub settings: Vec<RuntimeSetting>,
        pub tls_available: bool,
        pub tls_store: String,
        pub tls_added: Vec<String>,
        pub tls_excluded: Vec<String>,
        pub tls_blocklist_version: String,
        pub tls_blocklist_files: Vec<String>,
        pub process_memory_used: i64,
        pub process_memory_peak: i64,
        pub process_memory_limit: i64,
        pub process_isolates: i32,
        pub isolate_id: i64,
        pub isolate_memory_used: i64,
        pub isolate_memory_peak: i64,
        pub isolate_memory_limit: i64,
        pub isolate_tasks: i32,
        pub isolate_abandoned_operations: i64,
        pub log_level: String,
        pub log_format: String,
        pub log_output: String,
    }

    #[pascal_function]
    pub fn snapshot(ctx: &mut CallCtx<'_>) -> RuntimeSnapshot {
        super::snapshot(ctx.runtime_info())
    }

    #[pascal_function]
    pub fn snapshot_json(ctx: &mut CallCtx<'_>) -> String {
        ctx.runtime_info_json()
    }

    /// How the program was built; `Puy.Runtime` turns `Release` into `TBuildKind`.
    #[pascal_record(name = "TNativeBuildInfo")]
    pub struct BuildInfo {
        pub release: bool,
        pub package_name: String,
        pub package_version: String,
        pub program_name: String,
        pub toolchain_version: String,
        pub toolchain_commit: String,
        pub toolchain_dirty: bool,
    }

    #[pascal_function]
    pub fn build_info(ctx: &mut CallCtx<'_>) -> BuildInfo {
        let info = ctx.build_info();
        BuildInfo {
            release: info.release,
            package_name: info.package,
            package_version: info.package_version,
            program_name: info.program,
            toolchain_version: info.toolchain_version,
            toolchain_commit: info.toolchain_commit,
            toolchain_dirty: info.toolchain_dirty,
        }
    }

    /// The command that starts the running program again (`Os.self_command`), or an empty list
    /// without the OS information.
    #[pascal_function]
    pub fn self_command(ctx: &mut CallCtx<'_>) -> Result<Vec<String>, PasError> {
        match ctx.host().os.as_deref_mut() {
            Some(os) => os.self_command().map_err(PasError::from),
            None => Ok(Vec::new()),
        }
    }

    #[pascal_function]
    pub fn live_types(ctx: &mut CallCtx<'_>) -> Vec<MemoryTypeUsage> {
        let mut types = ctx.isolate_live_types();
        types.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.type_name.cmp(&b.type_name)));
        types
            .into_iter()
            .map(|usage| MemoryTypeUsage {
                type_name: usage.type_name,
                count: usage.count as i64,
                bytes: bytes(Some(usage.bytes)),
            })
            .collect()
    }
}

/// The ordinal of `source` in `TRuntimeSettingSource` (`rsDefault, rsConfig, rsEnvironment,
/// rsArgument, rsApi`).
fn source_ordinal(source: puy_ext::SettingSource) -> i32 {
    match source {
        puy_ext::SettingSource::Default => 0,
        puy_ext::SettingSource::Config => 1,
        puy_ext::SettingSource::Environment => 2,
        puy_ext::SettingSource::Argument => 3,
        puy_ext::SettingSource::Api => 4,
    }
}

fn snapshot(info: puy_ext::RuntimeInfo) -> native::RuntimeSnapshot {
    let isolate = info
        .isolate
        .expect("the runtime information collected for a call has the isolate that called");
    native::RuntimeSnapshot {
        schema_version: puy_ext::RUNTIME_INFO_SCHEMA_VERSION,
        version: info.runtime.version,
        target: info.runtime.target,
        build: info.runtime.build,
        settings: info
            .settings
            .iter()
            .map(|row| native::RuntimeSetting {
                name: row.name.clone(),
                value: row.value.clone(),
                source: source_ordinal(row.source),
            })
            .collect(),
        tls_available: info.tls.available,
        tls_store: info.tls.store,
        tls_added: info.tls.added,
        tls_excluded: info.tls.excluded,
        tls_blocklist_version: info.tls.blocklist_version,
        tls_blocklist_files: info.tls.blocklist_files,
        process_memory_used: info.process.memory_used,
        process_memory_peak: info.process.memory_peak,
        process_memory_limit: info.process.memory_limit,
        process_isolates: info.process.isolates,
        isolate_id: isolate.id,
        isolate_memory_used: isolate.memory_used,
        isolate_memory_peak: isolate.memory_peak,
        isolate_memory_limit: isolate.memory_limit,
        isolate_tasks: isolate.tasks,
        isolate_abandoned_operations: isolate.abandoned_operations,
        log_level: info.logging.level,
        log_format: info.logging.format,
        log_output: info.logging.output,
    }
}

pub(crate) fn available(stats: &dyn puy_ext::MemoryStats) -> i64 {
    let bytes = puy_ext::byte_count;
    let limit = bytes(stats.limit());
    let used = bytes(stats.current());
    if limit < 0 || used < 0 {
        return -1;
    }
    let reserve = i64::try_from(stats.reserve().unwrap_or(0)).unwrap_or(i64::MAX);
    (limit - reserve).saturating_sub(used).max(0)
}

#[cfg(test)]
mod tests {
    use puy_ext::MemoryStats;

    use super::available;

    struct Stats {
        current: Option<usize>,
        limit: Option<usize>,
        reserve: Option<usize>,
    }

    impl MemoryStats for Stats {
        fn current(&self) -> Option<usize> {
            self.current
        }

        fn peak(&self) -> Option<usize> {
            None
        }

        fn limit(&self) -> Option<usize> {
            self.limit
        }

        fn reserve(&self) -> Option<usize> {
            self.reserve
        }
    }

    // Available process memory uses the host's reserve and clamps the result at zero.
    #[test]
    fn available_with_reserve() {
        for (reserve, expected) in [(None, 60), (Some(10), 50), (Some(110), 0)] {
            let stats = Stats {
                current: Some(40),
                limit: Some(100),
                reserve,
            };
            assert_eq!(available(&stats), expected, "reserve = {reserve:?}");
        }
    }

    // A host may omit either input even if the other one is known.
    #[test]
    fn available_requires_limit_and_current() {
        for (current, limit) in [(None, Some(100)), (Some(40), None)] {
            let stats = Stats {
                current,
                limit,
                reserve: Some(10),
            };
            assert_eq!(available(&stats), -1, "current = {current:?}, limit = {limit:?}");
        }
    }
}
