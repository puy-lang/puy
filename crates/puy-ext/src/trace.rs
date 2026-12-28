//! The records the standard library writes to the trace of the program (`docs/spec/trace.md` 5).

use crate::LogFields;

/// The kind of a record, by which `--trace-events` chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    /// `Puy.Templates`.
    Template,
}

impl TraceKind {
    /// The kind with the name `name`, as `--trace-events` takes it.
    pub fn from_name(name: &str) -> Option<TraceKind> {
        (name == "template").then_some(TraceKind::Template)
    }

    pub fn name(self) -> &'static str {
        match self {
            TraceKind::Template => "template",
        }
    }
}

/// A record of the trace, for `CallCtx::trace`.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceRecord {
    pub kind: TraceKind,
    pub message: String,
    /// Where in a file it is about; empty: nowhere.
    pub file: String,
    /// From 1; 0: not known.
    pub line: u32,
    /// From 1; 0: not known.
    pub column: u32,
    pub fields: LogFields,
}
