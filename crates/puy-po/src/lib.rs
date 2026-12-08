#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

use std::collections::HashMap;
use std::fmt;

mod parse;
mod plural;
mod write;

#[cfg(test)]
mod tests;

const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 1_000_000;
const MAX_STRING_BYTES: usize = 1024 * 1024;
const MAX_PLURAL_FORMS: usize = 16;

/// A PO parsing error and its source location (both coordinates start at 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoError {
    pub kind: PoErrorKind,
    pub line: usize,
    /// Column counted in Unicode scalar values.
    pub column: usize,
}

/// The reason a catalog could not be parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PoErrorKind {
    InputTooLarge,
    TooManyEntries,
    StringTooLong,
    InvalidEntry,
    ExpectedString,
    UnterminatedString,
    InvalidEscape,
    DuplicateKey,
    UnsupportedCharset,
    InvalidPluralForms,
    PluralExpressionTooLong,
    PluralExpressionTooDeep,
    InvalidPluralExpression,
}

impl PoErrorKind {
    /// The text of the error, without its position.
    pub fn message(self) -> &'static str {
        match self {
            Self::InputTooLarge => "PO input exceeds 16 MiB",
            Self::TooManyEntries => "PO catalog exceeds 1,000,000 entries",
            Self::StringTooLong => "PO string exceeds 1 MiB",
            Self::InvalidEntry => "invalid PO entry",
            Self::ExpectedString => "expected a quoted PO string",
            Self::UnterminatedString => "unterminated PO string",
            Self::InvalidEscape => "invalid PO string escape",
            Self::DuplicateKey => "duplicate PO message key",
            Self::UnsupportedCharset => "only UTF-8 PO catalogs are supported",
            Self::InvalidPluralForms => "invalid Plural-Forms header",
            Self::PluralExpressionTooLong => "plural expression exceeds 256 characters",
            Self::PluralExpressionTooDeep => "plural expression nesting exceeds 32",
            Self::InvalidPluralExpression => "invalid plural expression",
        }
    }
}

impl fmt::Display for PoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.kind.message())
    }
}

impl std::error::Error for PoError {}

/// A PO string literal for `text` (`"…"` with `\n`, `\t`, `\r`, `\"` and `\\` escaped), as
/// written in a previous message comment (`#| msgid "…"`).
pub fn quote(text: &str) -> String {
    write::quote(text)
}

/// Comments attached to an entry, in source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Comment {
    Translator(String),
    Extracted(String),
    Reference(String),
    Flags(Vec<String>),
    Previous(String),
}

/// A message and its metadata. An empty ID with no context denotes the catalog header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub context: Option<String>,
    pub msgid: String,
    pub msgid_plural: Option<String>,
    /// Translation forms in index order. A missing form is distinct from an explicitly empty one.
    pub translations: Vec<Option<String>>,
    pub comments: Vec<Comment>,
    /// Source line of the first message field.
    pub line: usize,
    fuzzy: bool,
}

impl Entry {
    /// An entry written by a tool (line 0). It is fuzzy when its flags include `fuzzy`.
    pub fn new(
        context: Option<String>,
        msgid: String,
        msgid_plural: Option<String>,
        translations: Vec<Option<String>>,
        comments: Vec<Comment>,
    ) -> Self {
        let fuzzy = has_fuzzy_flag(&comments);
        Self {
            context,
            msgid,
            msgid_plural,
            translations,
            comments,
            line: 0,
            fuzzy,
        }
    }

    pub fn is_fuzzy(&self) -> bool {
        self.fuzzy
    }

    fn translation(&self, index: usize) -> Option<&str> {
        if self.fuzzy {
            return None;
        }
        self.translations
            .get(index)?
            .as_deref()
            .filter(|text| !text.is_empty())
    }
}

fn has_fuzzy_flag(comments: &[Comment]) -> bool {
    comments.iter().any(
        |comment| matches!(comment, Comment::Flags(flags) if flags.iter().any(|flag| flag == "fuzzy")),
    )
}

/// Metadata used by callers to select a language and a plural form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    language: Option<String>,
    plural: Option<plural::Rule>,
}

impl Header {
    /// Return the language field when present, including an explicitly empty value.
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub fn nplurals(&self) -> usize {
        self.plural_rule().count
    }

    pub fn plural_expression(&self) -> &str {
        &self.plural_rule().expression
    }

    pub fn uses_default_plural_forms(&self) -> bool {
        self.plural.is_none()
    }

    fn plural_rule(&self) -> &plural::Rule {
        match &self.plural {
            Some(rule) => rule,
            None => &plural::DEFAULT_RULE,
        }
    }
}

/// An ordered PO catalog with a lookup index for its messages.
/// Equality compares catalog contents and ignores source line numbers.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    header: Header,
    entries: Vec<Entry>,
    obsolete: Vec<Entry>,
    trailing_comments: Vec<Comment>,
    messages: HashMap<String, usize>,
    contextual_messages: HashMap<String, HashMap<String, usize>>,
}

impl Catalog {
    /// Parse UTF-8 PO text. A single leading byte order mark is allowed.
    pub fn parse(src: &str) -> Result<Self, PoError> {
        parse::catalog(src)
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The obsolete entries (`#~`), in input order. Lookups never use them. An obsolete block
    /// that cannot be read is left out, as the runtime skips obsolete entries.
    pub fn obsolete(&self) -> &[Entry] {
        &self.obsolete
    }

    pub fn trailing_comments(&self) -> &[Comment] {
        &self.trailing_comments
    }

    /// Build a catalog from entries (the header is the entry with an empty ID and no context)
    /// and obsolete entries, checked as if parsed from [`Catalog::to_po`] of them: the error
    /// positions refer to that text.
    pub fn from_entries(entries: Vec<Entry>, obsolete: Vec<Entry>) -> Result<Self, PoError> {
        let draft = Self {
            entries,
            obsolete,
            ..Self::default()
        };
        Self::parse(&draft.to_po())
    }

    /// Look up a singular translation with the given context and original message.
    pub fn lookup(&self, ctx: Option<&str>, msgid: &str) -> Option<&str> {
        if ctx.is_none() && msgid.is_empty() {
            return None;
        }
        let entry = self.entry(ctx, msgid)?;
        if entry.msgid_plural.is_some() {
            return None;
        }
        entry.translation(0)
    }

    /// Look up the selected translation form when both original messages match.
    pub fn lookup_plural(
        &self,
        ctx: Option<&str>,
        msgid: &str,
        msgid_plural: &str,
        n: i64,
    ) -> Option<&str> {
        let entry = self.entry(ctx, msgid)?;
        if entry.msgid_plural.as_deref() != Some(msgid_plural) {
            return None;
        }
        entry.translation(self.plural_index(n))
    }

    /// Choose the translation form. Invalid arithmetic or results select form zero.
    pub fn plural_index(&self, n: i64) -> usize {
        self.header.plural_rule().index(n)
    }

    /// Write PO text with the same message and comment order.
    ///
    /// Near the input byte limit, the output can omit optional whitespace (including the
    /// final newline) and write tabs and carriage returns literally inside quoted strings.
    /// This keeps a catalog parsed by this crate within its input limit when written back.
    pub fn to_po(&self) -> String {
        write::catalog(self)
    }

    fn entry(&self, ctx: Option<&str>, msgid: &str) -> Option<&Entry> {
        let messages = match ctx {
            Some(ctx) => self.contextual_messages.get(ctx)?,
            None => &self.messages,
        };
        messages
            .get(msgid)
            .and_then(|&index| self.entries.get(index))
    }
}

impl PartialEq for Catalog {
    fn eq(&self, other: &Self) -> bool {
        let same = |a: &[Entry], b: &[Entry]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| {
                    a.context == b.context
                        && a.msgid == b.msgid
                        && a.msgid_plural == b.msgid_plural
                        && a.translations == b.translations
                        && a.comments == b.comments
                })
        };
        self.header == other.header
            && self.trailing_comments == other.trailing_comments
            && same(&self.entries, &other.entries)
            && same(&self.obsolete, &other.obsolete)
    }
}

impl Eq for Catalog {}
