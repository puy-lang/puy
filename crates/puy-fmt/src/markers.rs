//! The markers that turn formatting off (`// puy-fmt: off` and `// puy-fmt: on`;
//! `docs/spec/fmt.md` 5.4).
//!
//! A marker is a line comment on a line of its own. It is at a boundary for directives (the
//! positions `docs/spec/directives.md` 3.1 lists, decided by the same function as W0005), and
//! `off` and `on` pair in one list: the trivia of a boundary are the children of the node of the
//! list (`docs/spec/grammar.md` 2.3), so the two have the same parent. The items from the one
//! after `off` to the one before `on` (or to the end of the list) are kept as they are. Any other
//! marker is a plain comment and gets W0042.

use puy_core::diagnostics::{Code, Diagnostic, Stage};
use puy_core::directives::Placement;
use puy_core::parser::at_directive_boundary;
use puy_core::source::{FileId, Span, TextSize};
use puy_core::syntax::{SyntaxElement, SyntaxKind::*, SyntaxNode, SyntaxToken};

/// What the markers of a file say.
pub(crate) struct Markers {
    /// The ranges kept as they are: the starts of their first and last significant tokens.
    pub(crate) off: Vec<(TextSize, TextSize)>,
    /// W0042 for the markers that do not take effect.
    pub(crate) warnings: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Off,
    On,
}

/// Finds the markers among `toks`, all the tokens of a tree of the file `FileId(0)`.
/// `placements` are those of the directive processing, to tell where the conditional blocks are.
pub(crate) fn find(toks: &[SyntaxToken], placements: &[(TextSize, Placement)]) -> Markers {
    let markers: Vec<(usize, Kind)> = toks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((i, kind(t)?)))
        .filter(|&(i, _)| own_line(toks, i))
        .collect();
    let mut off = Vec::new();
    let mut warnings = Vec::new();
    let mut warn = |t: &SyntaxToken, message: &str| {
        warnings.push(
            Diagnostic::warning(Code::W(42), message.to_string(), Stage::Parser)
                .with_primary(Span::new(FileId(0), t.text_range()), ""),
        );
    };
    let mut m = 0;
    while m < markers.len() {
        let (i, k) = markers[m];
        m += 1;
        let t = &toks[i];
        if !at_directive_boundary(t) {
            warn(
                t,
                "`puy-fmt` marker is not at a declaration or statement boundary",
            );
            continue;
        }
        if k == Kind::On {
            warn(
                t,
                "`puy-fmt: on` without `puy-fmt: off` before it in the same list",
            );
            continue;
        }
        let Some(list) = t.parent() else { continue };
        // The item after `off`: a node of the list starting at the next significant token. Before
        // the token closing the list (`end`), nothing is kept
        let Some(first) = toks[i + 1..].iter().find(|t| significant(t)) else {
            continue;
        };
        let Some(item) = first
            .parent_ancestors()
            .find(|a| a.parent().as_ref() == Some(&list))
        else {
            continue;
        };
        if item.first_token().as_ref() != Some(first) {
            continue;
        }
        // The `on` of the same list, the markers inside the kept range read on the way
        let mut end = None;
        while m < markers.len() {
            let (j, k) = markers[m];
            let marker = &toks[j];
            if !list.text_range().contains(marker.text_range().start()) {
                break;
            }
            m += 1;
            let boundary = at_directive_boundary(marker);
            if k == Kind::On && boundary && marker.parent().as_ref() == Some(&list) {
                end = toks[..j].iter().rev().find(|t| significant(t)).cloned();
                break;
            }
            if !boundary {
                warn(
                    marker,
                    "`puy-fmt` marker is not at a declaration or statement boundary",
                );
            } else if k == Kind::On {
                warn(
                    marker,
                    "`puy-fmt: on` is in another list than its `puy-fmt: off`",
                );
            }
        }
        let end = end
            .or_else(|| list_end(&list, &item))
            .and_then(|end| before_outer_directive(toks, first, end, placements));
        if let Some(end) = end
            && end.text_range().start() >= first.text_range().start()
        {
            off.push((first.text_range().start(), end.text_range().start()));
        }
    }
    Markers { off, warnings }
}

/// `end`, or the last significant token before the first conditional directive between `first`
/// and `end` of a block opened before `first`: the range stops inside its branch, so that the
/// directives of the block stay on lines of their own (`docs/spec/fmt.md` 5.4). `None` when no
/// token is left.
fn before_outer_directive(
    toks: &[SyntaxToken],
    first: &SyntaxToken,
    end: SyntaxToken,
    placements: &[(TextSize, Placement)],
) -> Option<SyntaxToken> {
    let start = first.text_range().start();
    let opened_before = |t: &SyntaxToken| {
        let pos = t.text_range().start();
        let i = placements.binary_search_by_key(&pos, |(p, _)| *p).ok()?;
        match placements[i].1 {
            Placement::Conditional { block_start } => Some(block_start < start),
            Placement::Switch => None,
        }
    };
    let from = toks.iter().position(|t| t == first)?;
    let to = toks.iter().position(|t| *t == end)?;
    let Some(stop) = toks[from..to]
        .iter()
        .position(|t| t.kind() == DIRECTIVE && opened_before(t) == Some(true))
    else {
        return Some(end);
    };
    toks[from..from + stop]
        .iter()
        .rev()
        .find(|t| significant(t))
        .cloned()
}

/// The marker `t` is, if it is one: `//`, one space or more, then exactly `puy-fmt: off` or
/// `puy-fmt: on`.
fn kind(t: &SyntaxToken) -> Option<Kind> {
    if t.kind() != LINE_COMMENT {
        return None;
    }
    let rest = t.text().strip_prefix("//")?;
    let body = rest.trim_start_matches([' ', '\t']);
    if body.len() == rest.len() {
        return None;
    }
    match body.trim_end() {
        "puy-fmt: off" => Some(Kind::Off),
        "puy-fmt: on" => Some(Kind::On),
        _ => None,
    }
}

/// Whether the comment `toks[i]` starts its line: only spaces between it and the line break
/// before it (or the start of the file).
fn own_line(toks: &[SyntaxToken], i: usize) -> bool {
    toks[..i]
        .iter()
        .rev()
        .find(|t| t.kind() != WHITESPACE)
        .is_none_or(|t| matches!(t.kind(), NEWLINE | BOM | SHEBANG))
}

fn significant(t: &SyntaxToken) -> bool {
    !t.kind().is_trivia() && t.kind() != EOF
}

/// The last significant token of the items of `list` from `item` on: before the first token of
/// the list after them that is not a separator (`end`, `until`, `.`), else the last of the list.
fn list_end(list: &SyntaxNode, item: &SyntaxNode) -> Option<SyntaxToken> {
    let mut last = None;
    for part in list.children_with_tokens() {
        if part.text_range().start() < item.text_range().start() {
            continue;
        }
        match part {
            SyntaxElement::Node(n) => {
                last = n
                    .descendants_with_tokens()
                    .filter_map(SyntaxElement::into_token)
                    .filter(significant)
                    .last()
                    .or(last);
            }
            SyntaxElement::Token(t) if !significant(&t) => {}
            SyntaxElement::Token(t) if matches!(t.kind(), SEMICOLON | COMMA) => last = Some(t),
            SyntaxElement::Token(_) => break,
        }
    }
    last
}
