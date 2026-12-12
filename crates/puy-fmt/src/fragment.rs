//! The fragments of the standard library (`docs/design/formatter.md` 8.4): the files a unit reads
//! with `{$I}` hold a part of one of its sections, which does not parse alone. [`format`]
//! reads such a file inside a unit made around it, formats the unit and takes the fragment's
//! lines back out. Only Puy's own checks and tools read fragments; `puy fmt` does not take `.inc`
//! files (`docs/spec/fmt.md` 9.1).
//!
//! [`format`]: crate::format

use puy_core::diagnostics::{Diagnostic, DiagnosticSink};
use puy_core::lexer;
use puy_core::source::{FileId, SourceFile, TextRange, TextSize};
use puy_core::syntax::SyntaxKind;

/// The part of a unit a fragment holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fragment {
    /// Declarations of the `interface` section (`Name.Interface.inc`).
    Interface,
    /// Declarations of the `implementation` section (`Name.Implementation.inc`).
    Implementation,
    /// Statements of the `initialization` section (`Name.Initialization.inc`).
    Initialization,
    /// Statements of the `finalization` section (`Name.Finalization.inc`).
    Finalization,
}

impl Fragment {
    /// The fragment a file of the standard library holds, from the end of its name
    /// (`Name.Interface.inc`, ...); `None` for any other file.
    pub fn of_path(path: &str) -> Option<Fragment> {
        if path.ends_with(".Interface.inc") {
            Some(Fragment::Interface)
        } else if path.ends_with(".Implementation.inc") {
            Some(Fragment::Implementation)
        } else if path.ends_with(".Initialization.inc") {
            Some(Fragment::Initialization)
        } else if path.ends_with(".Finalization.inc") {
            Some(Fragment::Finalization)
        } else {
            None
        }
    }

    /// How the unit is made around `source`, a fragment of this kind: the text before it and
    /// after it, the keyword the fragment's lines follow (its first in the unit) and the one
    /// they precede (its last in the unit). A fragment of `initialization` or `finalization`
    /// may open the section itself (`System/ReportMemoryLeaksOnShutdown.Finalization.inc`: the
    /// unit has the section only when the fragment is read), and is then put where the section
    /// opens.
    fn frame(self, source: &[u8]) -> Frame {
        let opens_section = match self {
            Fragment::Initialization => first_token(source) == Some(SyntaxKind::INITIALIZATION_KW),
            Fragment::Finalization => first_token(source) == Some(SyntaxKind::FINALIZATION_KW),
            Fragment::Interface | Fragment::Implementation => false,
        };
        match self {
            Fragment::Interface => Frame {
                before: "unit Fragment;\ninterface\n",
                after: "\nimplementation\nend.\n",
                first: SyntaxKind::INTERFACE_KW,
                last: SyntaxKind::IMPLEMENTATION_KW,
            },
            Fragment::Implementation => Frame {
                before: "unit Fragment;\ninterface\nimplementation\n",
                after: "\nend.\n",
                first: SyntaxKind::IMPLEMENTATION_KW,
                last: SyntaxKind::END_KW,
            },
            Fragment::Initialization | Fragment::Finalization if opens_section => Frame {
                before: "unit Fragment;\ninterface\nimplementation\n",
                after: "\nend.\n",
                first: SyntaxKind::IMPLEMENTATION_KW,
                last: SyntaxKind::END_KW,
            },
            Fragment::Initialization => Frame {
                before: "unit Fragment;\ninterface\nimplementation\ninitialization\n",
                after: "\nend.\n",
                first: SyntaxKind::INITIALIZATION_KW,
                last: SyntaxKind::END_KW,
            },
            Fragment::Finalization => Frame {
                before: "unit Fragment;\ninterface\nimplementation\nfinalization\n",
                after: "\nend.\n",
                first: SyntaxKind::FINALIZATION_KW,
                last: SyntaxKind::END_KW,
            },
        }
    }
}

/// The unit made around a fragment ([`Fragment::frame`]).
struct Frame {
    before: &'static str,
    after: &'static str,
    first: SyntaxKind,
    last: SyntaxKind,
}

/// The tokens of `text` as the lexer makes them.
fn tokens(text: &[u8]) -> Vec<lexer::Token> {
    let file = SourceFile::new("<fragment>", text.to_vec());
    let mut sink = DiagnosticSink::new();
    lexer::lex(FileId(0), &file, &mut sink, false).tokens
}

/// The kind of the first token of `text` that is not trivia.
fn first_token(text: &[u8]) -> Option<SyntaxKind> {
    tokens(text)
        .iter()
        .map(|t| t.kind)
        .find(|k| !k.is_trivia() && *k != SyntaxKind::BOM)
}

/// `source`, a fragment of the kind `fragment`, inside the unit made around it.
pub(crate) struct Wrapped {
    pub(crate) unit: Vec<u8>,
    /// The length of the text before the fragment.
    pub(crate) offset: u32,
    frame: Frame,
}

pub(crate) fn wrap(fragment: Fragment, source: &[u8]) -> Wrapped {
    let frame = fragment.frame(source);
    let mut unit = Vec::with_capacity(frame.before.len() + source.len() + frame.after.len());
    unit.extend_from_slice(frame.before.as_bytes());
    unit.extend_from_slice(source);
    unit.extend_from_slice(frame.after.as_bytes());
    Wrapped {
        unit,
        offset: frame.before.len() as u32,
        frame,
    }
}

impl Wrapped {
    /// The fragment's lines of `formatted`, the formatted text of the unit: the lines after that
    /// of the first keyword of the frame and before that of the last, without the blank lines at
    /// either end. `None` when a keyword shares its line with the fragment.
    pub(crate) fn unwrap(&self, formatted: &str) -> Option<String> {
        let tokens = tokens(formatted.as_bytes());
        let after = tokens.iter().find(|t| t.kind == self.frame.first)?.end() as usize;
        let before = tokens
            .iter()
            .rev()
            .find(|t| t.kind == self.frame.last)?
            .start() as usize;
        let start = after + formatted[after..].find('\n')? + 1;
        let end = formatted[..before].rfind('\n')? + 1;
        let blank = |s: &str| s.bytes().all(|b| b == b' ');
        if start > end || !blank(&formatted[after..start - 1]) || !blank(&formatted[end..before]) {
            return None;
        }
        let lines = formatted[start..end].trim_matches('\n');
        if lines.is_empty() {
            return Some(String::new());
        }
        Some(format!("{lines}\n"))
    }
}

/// `d` with its positions in the wrapped unit moved to the fragment: `offset` earlier, and
/// within the fragment's `len` bytes.
pub(crate) fn unwrap_diagnostic(mut d: Diagnostic, offset: u32, len: u32) -> Diagnostic {
    let shift = |r: TextRange| {
        let at = |p: TextSize| TextSize::from(u32::from(p).saturating_sub(offset).min(len));
        TextRange::new(at(r.start()), at(r.end()))
    };
    for label in d.primary.iter_mut().chain(d.secondary.iter_mut()) {
        label.span.range = shift(label.span.range);
    }
    for fix in &mut d.fixes {
        for edit in &mut fix.edits {
            edit.range = shift(edit.range);
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::Fragment;
    use crate::{FormatOptions, check_meaning, format};

    /// The formatted text of the fragment `source`, checked to keep the program.
    fn fmt(kind: Fragment, source: &str) -> Option<String> {
        let options = FormatOptions {
            fragment: Some(kind),
            ..FormatOptions::default()
        };
        let outcome = format(source.as_bytes(), &options);
        check_meaning(source.as_bytes(), &outcome).expect("formatting keeps the program");
        outcome.text
    }

    // A fragment of each kind formats as its lines in the section, and alone again to itself.
    #[test]
    fn fragments_format_as_their_section() {
        let cases = [
            (
                Fragment::Interface,
                "\ntype\nTFoo=class\nprocedure Run;\nend;\n\n",
                "type\n  TFoo = class\n    procedure Run;\n  end;\n",
            ),
            (
                Fragment::Implementation,
                "procedure Run;begin X:=1 end;\n",
                "procedure Run;\nbegin\n  X := 1\nend;\n",
            ),
            (Fragment::Initialization, "Init( A );\n", "  Init(A);\n"),
            (
                Fragment::Initialization,
                "initialization\nInit( A );\n",
                "initialization\n  Init(A);\n",
            ),
            (Fragment::Finalization, "Free( A );\n", "  Free(A);\n"),
            (
                Fragment::Finalization,
                "finalization\nFree( A );\n",
                "finalization\n  Free(A);\n",
            ),
        ];
        for (idx, (kind, source, expected)) in cases.into_iter().enumerate() {
            let text = fmt(kind, source);
            assert_eq!(text.as_deref(), Some(expected), "{idx}");
            assert_eq!(fmt(kind, expected).as_deref(), Some(expected), "{idx}");
        }
    }

    // The name of a file of the standard library gives the part of a unit it holds.
    #[test]
    fn fragment_of_path() {
        let cases = [
            ("System/TGUID.Interface.inc", Some(Fragment::Interface)),
            (
                "Puy.Csv/TCsv.Implementation.inc",
                Some(Fragment::Implementation),
            ),
            (
                "System/X.Initialization.inc",
                Some(Fragment::Initialization),
            ),
            ("System/X.Finalization.inc", Some(Fragment::Finalization)),
            ("System.pas", None),
            ("Puy.Csv/Other.inc", None),
        ];
        for (path, expected) in cases {
            assert_eq!(Fragment::of_path(path), expected, "{path}");
        }
    }

    // A refused fragment reports its errors at their positions in the fragment, not in the unit
    // made around it.
    #[test]
    fn refused_fragment_reports_positions_in_the_fragment() {
        let options = FormatOptions {
            fragment: Some(Fragment::Interface),
            ..FormatOptions::default()
        };
        let outcome = format(b"const\n  X = ;\n", &options);
        assert_eq!(outcome.text, None);
        let at = outcome.diagnostics[0]
            .primary
            .as_ref()
            .expect("a parse error has a location")
            .span
            .range;
        assert_eq!((u32::from(at.start()), u32::from(at.end())), (11, 11));
    }
}
