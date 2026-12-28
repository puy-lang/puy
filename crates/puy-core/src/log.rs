//! The records of the log and their two forms (`docs/design/logging.md` 3.1, 5;
//! `docs/spec/tasks.md` 10): a line of text with the fields as `key=value`, or a line of JSON
//! (`puy.log/1`). The runtime warnings are records of the logger `puy.runtime`, so they take the
//! same form whether or not the program uses `Puy.Logging`. No I/O here: the isolate hands the
//! formatted record to the host's `LogSink`.

use std::fmt::Write as _;

use crate::diagnostics::codes;
use crate::diagnostics::json::{JsonWriter, json_string, write_json_escaped};

/// The logger of the runtime warnings (`docs/spec/tasks.md` 10).
pub const RUNTIME_LOGGER: &str = "puy.runtime";

/// The schema of a record in JSON.
pub const LOG_SCHEMA: &str = "puy.log/1";

/// The level of a record, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// The name in the settings and in JSON (`warn`).
    pub fn name(self) -> &'static str {
        match self {
            LogLevel::Trace => "trace",
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }

    /// The level of `name`, in any case.
    pub fn parse(name: &str) -> Option<LogLevel> {
        [
            LogLevel::Trace,
            LogLevel::Debug,
            LogLevel::Info,
            LogLevel::Warn,
            LogLevel::Error,
        ]
        .into_iter()
        .find(|l| l.name().eq_ignore_ascii_case(name))
    }

    /// The level of the ordinal `n` of `TLogLevel` (`llTrace` is 0).
    pub fn from_ordinal(n: i64) -> Option<LogLevel> {
        Some(match n {
            0 => LogLevel::Trace,
            1 => LogLevel::Debug,
            2 => LogLevel::Info,
            3 => LogLevel::Warn,
            4 => LogLevel::Error,
            _ => return None,
        })
    }

    /// The level in the text form: upper case, five characters wide (`WARN `).
    fn label(self) -> &'static str {
        match self {
            LogLevel::Trace => "TRACE",
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO ",
            LogLevel::Warn => "WARN ",
            LogLevel::Error => "ERROR",
        }
    }
}

/// What the setting of the levels takes, for the messages of a value that cannot be read.
pub const LOG_LEVELS_EXPECTED: &str = "expected a level (`trace`, `debug`, `info`, `warn` or `error`) and `name=level` items, separated by `,`";

/// The lowest level written, for all the loggers and for the names that start with a given name
/// (`PUY_LOG_LEVEL`; `docs/design/logging.md` 5.3): `warn,server=debug` writes `Warn` and above,
/// but `Debug` and above for `server` and the loggers under it (`server.db`). The longest name
/// that matches wins.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LogLevels {
    default: LogLevel,
    /// The names and their levels, in the order written (a name written again replaces its
    /// level in place).
    rules: Vec<(String, LogLevel)>,
}

impl Default for LogLevels {
    fn default() -> Self {
        LogLevels::new(LogLevel::Info)
    }
}

impl LogLevels {
    /// `level` for every logger.
    pub fn new(level: LogLevel) -> LogLevels {
        LogLevels {
            default: level,
            rules: Vec::new(),
        }
    }

    /// Reads the setting: items separated by `,`, each a level (for every logger) or
    /// `name=level`; spaces around an item are ignored. `None`: it cannot be read (an empty
    /// setting or item, an unknown level, an empty name or a name with an empty part).
    pub fn parse(spec: &str) -> Option<LogLevels> {
        let mut levels = LogLevels::default();
        for item in spec.split(',') {
            let item = item.trim();
            match item.split_once('=') {
                None => levels.default = LogLevel::parse(item)?,
                Some((name, level)) => {
                    let name = name.trim();
                    let level = LogLevel::parse(level.trim())?;
                    if name.split('.').any(str::is_empty) {
                        return None;
                    }
                    match levels.rules.iter_mut().find(|(n, _)| n == name) {
                        Some(rule) => rule.1 = level,
                        None => levels.rules.push((name.to_string(), level)),
                    }
                }
            }
        }
        Some(levels)
    }

    /// The lowest level written for the logger `logger`.
    pub fn level_for(&self, logger: &str) -> LogLevel {
        self.rules
            .iter()
            .filter(|(name, _)| {
                logger == name
                    || logger
                        .strip_prefix(name.as_str())
                        .is_some_and(|rest| rest.starts_with('.'))
            })
            .max_by_key(|(name, _)| name.len())
            .map_or(self.default, |&(_, level)| level)
    }

    /// Whether a record of `level` of the logger `logger` is written.
    pub fn enabled(&self, level: LogLevel, logger: &str) -> bool {
        level >= self.level_for(logger)
    }
}

/// The setting as the runtime uses it: the level for every logger first, then the names
/// (`warn,server=debug`).
impl std::fmt::Display for LogLevels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.default.name())?;
        for (name, level) in &self.rules {
            write!(f, ",{name}={}", level.name())?;
        }
        Ok(())
    }
}

/// The form the records are written in (`PUY_LOG_FORMAT`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LogFormat {
    /// A line of text with the fields as `key=value` (`docs/design/logging.md` 5.1).
    #[default]
    Text,
    /// A line of JSON (`puy.log/1`; 5.2).
    Json,
}

impl LogFormat {
    pub fn name(self) -> &'static str {
        match self {
            LogFormat::Text => "text",
            LogFormat::Json => "json",
        }
    }

    /// `text` / `json`.
    pub fn parse(name: &str) -> Option<LogFormat> {
        match name {
            "text" => Some(LogFormat::Text),
            "json" => Some(LogFormat::Json),
            _ => None,
        }
    }
}

/// How the time of a record is written (`PUY_LOG_TIME`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LogTime {
    /// RFC 3339 in UTC, with milliseconds and `Z`.
    #[default]
    Utc,
    /// RFC 3339 in local time, with the offset.
    Local,
    /// Not written (the cases of the implementation's tests).
    None,
}

impl LogTime {
    pub fn name(self) -> &'static str {
        match self {
            LogTime::Utc => "utc",
            LogTime::Local => "local",
            LogTime::None => "none",
        }
    }

    /// `utc` / `local` / `none`.
    pub fn parse(name: &str) -> Option<LogTime> {
        match name {
            "utc" => Some(LogTime::Utc),
            "local" => Some(LogTime::Local),
            "none" => Some(LogTime::None),
            _ => None,
        }
    }
}

/// The runtime warnings turned off (`PUY_RUNTIME_WARNINGS`; `docs/spec/tasks.md` 10.0): all are
/// on unless the setting turns them off by name (`tls-verification-disabled=off`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct RuntimeWarnings {
    /// A bit for each warning off, by its place in `RUNTIME_WARNINGS`.
    off: u32,
}

// Each runtime warning has a bit of `RuntimeWarnings::off`
const _: () = assert!(codes::RUNTIME_WARNINGS.len() <= u32::BITS as usize);

/// What the setting of the runtime warnings takes, for the messages of a value that cannot be
/// read.
pub const RUNTIME_WARNINGS_EXPECTED: &str =
    "expected `name=on` and `name=off` items, separated by `,`";

/// Why a setting of the runtime warnings cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeWarningsError {
    /// An item is not `name=on` or `name=off` (`RUNTIME_WARNINGS_EXPECTED`).
    Form,
    /// The name of an item is not that of a runtime warning.
    Unknown(String),
}

impl RuntimeWarnings {
    /// The place of the warning named `name` in `RUNTIME_WARNINGS`.
    fn index(name: &str) -> Option<usize> {
        codes::RUNTIME_WARNINGS
            .iter()
            .position(|&c| codes::warning_name(c) == Some(name))
    }

    /// Reads the setting: `name=on` and `name=off` items separated by `,`, with the names of
    /// the runtime warnings as written; spaces around an item and its parts are ignored, and a
    /// name written again takes the later value. An empty setting turns nothing off.
    pub fn parse(spec: &str) -> Result<RuntimeWarnings, RuntimeWarningsError> {
        let mut warnings = RuntimeWarnings::default();
        if spec.trim().is_empty() {
            return Ok(warnings);
        }
        for item in spec.split(',') {
            let (name, state) = item.split_once('=').ok_or(RuntimeWarningsError::Form)?;
            let (name, state) = (name.trim(), state.trim());
            let on = match state {
                "on" => true,
                "off" => false,
                _ => return Err(RuntimeWarningsError::Form),
            };
            if name.is_empty() {
                return Err(RuntimeWarningsError::Form);
            }
            let index = RuntimeWarnings::index(name)
                .ok_or_else(|| RuntimeWarningsError::Unknown(name.to_string()))?;
            if on {
                warnings.off &= !(1 << index);
            } else {
                warnings.off |= 1 << index;
            }
        }
        Ok(warnings)
    }

    /// Whether the runtime warning named `name` is given.
    pub fn enabled(self, name: &str) -> bool {
        RuntimeWarnings::index(name).is_none_or(|index| self.off & (1 << index) == 0)
    }

    /// Whether the runtime warning `code` is given, without looking its name up (a code that is
    /// not a runtime warning is).
    pub fn enabled_code(self, code: crate::diagnostics::Code) -> bool {
        codes::RUNTIME_WARNINGS
            .iter()
            .position(|&c| c == code)
            .is_none_or(|index| self.off & (1 << index) == 0)
    }
}

/// The setting as the runtime uses it: the warnings off, in the order of their codes
/// (`isolate-still-running=off,tls-verification-disabled=off`); empty when all are on.
impl std::fmt::Display for RuntimeWarnings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut first = true;
        for (index, &code) in codes::RUNTIME_WARNINGS.iter().enumerate() {
            if self.off & (1 << index) != 0 {
                if !first {
                    f.write_str(",")?;
                }
                first = false;
                let name = codes::warning_name(code).expect("a runtime warning has a name");
                write!(f, "{name}=off")?;
            }
        }
        Ok(())
    }
}

/// The settings of the log an isolate formats its records with (`IsolateConfig::log`). Where the
/// records go is the host's (`HostSet::log`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct LogConfig {
    pub levels: LogLevels,
    pub format: LogFormat,
    pub time: LogTime,
    /// The runtime warnings turned off (they are records of `puy.runtime` at `Warn`).
    pub warnings: RuntimeWarnings,
}

/// The time of a record: the program's clock in UNIX nanoseconds, and the offset of local time
/// in seconds east of UTC (`None`: written in UTC with `Z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogTimestamp {
    pub unix_nanos: i64,
    pub offset: Option<i32>,
}

impl LogTimestamp {
    /// The instant `unix_nanos` written in UTC.
    pub fn utc(unix_nanos: i64) -> LogTimestamp {
        LogTimestamp {
            unix_nanos,
            offset: None,
        }
    }

    /// RFC 3339 with milliseconds: `2026-12-01T10:00:00.123Z`, or `2026-12-01T19:00:00.123+09:00`
    /// with an offset.
    pub fn rfc3339(&self) -> String {
        let offset = self.offset.unwrap_or(0);
        let ms = self
            .unix_nanos
            .div_euclid(1_000_000)
            .saturating_add(i64::from(offset) * 1000);
        let (y, mo, d) = civil_from_days(ms.div_euclid(86_400_000));
        let in_day = ms.rem_euclid(86_400_000);
        let (h, mi, s, milli) = (
            in_day / 3_600_000,
            in_day / 60_000 % 60,
            in_day / 1000 % 60,
            in_day % 1000,
        );
        let mut out = format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{milli:03}");
        match self.offset {
            None => out.push('Z'),
            Some(o) => {
                let sign = if o < 0 { '-' } else { '+' };
                let a = o.unsigned_abs();
                write!(out, "{sign}{:02}:{:02}", a / 3600, a / 60 % 60)
                    .expect("writing to a String does not fail");
            }
        }
        out
    }
}

/// The date of the day `days` after 1970-01-01 in the proleptic Gregorian calendar: the year, the
/// month (1–12) and the day (1–31). Counts in eras of 400 years that start on March 1, so that
/// the leap day is the last day of a year of the era.
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    // 0000-03-01 is 719468 days before 1970-01-01
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // The month counted from March (0) to February (11)
    let m = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The value of a field of a record.
#[derive(Debug, Clone, PartialEq)]
pub enum LogValue {
    Null,
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
    /// Fields under the key: an object in JSON, `key.inner=…` in text.
    Group(Vec<LogField>),
    /// JSON written already (a stack trace, an exception): written as is in JSON and left out of
    /// the text line (the text shows it in the record's trailing lines).
    Json(String),
    /// The elements of an array or a set: an array in JSON, `[a,b]` in text.
    Array(Vec<LogValue>),
    /// A value with a text of its own and JSON written already (an exception: `Class: message`
    /// in text, the object of `puy.exception/1` without `schema` in JSON).
    Shown {
        text: String,
        json: String,
    },
}

/// A field of a record.
#[derive(Debug, Clone, PartialEq)]
pub struct LogField {
    pub key: String,
    pub value: LogValue,
}

impl LogField {
    pub fn new(key: impl Into<String>, value: LogValue) -> LogField {
        LogField {
            key: key.into(),
            value,
        }
    }
}

/// The fixed keys of `puy.log/1`, in the order they are written.
const DEFAULT_JSON_KEYS: [&str; 7] = [
    "schema", "time", "level", "logger", "msg", "task", "isolate",
];

/// One record of the log (`docs/design/logging.md` 3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct LogRecord {
    /// `None`: not written (`PUY_LOG_TIME=none`, or the isolate has no clock).
    pub time: Option<LogTimestamp>,
    pub level: LogLevel,
    /// The name of the logger (`''`: the default logger).
    pub logger: String,
    pub message: String,
    /// The task's number (in the order the tasks started; the program task is 0).
    pub task: u64,
    /// The isolate's number (the root is 0).
    pub isolate: u64,
    pub fields: Vec<LogField>,
    /// The lines the text form writes after the first (a stack trace), each indented and ending
    /// with a newline.
    pub trailer: String,
}

impl LogRecord {
    /// The record in `format`, ending with a newline.
    pub fn render(&self, format: LogFormat) -> String {
        match format {
            LogFormat::Text => self.to_text(),
            LogFormat::Json => self.to_json(),
        }
    }

    /// Text (`docs/design/logging.md` 5.1): `time LEVEL logger: message key=value…`, `task` and
    /// `isolate` after the fields when they are not 0, then the trailing lines.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        if let Some(t) = &self.time {
            out.push_str(&t.rfc3339());
            out.push(' ');
        }
        out.push_str(self.level.label());
        out.push(' ');
        if !self.logger.is_empty() {
            out.push_str(&self.logger);
            out.push_str(": ");
        }
        push_message(&mut out, &self.message);
        for f in &self.fields {
            text_field(&mut out, "", f);
        }
        if self.task != 0 {
            write!(out, " task={}", self.task).expect("writing to a String does not fail");
        }
        if self.isolate != 0 {
            write!(out, " isolate={}", self.isolate).expect("writing to a String does not fail");
        }
        out.push('\n');
        out.push_str(&self.trailer);
        out
    }

    /// One line of JSON (`puy.log/1`; `docs/design/logging.md` 5.2), ending with a newline.
    pub fn to_json(&self) -> String {
        let mut out = self.to_json_object();
        out.push('\n');
        out
    }

    /// The JSON object without the line ending: the fixed keys, then the fields in their order.
    /// Without a time there is no `time`.
    pub(crate) fn to_json_object(&self) -> String {
        self.to_json_object_with_keys(DEFAULT_JSON_KEYS, self.level.name())
    }

    /// The JSON object with the keys and level name chosen by a Pascal handler.
    /// An empty key omits a member; an empty level name uses the default name.
    pub(crate) fn to_json_object_with_keys(&self, keys: [&str; 7], level_name: &str) -> String {
        let [schema, time, level, logger, message, task, isolate] = keys;
        let mut w = JsonWriter::new();
        w.begin_object();
        if !schema.is_empty() {
            w.field_string(schema, LOG_SCHEMA);
        }
        if !time.is_empty()
            && let Some(t) = &self.time
        {
            w.field_string(time, &t.rfc3339());
        }
        let level_name = if level_name.is_empty() {
            self.level.name()
        } else {
            level_name
        };
        for (key, value) in [
            (level, level_name),
            (logger, &self.logger),
            (message, &self.message),
        ] {
            if !key.is_empty() {
                w.field_string(key, value);
            }
        }
        for (key, value) in [(task, self.task), (isolate, self.isolate)] {
            if !key.is_empty() {
                w.field_number(key, value);
            }
        }
        for f in &self.fields {
            if !f.key.is_empty() && keys.contains(&f.key.as_str()) {
                json_field(&mut w, &format!("fields.{}", f.key), &f.value);
            } else {
                json_field(&mut w, &f.key, &f.value);
            }
        }
        w.end_object();
        w.finish()
    }
}

/// The message on the text line: a control character escaped as in JSON, so that the record
/// stays on its line.
pub(crate) fn push_message(out: &mut String, message: &str) {
    for c in message.chars() {
        if c.is_control() {
            write_json_escaped(out, c.encode_utf8(&mut [0; 4]))
                .expect("writing to a String does not fail");
        } else {
            out.push(c);
        }
    }
}

/// ` key=value` on the text line, the key after `prefix` (`http.` in a group).
pub(crate) fn text_field(out: &mut String, prefix: &str, f: &LogField) {
    let key = format!("{prefix}{}", f.key);
    let value = match &f.value {
        LogValue::Json(_) => return,
        LogValue::Group(fields) => {
            let inner = format!("{key}.");
            for g in fields {
                text_field(out, &inner, g);
            }
            return;
        }
        LogValue::Str(s) => text_value(s),
        v => text_value(&plain_text(v)),
    };
    write!(out, " {key}={value}").expect("writing to a String does not fail");
}

/// A value on the text line before it is quoted: an array as its elements' texts in `[` `]`,
/// separated by `,`.
fn plain_text(v: &LogValue) -> String {
    match v {
        LogValue::Null => "null".to_string(),
        LogValue::Bool(b) => b.to_string(),
        LogValue::Int(n) => n.to_string(),
        LogValue::UInt(n) => n.to_string(),
        LogValue::Float(x) => float_text(*x),
        LogValue::Str(s) => s.clone(),
        LogValue::Shown { text, .. } => text.clone(),
        LogValue::Array(items) => {
            let items: Vec<String> = items.iter().map(plain_text).collect();
            format!("[{}]", items.join(","))
        }
        // Not in an array; a group's fields are written as fields of their own
        LogValue::Group(_) | LogValue::Json(_) => String::new(),
    }
}

/// A string value on the text line: as is, or quoted and escaped as in JSON when it is empty or
/// has a space, `=`, `"` or a control character.
fn text_value(s: &str) -> String {
    if s.is_empty()
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '=' || c == '"')
    {
        json_string(s)
    } else {
        s.to_string()
    }
}

/// A real number: the shortest text that reads back as the same value; NaN and the infinities
/// by name.
fn float_text(x: f64) -> String {
    if x.is_nan() {
        "NaN".to_string()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else {
        x.to_string()
    }
}

/// `key: value` in JSON.
pub(crate) fn json_field(w: &mut JsonWriter, key: &str, value: &LogValue) {
    match value {
        LogValue::Null => w.field_null(key),
        LogValue::Bool(b) => w.field_bool(key, *b),
        LogValue::Int(n) => w.field_number(key, n),
        LogValue::UInt(n) => w.field_number(key, n),
        LogValue::Float(x) if x.is_finite() => w.field_number(key, x),
        LogValue::Float(x) => w.field_string(key, &float_text(*x)),
        LogValue::Str(s) => w.field_string(key, s),
        LogValue::Json(raw) | LogValue::Shown { json: raw, .. } => w.field_raw(key, raw),
        LogValue::Array(items) => {
            w.field_array(key);
            for v in items {
                json_value(w, v);
            }
            w.end_array().end_field()
        }
        LogValue::Group(fields) => {
            w.field_object(key);
            for f in fields {
                json_field(w, &f.key, &f.value);
            }
            w.end_object().end_field()
        }
    };
}

/// An element of an array in JSON.
fn json_value(w: &mut JsonWriter, value: &LogValue) {
    match value {
        LogValue::Null => w.null(),
        LogValue::Bool(b) => w.bool(*b),
        LogValue::Int(n) => w.number(n),
        LogValue::UInt(n) => w.number(n),
        LogValue::Float(x) if x.is_finite() => w.number(x),
        LogValue::Float(x) => w.string(&float_text(*x)),
        LogValue::Str(s) => w.string(s),
        LogValue::Json(raw) | LogValue::Shown { json: raw, .. } => w.raw(raw),
        LogValue::Array(items) => {
            w.begin_array();
            for v in items {
                json_value(w, v);
            }
            w.end_array()
        }
        LogValue::Group(fields) => {
            w.begin_object();
            for f in fields {
                json_field(w, &f.key, &f.value);
            }
            w.end_object()
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record of the logger `server.db` at 2026-12-01T10:00:00.123Z with `fields`.
    fn record(fields: Vec<LogField>) -> LogRecord {
        LogRecord {
            time: Some(LogTimestamp {
                unix_nanos: 1_796_119_200_123_456_789,
                offset: None,
            }),
            level: LogLevel::Info,
            logger: "server.db".to_string(),
            message: "user logged in".to_string(),
            task: 0,
            isolate: 0,
            fields,
            trailer: String::new(),
        }
    }

    // The time in UTC with milliseconds and `Z`, or in local time with the offset; the days
    // around the leap day and before 1970 fall on their dates.
    #[test]
    fn timestamps_are_rfc3339() {
        for (idx, (nanos, offset, text)) in [
            (1_796_119_200_123_456_789, None, "2026-12-01T10:00:00.123Z"),
            (
                1_796_119_200_123_456_789,
                Some(9 * 3600),
                "2026-12-01T19:00:00.123+09:00",
            ),
            (
                1_796_119_200_000_000_000,
                Some(-(3 * 3600 + 30 * 60)),
                "2026-12-01T06:30:00.000-03:30",
            ),
            (0, Some(0), "1970-01-01T00:00:00.000+00:00"),
            (-1, None, "1969-12-31T23:59:59.999Z"),
            (951_782_400_000_000_000, None, "2000-02-29T00:00:00.000Z"),
            (951_868_800_000_000_000, None, "2000-03-01T00:00:00.000Z"),
            (-2_203_891_200_000_000_000, None, "1900-03-01T00:00:00.000Z"),
        ]
        .into_iter()
        .enumerate()
        {
            let t = LogTimestamp {
                unix_nanos: nanos,
                offset,
            };
            assert_eq!(t.rfc3339(), text, "{idx}");
        }
    }

    // The text line: the time, the level five wide, the logger, the message and the fields;
    // values with spaces, `=`, `"` or nothing are quoted, and a group joins its keys with `.`.
    #[test]
    fn text_writes_fields_as_key_value() {
        let r = record(vec![
            LogField::new("user", LogValue::Str("alice".into())),
            LogField::new("id", LogValue::Int(-42)),
            LogField::new("ok", LogValue::Bool(true)),
            LogField::new("ms", LogValue::Float(3.25)),
            LogField::new("note", LogValue::Str("a b".into())),
            LogField::new("eq", LogValue::Str("x=y".into())),
            LogField::new("quote", LogValue::Str("say \"hi\"\n".into())),
            LogField::new("empty", LogValue::Str(String::new())),
            LogField::new("none", LogValue::Null),
            LogField::new("nan", LogValue::Float(f64::NAN)),
            LogField::new(
                "http",
                LogValue::Group(vec![
                    LogField::new("method", LogValue::Str("GET".into())),
                    LogField::new("status", LogValue::UInt(500)),
                ]),
            ),
            LogField::new("stack", LogValue::Json("[]".into())),
        ]);
        assert_eq!(
            r.to_text(),
            "2026-12-01T10:00:00.123Z INFO  server.db: user logged in user=alice id=-42 ok=true ms=3.25 note=\"a b\" eq=\"x=y\" quote=\"say \\\"hi\\\"\\n\" empty=\"\" none=null nan=NaN http.method=GET http.status=500\n"
        );
    }

    // Without a time, a logger and a task or isolate of 0, the line starts with the level and
    // has none of them; a task or isolate other than 0 follows the fields, then the trailing
    // lines; a new line in the message is escaped.
    #[test]
    fn text_leaves_out_what_is_not_there() {
        let mut r = record(Vec::new());
        r.time = None;
        r.level = LogLevel::Error;
        r.logger = String::new();
        r.message = "line one\nline two".to_string();
        assert_eq!(r.to_text(), "ERROR line one\\nline two\n");
        r.task = 3;
        r.isolate = 1;
        r.fields = vec![LogField::new("k", LogValue::Str("v".into()))];
        r.trailer = "  at A.B (a.pas:1)\n".to_string();
        assert_eq!(
            r.to_text(),
            "ERROR line one\\nline two k=v task=3 isolate=1\n  at A.B (a.pas:1)\n"
        );
    }

    // JSON: the fixed keys first, then the fields in their order; a field named like a fixed key
    // gets `fields.`, a group is an object, raw JSON is written as is, NaN is a string, and
    // without a time there is no `time`.
    #[test]
    fn json_writes_one_line_of_puy_log() {
        let mut r = record(vec![
            LogField::new("user", LogValue::Str("alice".into())),
            LogField::new("level", LogValue::Int(1)),
            LogField::new(
                "http",
                LogValue::Group(vec![LogField::new("status", LogValue::UInt(500))]),
            ),
            LogField::new("stack", LogValue::Json("[{\"function\":\"A\"}]".into())),
            LogField::new("x", LogValue::Float(f64::INFINITY)),
            LogField::new("y", LogValue::Float(0.5)),
        ]);
        r.task = 2;
        assert_eq!(
            r.to_json(),
            "{\"schema\":\"puy.log/1\",\"time\":\"2026-12-01T10:00:00.123Z\",\"level\":\"info\",\"logger\":\"server.db\",\"msg\":\"user logged in\",\"task\":2,\"isolate\":0,\"user\":\"alice\",\"fields.level\":1,\"http\":{\"status\":500},\"stack\":[{\"function\":\"A\"}],\"x\":\"Infinity\",\"y\":0.5}\n"
        );
        r.time = None;
        r.fields.clear();
        assert_eq!(
            r.render(LogFormat::Json),
            "{\"schema\":\"puy.log/1\",\"level\":\"info\",\"logger\":\"server.db\",\"msg\":\"user logged in\",\"task\":2,\"isolate\":0}\n"
        );
    }

    // The levels: one for all the loggers, and one for a name and the names under it; the
    // longest name that matches wins, and `server` does not match `serverx`.
    #[test]
    fn levels_match_names_and_the_names_under_them() {
        let levels = LogLevels::parse("warn, server=debug,server.db=TRACE").unwrap();
        for (idx, (logger, level)) in [
            ("", LogLevel::Warn),
            ("puy.runtime", LogLevel::Warn),
            ("server", LogLevel::Debug),
            ("server.http", LogLevel::Debug),
            ("server.db", LogLevel::Trace),
            ("server.db.pool", LogLevel::Trace),
            ("serverx", LogLevel::Warn),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(levels.level_for(logger), level, "{idx}");
        }
        assert!(levels.enabled(LogLevel::Error, "x"));
        assert!(!levels.enabled(LogLevel::Info, "x"));
        assert_eq!(levels.to_string(), "warn,server=debug,server.db=trace");
        // A name without a level for all keeps `info`; a name written again keeps its place
        let levels = LogLevels::parse("a=error,b=warn,a=debug").unwrap();
        assert_eq!(levels.to_string(), "info,a=debug,b=warn");
    }

    // A setting that cannot be read: empty, an unknown level, an item without a name or a name
    // with an empty part.
    #[test]
    fn unreadable_levels_are_refused() {
        for (idx, spec) in [
            "",
            "loud",
            "info,",
            "=debug",
            "a.=debug",
            "a..b=info",
            "a=",
            "a=b=c",
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(LogLevels::parse(spec), None, "{idx}: {spec}");
        }
    }

    // The setting of the runtime warnings turns them off by name, the later item winning; it is
    // written back with the warnings off in the order of their codes (docs/spec/tasks.md 10.0).
    #[test]
    fn runtime_warnings_setting() {
        for (idx, (spec, shown)) in [
            ("", ""),
            ("  ", ""),
            ("long-host-operation=on", ""),
            (
                "tls-verification-disabled=off, isolate-still-running = off",
                "isolate-still-running=off,tls-verification-disabled=off",
            ),
            ("log-handler-failed=off,log-handler-failed=on", ""),
            (
                "invalid-package-translation=on,invalid-package-translation=off",
                "invalid-package-translation=off",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let w = RuntimeWarnings::parse(spec).unwrap_or_else(|e| panic!("{idx}: {e:?}"));
            assert_eq!(w.to_string(), shown, "{idx}");
        }
        let w = RuntimeWarnings::parse("unretrieved-task-exception=off").expect("valid");
        assert!(!w.enabled("unretrieved-task-exception"));
        assert!(w.enabled("unretrieved-isolate-exception"));
        assert!(!w.enabled_code(crate::diagnostics::Code::W(30)));
        assert!(w.enabled_code(crate::diagnostics::Code::W(32)));
    }

    // Items that are not `name=on` / `name=off`, and names that are not those of runtime
    // warnings as written (compile-time warnings, another case), cannot be read.
    #[test]
    fn runtime_warnings_setting_errors() {
        for (idx, (spec, error)) in [
            ("long-host-operation", RuntimeWarningsError::Form),
            ("long-host-operation=OFF", RuntimeWarningsError::Form),
            ("long-host-operation=error", RuntimeWarningsError::Form),
            ("=off", RuntimeWarningsError::Form),
            ("long-host-operation=off,", RuntimeWarningsError::Form),
            (
                "unused-variable=off",
                RuntimeWarningsError::Unknown("unused-variable".into()),
            ),
            (
                "Long-Host-Operation=off",
                RuntimeWarningsError::Unknown("Long-Host-Operation".into()),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(RuntimeWarnings::parse(spec), Err(error), "{idx}");
        }
    }
}
