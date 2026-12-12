#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod parse;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;

/// The deepest nesting of tables and arrays, the top-level table included.
pub const MAX_DEPTH: usize = 512;

/// Parses `source` as a TOML 1.0 document. A byte order mark at the start is skipped.
pub fn parse(source: &str) -> Result<Table, Error> {
    parse::parse(source)
}

/// A value with the byte offset in the source where it starts (for a table made by a header,
/// the offset of its first key).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub value: Value,
    pub offset: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    Datetime(Datetime),
    Array(Array),
    Table(Table),
}

impl Value {
    /// The kind of the value as messages name it (`a string`, `an integer`, ...).
    pub fn kind_name(&self) -> &'static str {
        match self {
            Value::String(_) => "a string",
            Value::Integer(_) => "an integer",
            Value::Float(_) => "a float",
            Value::Boolean(_) => "a boolean",
            Value::Datetime(d) => match d.kind() {
                DatetimeKind::OffsetDatetime => "an offset date-time",
                DatetimeKind::LocalDatetime => "a local date-time",
                DatetimeKind::LocalDate => "a local date",
                DatetimeKind::LocalTime => "a local time",
            },
            Value::Array(_) => "an array",
            Value::Table(_) => "a table",
        }
    }
}

/// An array: values written in brackets, or the tables of an array of tables (`[[name]]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Array {
    items: Vec<Item>,
    of_tables: bool,
}

impl Array {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Whether the array was made by `[[name]]` headers (an array of tables).
    pub fn is_array_of_tables(&self) -> bool {
        self.of_tables
    }
}

/// How a table came to be (the rules of TOML 1.0 on defining a table twice depend on it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Root,
    /// Made as a parent of a header (`a` of `[a.b]`); a header may still define it
    Implicit,
    /// Defined by a `[name]` header
    Header,
    /// Made by a dotted key (`a` of `a.b = 1`)
    Dotted,
    /// Written in braces (or made by a dotted key inside them)
    Inline,
    /// An element of an array of tables
    ArrayElement,
}

/// A table: its keys in the order of the input.
#[derive(Clone, Debug)]
pub struct Table {
    entries: Vec<(String, Item)>,
    /// The byte range of each entry's key where the table first got it (the last part of a
    /// dotted key or header; the quotes of a quoted key included)
    key_ranges: Vec<Range<usize>>,
    index: HashMap<String, usize>,
    pub(crate) origin: Origin,
}

impl PartialEq for Table {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries && self.is_inline() == other.is_inline()
    }
}

impl Table {
    pub(crate) fn new(origin: Origin) -> Self {
        Table {
            entries: Vec::new(),
            key_ranges: Vec::new(),
            index: HashMap::new(),
            origin,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether the table was written in braces (`{ a = 1 }`), or is inside one.
    pub fn is_inline(&self) -> bool {
        self.origin == Origin::Inline
    }

    pub fn get(&self, key: &str) -> Option<&Item> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    /// The byte range in the source of the key of `key` (its last part in a dotted key or a
    /// header, where the table first got it; the quotes of a quoted key included).
    pub fn key_range(&self, key: &str) -> Option<Range<usize>> {
        self.index.get(key).map(|&i| self.key_ranges[i].clone())
    }

    /// The keys and their values in the order of the input.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Item)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub(crate) fn position(&self, key: &str) -> Option<usize> {
        self.index.get(key).copied()
    }

    pub(crate) fn entry_mut(&mut self, i: usize) -> &mut Item {
        &mut self.entries[i].1
    }

    /// Adds a key that is not in the table, and returns its index.
    pub(crate) fn push(&mut self, key: String, key_range: Range<usize>, item: Item) -> usize {
        let i = self.entries.len();
        self.index.insert(key.clone(), i);
        self.entries.push((key, item));
        self.key_ranges.push(key_range);
        i
    }

    pub(crate) fn entries_mut(&mut self) -> impl Iterator<Item = &mut Item> {
        self.entries.iter_mut().map(|(_, v)| v)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatetimeKind {
    OffsetDatetime,
    LocalDatetime,
    LocalDate,
    LocalTime,
}

/// A date-time of TOML (RFC 3339): a date, a time or both, the offset only with both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Datetime {
    pub date: Option<Date>,
    pub time: Option<Time>,
    /// The offset from UTC in minutes (`Z` is 0)
    pub offset: Option<i16>,
}

impl Datetime {
    pub fn kind(&self) -> DatetimeKind {
        match (self.date, self.time, self.offset) {
            (Some(_), Some(_), Some(_)) => DatetimeKind::OffsetDatetime,
            (Some(_), Some(_), None) => DatetimeKind::LocalDatetime,
            (Some(_), None, _) => DatetimeKind::LocalDate,
            _ => DatetimeKind::LocalTime,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

/// A time of day; digits of the seconds' fraction past the nanoseconds are dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub nanosecond: u32,
}

/// An error of the input: the reason and where it is. The line and the column count from 1;
/// the column counts Unicode scalar values from the start of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    /// The byte offset in the source
    pub offset: usize,
    pub line: u32,
    pub column: u32,
}

impl Error {
    pub(crate) fn at(source: &str, offset: usize, message: String) -> Self {
        let offset = offset.min(source.len());
        let before = &source[..offset];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let column = before[line_start..].chars().count() + 1;
        Error {
            message,
            offset,
            line: u32::try_from(line).unwrap_or(u32::MAX),
            column: u32::try_from(column).unwrap_or(u32::MAX),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at line {}, column {}",
            self.message, self.line, self.column
        )
    }
}

impl std::error::Error for Error {}
