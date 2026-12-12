//! The document tree (`docs/design/formatter.md` 3.2, `docs/spec/fmt.md` 1.2).
//!
//! The formatting rules build a [`Doc`] from the CST, and the printer ([`crate::print`]) lays it
//! out within the line width. The parts are Wadler's, kept to the minimum.

use puy_core::source::TextSize;

/// A document: what the printer lays out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Doc {
    /// Text output as is. Holds no line break.
    Text(String),
    /// A space when its group is flat, a line break (with the indentation) when it is broken.
    Line,
    /// Nothing when its group is flat, a line break when it is broken.
    SoftLine,
    /// Always a line break. A group holding one is never flat.
    HardLine,
    /// The line breaks inside are indented by this many more levels.
    Indent(u16, Box<Doc>),
    /// The line breaks inside are indented from the indentation of the line it starts on, rather
    /// than from that of the enclosing part: a list opened on the first line of a statement
    /// whose continuation lines are deeper, the body of an anonymous method
    /// (`docs/design/formatter.md` 3.5, 7.1).
    FromLine(Box<Doc>),
    /// The `Line`s and `SoftLine`s directly inside are all flat or all broken, decided by whether
    /// the group fits on the rest of the line.
    Group(Box<Doc>),
    /// The original text, which may hold line breaks (`\n` only), output as is: the lines after
    /// the first keep their own indentation. A group holding one with a line break is never flat.
    Verbatim(String),
    /// A multi-line string literal (`'''`; `docs/spec/lexical.md` 3.5), its line breaks `\n` only.
    /// Its lines after the first move by as many columns as the line it starts on moved: from
    /// `source_indent` (the indentation of that line in the source) to the indentation of the
    /// line it is printed on (`docs/design/formatter.md` 4.5). Like a `Verbatim` with a line
    /// break, a group holding one is never flat.
    Multiline { text: String, source_indent: usize },
    /// The parts one after another.
    Concat(Vec<Doc>),
    /// Nothing: the printer records where in its output it is, under this key (the position of
    /// a directive in the source; the output of the readings of the branches is joined there.
    /// `docs/spec/fmt.md` 5.3).
    Mark(TextSize),
}

impl Doc {
    /// [`Doc::Text`]. The text must not hold a line break.
    pub(crate) fn text(s: impl Into<String>) -> Doc {
        let s = s.into();
        debug_assert!(
            !s.contains(['\n', '\r']),
            "a text part holds no line break: {s:?}"
        );
        Doc::Text(s)
    }

    /// [`Doc::Verbatim`] of source text: its line breaks (`CR LF`, `CR`) become `LF`
    /// (`docs/design/formatter.md` 4.4).
    pub(crate) fn verbatim(source: &str) -> Doc {
        Doc::Verbatim(source.replace("\r\n", "\n").replace('\r', "\n"))
    }

    pub(crate) fn indent(levels: u16, doc: Doc) -> Doc {
        Doc::Indent(levels, Box::new(doc))
    }

    pub(crate) fn from_line(doc: Doc) -> Doc {
        Doc::FromLine(Box::new(doc))
    }

    pub(crate) fn group(doc: Doc) -> Doc {
        Doc::Group(Box::new(doc))
    }

    pub(crate) fn concat(parts: Vec<Doc>) -> Doc {
        Doc::Concat(parts)
    }
}
