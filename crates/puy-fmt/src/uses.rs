//! `uses` clauses: one unit to a line, sorted by unit name (`docs/spec/fmt.md` 2.2 and chapter
//! 8).
//!
//! The items are sorted within each *group*: the items between two boundaries, a boundary being a
//! directive or an inactive branch, a blank line, or a range `puy-fmt: off` keeps. An item moves
//! with its comments: those on lines of their own before it, those between it and its `,` / `;`
//! (put before it, unless on its line and before the `,` / `;`), and those on the line of its
//! `,` / `;` after it. The `,` and the `;` stay where they are, so the kinds of the tokens are in
//! the same order. The trivia are emitted out of the order of the file: [`Fmt::lead_with`] places
//! the gap of each part from the runs of trivia that go with it.

use SyntaxKind::*;
use puy_core::syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use crate::doc::Doc;
use crate::rules::{Fmt, GapPart, Sep, comment_doc, first_token, parts, significant_tokens};

/// The ASCII case-insensitive sort key for a unit name in a `uses` clause
/// (`docs/spec/fmt.md` 8.1). Pass the dotted name alone, without an `as` or `in` clause.
pub fn uses_sort_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// One item of a `uses` clause and the trivia that go with it, by index in the tokens of the file.
struct Entry {
    node: SyntaxNode,
    first: SyntaxToken,
    first_i: usize,
    last_i: usize,
    /// The `,` or `;` after it.
    sep: SyntaxToken,
    sep_i: usize,
    /// The trivia from `last_i + 1` to this stay between the item and its `,` / `;` (comments on
    /// its line); those from this to `sep_i` go before the item.
    inline_end: usize,
    /// The comments on the line of the `,` / `;` after it: up to this.
    trail_end: usize,
    /// The unit name in lowercase, the key of the order.
    key: String,
    /// In a range `puy-fmt: off` keeps.
    kept: bool,
}

/// `uses A, B;`: `uses` on its own line and one unit to a line, one level in (§12), sorted by
/// unit name in each group (`docs/spec/fmt.md` 8.1).
pub(crate) fn uses(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    let mut parts = parts(n).into_iter();
    let keyword = parts.next()?.into_token()?;
    let rest: Vec<SyntaxElement> = parts.collect();
    let Some(entries) = entries(f, &rest) else {
        return in_order(f, &keyword, &rest, sep, out);
    };
    f.token(&keyword, sep, out)?;
    let mut body = Vec::new();
    for group in groups(f, &entries) {
        let (s, e) = (group.start, group.end);
        if entries[s].kept {
            for (k, entry) in entries[s..e].iter().enumerate() {
                f.node(&entry.node, slot_sep(s + k), &mut body)?;
                f.token(&entry.sep, Sep::Tight, &mut body)?;
            }
            continue;
        }
        // The trivia before the group that stay at its start: up to the last boundary, and the
        // comments on the line of the token before. After a range `puy-fmt: off` keeps, all of
        // them (the `puy-fmt: on` marker)
        let start = f.last().map_or(0, |l| l + 1);
        let cut = if s > 0 && entries[s - 1].kept {
            entries[s].first_i
        } else {
            same_line_end(
                f,
                boundary_end(f, start, entries[s].first_i).unwrap_or(start),
            )
        };
        let mut order: Vec<usize> = (s..e).collect();
        order.sort_by(|&a, &b| entries[a].key.cmp(&entries[b].key));
        for (k, &i) in order.iter().enumerate() {
            let slot = s + k;
            let entry = &entries[i];
            let lead_start = if i == s {
                cut
            } else {
                entries[i - 1].trail_end
            };
            let mut gap = Vec::new();
            if k == 0 {
                gap.push(GapPart::written(start..cut));
            }
            gap.push(GapPart {
                range: lead_start..entry.first_i,
                moved: true,
            });
            gap.push(GapPart {
                range: entry.inline_end..entry.sep_i,
                moved: true,
            });
            f.lead_with(&entry.first, &gap, slot_sep(slot), &mut body)?;
            f.node(&entry.node, Sep::ITEM, &mut body)?;
            let sep = &entries[slot].sep;
            let inline = GapPart::written(entry.last_i + 1..entry.inline_end);
            f.lead_with(sep, &[inline], Sep::Tight, &mut body)?;
            f.token(sep, Sep::Tight, &mut body)?;
            for j in entry.sep_i + 1..entry.trail_end {
                let t = f.tok(j);
                if t.kind() != WHITESPACE {
                    body.push(Doc::text(" "));
                    body.push(comment_doc(t));
                }
            }
        }
        f.set_last(entries[e - 1].trail_end - 1);
    }
    out.push(Doc::indent(1, Doc::concat(body)));
    Some(())
}

/// The layout of the item in the slot `slot` of the clause.
fn slot_sep(slot: usize) -> Sep {
    if slot == 0 { Sep::FIRST } else { Sep::ITEM }
}

/// The items of the clause after `uses`, or `None` when they are not all items each followed by
/// `,` or `;`, or a directive or an inactive branch is inside an item or between it and its `,` /
/// `;` (laid out in the order written).
fn entries(f: &Fmt<'_>, rest: &[SyntaxElement]) -> Option<Vec<Entry>> {
    let mut entries = Vec::new();
    for pair in rest.chunks(2) {
        let [SyntaxElement::Node(node), SyntaxElement::Token(sep)] = pair else {
            return None;
        };
        if node.kind() != USES_ITEM || !matches!(sep.kind(), COMMA | SEMICOLON) {
            return None;
        }
        let first = first_token(node)?;
        let last = significant_tokens(node).last()?;
        let (first_i, last_i, sep_i) = (f.index(&first), f.index(&last), f.index(sep));
        if (first_i..sep_i).any(|j| matches!(f.tok(j).kind(), DIRECTIVE | INACTIVE)) {
            return None;
        }
        // The comments on the line of the item before its `,` / `;` stay there
        let inline_end = (last_i + 1..sep_i)
            .find(|&j| matches!(f.tok(j).kind(), NEWLINE | LINE_COMMENT | DOC_COMMENT))
            .unwrap_or(sep_i);
        let mut name = String::new();
        for token in significant_tokens(node).take_while(|t| !matches!(t.kind(), AS_KW | IN_KW)) {
            name.push_str(token.text());
        }
        entries.push(Entry {
            node: node.clone(),
            first,
            first_i,
            last_i,
            sep: sep.clone(),
            sep_i,
            inline_end,
            trail_end: same_line_end(f, sep_i + 1),
            key: uses_sort_key(&name),
            kept: f.kept_off(first_i),
        });
    }
    (!entries.is_empty()).then_some(entries)
}

/// The groups of `entries` sorted on their own, as ranges of `entries`: a group ends before a
/// boundary in the trivia before an item, and the items in a range `puy-fmt: off` keeps are
/// groups of their own, kept in order.
fn groups(f: &Fmt<'_>, entries: &[Entry]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..entries.len() {
        let boundary = entries[i].kept
            || entries[i - 1].kept
            || boundary_end(f, entries[i - 1].trail_end, entries[i].first_i).is_some();
        if boundary {
            out.push(start..i);
            start = i;
        }
    }
    out.push(start..entries.len());
    out
}

/// The index after the last boundary among the trivia `from..to`: a directive, an inactive branch
/// or the line break ending a blank line. `None` when there is none.
fn boundary_end(f: &Fmt<'_>, from: usize, to: usize) -> Option<usize> {
    let mut end = None;
    let mut after_newline = false;
    for j in from..to {
        match f.tok(j).kind() {
            DIRECTIVE | INACTIVE => end = Some(j + 1),
            NEWLINE if after_newline => end = Some(j + 1),
            WHITESPACE => continue,
            _ => {}
        }
        after_newline = f.tok(j).kind() == NEWLINE;
    }
    end
}

/// The index after the spaces and comments from `from` on the same line (before a line break,
/// directive or significant token).
fn same_line_end(f: &Fmt<'_>, from: usize) -> usize {
    let mut j = from;
    while matches!(
        f.tok(j).kind(),
        WHITESPACE | LINE_COMMENT | DOC_COMMENT | BLOCK_COMMENT
    ) {
        j += 1;
    }
    j
}

/// The clause laid out in the order written: when the items cannot be sorted ([`entries`]).
fn in_order(
    f: &mut Fmt<'_>,
    keyword: &SyntaxToken,
    rest: &[SyntaxElement],
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    f.token(keyword, sep, out)?;
    let mut body = Vec::new();
    let mut first = true;
    for part in rest {
        match part {
            SyntaxElement::Node(c) if c.kind() == USES_ITEM => {
                f.node(c, if first { Sep::FIRST } else { Sep::ITEM }, &mut body)?;
                first = false;
            }
            SyntaxElement::Token(t) if matches!(t.kind(), COMMA | SEMICOLON) && !first => {
                f.token(t, Sep::Tight, &mut body)?;
            }
            _ => return None,
        }
    }
    out.push(Doc::indent(1, Doc::concat(body)));
    Some(())
}
