//! Formatter (§12). Shares the `puy-core` CST.
//!
//! - Has almost no configuration options (gofmt style).
//! - Respects the author's line breaks and wraps only lines that are too long.
//! - Idempotence and meaning preservation are verified in CI.
//!
//! The one entry is [`format`] (`docs/spec/fmt.md` chapter 1). It reads the source into the CST,
//! builds a document tree from it ([`doc`]; the rules for each kind of node in [`rules`], [`decl`],
//! [`stmt`], [`expr`] and [`uses`]; the spelling of names in [`names`]) and prints it within the
//! line width ([`print`]). Like `puy-core`, it does no I/O.

mod branches;
mod builtin_names;
mod decl;
mod doc;
mod expr;
mod fragment;
mod markers;
mod names;
mod nesting;
mod print;
mod rules;
mod stmt;
mod uses;
mod verify;
pub mod width;
mod width_tables;

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::source::{SourceProvider, TextRange, TextSize};

pub use fragment::Fragment;
pub use uses::uses_sort_key;
pub use verify::{MeaningChange, check_meaning};

/// The longest line, in display columns ([`width::str_width`]), the formatter keeps lines within.
pub const MAX_WIDTH: usize = 100;

/// What the caller inside Puy tells [`format`]. Not a style setting: the style has no options
/// (§12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatOptions {
    /// The longest line in display columns: [`MAX_WIDTH`], or narrower in tests.
    pub max_width: usize,
    /// The part of a unit the source holds, for a file of the standard library read with `{$I}`
    /// ([`Fragment`]); `None` for a whole source file.
    pub fragment: Option<Fragment>,
}

impl Default for FormatOptions {
    fn default() -> Self {
        FormatOptions {
            max_width: MAX_WIDTH,
            fragment: None,
        }
    }
}

/// The result of [`format`].
#[derive(Debug, Clone)]
pub struct FormatOutcome {
    /// The formatted text, or `None` when the file was refused (an error in `diagnostics`).
    pub text: Option<String>,
    /// The errors that refused the file: those of lexing, directives and parsing, as the
    /// compiler reports them. For a file formatted, the warnings of the markers that turn
    /// formatting off (W0042). Their spans are in the file `FileId(0)`, the source given.
    pub diagnostics: Vec<Diagnostic>,
    /// The ranges of the source left as they were, in the order of the source.
    pub unformatted: Vec<Unformatted>,
    /// The readings whose output makes up `text` (the first reading, with no branches chosen,
    /// among them), for [`check_meaning`] to read the formatted text the same way and compare.
    pub(crate) readings: Vec<verify::SourceReading>,
    /// The part of a unit the source holds: `readings` are then of the unit made around it.
    pub(crate) fragment: Option<Fragment>,
}

/// A range of the source the formatter left as it was (`docs/spec/fmt.md` 1.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unformatted {
    /// The bytes of the source.
    pub range: TextRange,
    pub reason: UnformattedReason,
}

/// Why a range was left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnformattedReason {
    /// A kind of node the formatter has no rule for yet. An internal shortfall: the tests over
    /// all the sources find it.
    Unsupported,
    /// An item holding a directive outside a boundary (W0005; `docs/spec/fmt.md` 5.2).
    NonBoundaryDirective,
    /// An inactive branch that does not parse when it is made active (5.3).
    InactiveBranch,
    /// An inactive branch left when the readings of the branches reached their limit (5.3).
    BranchLimit,
    /// The items between `// puy-fmt: off` and `// puy-fmt: on` (5.4).
    FmtOff,
}

impl UnformattedReason {
    /// The name in reports (`unsupported`, `non-boundary-directive`, ...).
    pub fn name(self) -> &'static str {
        match self {
            UnformattedReason::Unsupported => "unsupported",
            UnformattedReason::NonBoundaryDirective => "non-boundary-directive",
            UnformattedReason::InactiveBranch => "inactive-branch",
            UnformattedReason::BranchLimit => "branch-limit",
            UnformattedReason::FmtOff => "fmt-off",
        }
    }
}

/// Formats one source file (`docs/spec/fmt.md` 1.1).
///
/// The file is read as the compiler reads it (lexing, directives, parsing). When that reports an
/// error, the file is refused: `text` is `None` and the errors are in `diagnostics`. Otherwise
/// `text` is the formatted file, ending with one line break, and `diagnostics` holds the
/// warnings of the markers that turn formatting off (W0042). The inactive branches of the
/// conditional blocks are formatted by reading the file again with them active ([`branches`]).
///
/// With [`FormatOptions::fragment`], the source is the part of a unit it names, read and
/// formatted inside a unit made around it; the positions are still in the source given.
pub fn format(source: &[u8], options: &FormatOptions) -> FormatOutcome {
    let Some(kind) = options.fragment else {
        return format_file(source, options.max_width);
    };
    let wrapped = fragment::wrap(kind, source);
    let offset = wrapped.offset;
    let mut outcome = format_file(&wrapped.unit, options.max_width);
    let len = source.len() as u32;
    outcome.fragment = Some(kind);
    outcome.diagnostics = std::mem::take(&mut outcome.diagnostics)
        .into_iter()
        .map(|d| fragment::unwrap_diagnostic(d, offset, len))
        .collect();
    for u in &mut outcome.unformatted {
        let at = |p: TextSize| TextSize::from(u32::from(p).saturating_sub(offset).min(len));
        u.range = TextRange::new(at(u.range.start()), at(u.range.end()));
    }
    if let Some(text) = outcome.text.take() {
        // A keyword of the unit sharing a line with the fragment would be an error of the
        // formatter, which refuses the source (F0001, as `puy fmt` reports its own errors)
        outcome.text = wrapped.unwrap(&text);
        if outcome.text.is_none() {
            outcome.diagnostics.push(Diagnostic::new(
                Code::F(1),
                Severity::Fatal,
                "internal error: formatting put the fragment on a line of the unit made around it",
                Stage::Driver,
            ));
        }
    }
    outcome
}

/// [`format`] for a whole source file.
fn format_file(source: &[u8], max_width: usize) -> FormatOutcome {
    let first = match branches::read(source, &[]) {
        Ok(reading) => reading,
        Err(errors) => {
            return FormatOutcome {
                text: None,
                diagnostics: errors,
                unformatted: Vec::new(),
                readings: Vec::new(),
                fragment: None,
            };
        }
    };
    let text = std::str::from_utf8(source).expect("the lexer accepted the source as UTF-8");
    branches::format_all(first, source, text, max_width)
}

/// The source provider of [`format`]: every included file is empty.
struct NoIncludes;

impl SourceProvider for NoIncludes {
    fn read(&mut self, _path: &str) -> Result<Vec<u8>, puy_host::HostError> {
        Ok(Vec::new())
    }
}
