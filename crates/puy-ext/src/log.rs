//! The records of the log an extension writes (`docs/spec/extensions.md` 5.10): typed values under
//! keys, which the settings of the program write as text or as JSON.

/// The level of a record, lowest first: `TLogLevel` of `Puy.Logging`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// The value of a field.
#[derive(Debug, Clone, PartialEq)]
pub enum LogValue {
    Null,
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
    /// Fields under the key: an object in JSON, `key.inner=…` in text.
    Group(LogFields),
}

/// A typed value under a key.
#[derive(Debug, Clone, PartialEq)]
pub struct LogField {
    pub key: String,
    pub value: LogValue,
}

/// The fields of a record or of a group.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogFields(pub Vec<LogField>);

impl LogFields {
    /// No fields.
    pub fn new() -> LogFields {
        LogFields::default()
    }

    /// The fields with `value` under `key` after them.
    pub fn field(mut self, key: impl Into<String>, value: impl Into<LogValue>) -> LogFields {
        self.0.push(LogField {
            key: key.into(),
            value: value.into(),
        });
        self
    }

    /// The fields with a group under `key` after them.
    pub fn group(self, key: impl Into<String>, fields: LogFields) -> LogFields {
        self.field(key, LogValue::Group(fields))
    }
}

/// A record of the log, for [`CallCtx::log`](crate::CallCtx::log). Values go in fields rather than
/// into the message, which stays the same for the same event.
///
/// ```
/// use puy_ext::{LogFields, LogRecord};
///
/// let record = LogRecord::warn("acme.sensor", "retrying")
///     .field("port", 3)
///     .field("host", "localhost")
///     .group("timing", LogFields::new().field("ms", 12.5));
/// assert_eq!(record.fields.0.len(), 3);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct LogRecord {
    pub level: LogLevel,
    /// The name of the logger, which the levels are set by (`acme.sensor`).
    pub logger: String,
    pub message: String,
    pub fields: LogFields,
}

impl LogRecord {
    /// A record without fields.
    pub fn new(
        level: LogLevel,
        logger: impl Into<String>,
        message: impl Into<String>,
    ) -> LogRecord {
        LogRecord {
            level,
            logger: logger.into(),
            message: message.into(),
            fields: LogFields::new(),
        }
    }

    pub fn trace(logger: impl Into<String>, message: impl Into<String>) -> LogRecord {
        LogRecord::new(LogLevel::Trace, logger, message)
    }

    pub fn debug(logger: impl Into<String>, message: impl Into<String>) -> LogRecord {
        LogRecord::new(LogLevel::Debug, logger, message)
    }

    pub fn info(logger: impl Into<String>, message: impl Into<String>) -> LogRecord {
        LogRecord::new(LogLevel::Info, logger, message)
    }

    pub fn warn(logger: impl Into<String>, message: impl Into<String>) -> LogRecord {
        LogRecord::new(LogLevel::Warn, logger, message)
    }

    pub fn error(logger: impl Into<String>, message: impl Into<String>) -> LogRecord {
        LogRecord::new(LogLevel::Error, logger, message)
    }

    /// The record with `value` under `key` after its fields.
    pub fn field(mut self, key: impl Into<String>, value: impl Into<LogValue>) -> LogRecord {
        self.fields = self.fields.field(key, value);
        self
    }

    /// The record with a group of fields under `key` after its fields.
    pub fn group(self, key: impl Into<String>, fields: LogFields) -> LogRecord {
        self.field(key, LogValue::Group(fields))
    }
}

macro_rules! log_value {
    ($($t:ty => $kind:ident($as:ty)),* $(,)?) => {$(
        impl From<$t> for LogValue {
            fn from(v: $t) -> LogValue {
                LogValue::$kind(<$as>::from(v))
            }
        }
    )*};
}
log_value!(
    bool => Bool(bool),
    i8 => Int(i64), i16 => Int(i64), i32 => Int(i64), i64 => Int(i64),
    u8 => UInt(u64), u16 => UInt(u64), u32 => UInt(u64), u64 => UInt(u64),
    f64 => Float(f64),
    String => Str(String), &str => Str(String),
);

/// The shortest decimal that reads back as the `f32`, as `Puy.Logging` writes a `Single` (0.1, not
/// 0.10000000149011612).
impl From<f32> for LogValue {
    fn from(v: f32) -> LogValue {
        LogValue::Float(v.to_string().parse().unwrap_or(f64::from(v)))
    }
}

impl<T: Into<LogValue>> From<Option<T>> for LogValue {
    fn from(v: Option<T>) -> LogValue {
        v.map_or(LogValue::Null, Into::into)
    }
}
