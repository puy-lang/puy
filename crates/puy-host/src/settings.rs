//! The table of the runtime settings the runtime read when it started (requirements §9.8;
//! `docs/design/logging.md` 7.2): for each setting, its name, its effective value and where the
//! value came from. The runtime builds it once and gives it to the isolates
//! (`IsolateConfig::settings`).

/// Where the value of a runtime setting came from (requirements §9.8, lowest priority first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingSource {
    /// The default of the runtime.
    Default,
    /// `[runtime]` of `puy.toml` or of inline metadata, or the value built into an executable
    /// (`docs/spec/packages.md` 2.2).
    Config,
    /// An environment variable (`PUY_…`).
    Environment,
    /// An argument of the `puy` command (`--stdout-buffering`, `puy test --seed`).
    Argument,
    /// Changed by the program through an API after the start (`TSignals.ShutdownGrace`); set
    /// only in the runtime information, never by the runtime when it starts.
    Api,
}

impl SettingSource {
    /// The name of the source in the runtime information (`default`, `config`, `environment`,
    /// `argument`, `api`).
    pub fn name(self) -> &'static str {
        match self {
            SettingSource::Default => "default",
            SettingSource::Config => "config",
            SettingSource::Environment => "environment",
            SettingSource::Argument => "argument",
            SettingSource::Api => "api",
        }
    }
}

/// One row of the table.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RuntimeSetting {
    /// The name of the setting (`stdout-buffering`; the form of the keys of `[runtime]`).
    pub name: String,
    /// The value the runtime uses, written as the setting takes it (`auto` resolved).
    pub value: String,
    pub source: SettingSource,
}

/// The runtime settings, in the order of their names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct RuntimeSettings {
    rows: Vec<RuntimeSetting>,
}

impl RuntimeSettings {
    pub fn new() -> RuntimeSettings {
        RuntimeSettings::default()
    }

    /// Sets the row of `name`, replacing the one it had.
    pub fn set(&mut self, name: &str, value: impl Into<String>, source: SettingSource) {
        let row = RuntimeSetting {
            name: name.to_string(),
            value: value.into(),
            source,
        };
        match self.rows.binary_search_by(|r| r.name.as_str().cmp(name)) {
            Ok(i) => self.rows[i] = row,
            Err(i) => self.rows.insert(i, row),
        }
    }

    /// The row of `name`, if the runtime read that setting.
    pub fn get(&self, name: &str) -> Option<&RuntimeSetting> {
        self.rows
            .binary_search_by(|r| r.name.as_str().cmp(name))
            .ok()
            .map(|i| &self.rows[i])
    }

    /// The rows in the order of their names.
    pub fn iter(&self) -> std::slice::Iter<'_, RuntimeSetting> {
        self.rows.iter()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The rows stay in the order of their names, and setting a name again replaces its row.
    #[test]
    fn rows_are_ordered_by_name_and_replaced() {
        let mut table = RuntimeSettings::new();
        table.set("shutdown-grace", "3000", SettingSource::Default);
        table.set("io-threads", "4", SettingSource::Environment);
        table.set("random-seed", "", SettingSource::Default);
        table.set("io-threads", "8", SettingSource::Argument);
        let rows: Vec<_> = table
            .iter()
            .map(|r| format!("{}={} ({})", r.name, r.value, r.source.name()))
            .collect();
        assert_eq!(
            rows,
            [
                "io-threads=8 (argument)",
                "random-seed= (default)",
                "shutdown-grace=3000 (default)"
            ]
        );
        assert_eq!(table.get("io-threads").map(|r| r.value.as_str()), Some("8"));
        assert_eq!(table.get("memory-limit"), None);
    }
}
