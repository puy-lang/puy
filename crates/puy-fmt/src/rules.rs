//! The formatting rules (`docs/design/formatter.md` 3.2, 3.4, chapter 4, `docs/spec/fmt.md`
//! chapters 1 and 2): one function for each kind of CST node, building its [`Doc`].
//!
//! The rules emit the significant tokens of the file in order, each with a [`Sep`] saying how it
//! is laid out after the one before. The trivia between two significant tokens (the *gap*:
//! comments, directives, blank lines) are placed here, from their positions, whatever node of
//! the CST holds them (`docs/spec/grammar.md` 2.3). A node no rule lays out, or one whose gaps
//! the rules cannot place, is kept as its original text ([`Doc::Verbatim`]) and listed as
//! [`UnformattedReason::Unsupported`], so that a missing rule never breaks the source.
//!
//! The rules themselves are in [`crate::decl`] (files and declarations), [`crate::stmt`]
//! (statements) and [`crate::expr`] (expressions and the other parts laid out on one line).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use SyntaxKind::*;
use puy_core::directives::Placement;
use puy_core::source::{TextRange, TextSize};
use puy_core::syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use crate::doc::Doc;
use crate::names::Names;
use crate::nesting::Nesting;
use crate::{Unformatted, UnformattedReason, decl, expr, stmt, uses};

/// How a significant token is laid out after the one before it (and the gap between them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sep {
    /// Right after it. The gap may hold block comments on the same line only.
    Tight,
    /// One space. The gap may hold block comments on the same line only.
    Space,
    /// [`Doc::Line`]: a space, or a line break when the enclosing group breaks. The gap may hold
    /// block comments on the same line only.
    Soft,
    /// One space, the line breaks of the gap dropped; the gap holds no comment (`else if`).
    Join,
    /// A place where a line may break inside an expression, a list or a heading
    /// (`docs/design/formatter.md` 3.4, 3.5): [`Doc::Line`] or [`Doc::SoftLine`], or a line
    /// break that stays when the author wrote one there, the gap holds a line comment or a
    /// comment on its own line, or [`Wrap::force`] asks for it.
    Wrap(Wrap),
    /// On a new line.
    Line(LineSep),
    /// The first token of the file: on the first line, after the comments before it.
    Start,
}

/// The details of [`Sep::Wrap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wrap {
    /// Nothing when the line does not break ([`Doc::SoftLine`]), rather than a space.
    pub(crate) soft: bool,
    /// Breaks the line whatever the gap holds (a list the author broke elsewhere).
    pub(crate) force: bool,
    /// The token closes a list (`)`): the comments on their own lines before it are indented one
    /// level deeper, as the last lines of the list.
    pub(crate) close: bool,
    /// The token starts the operand after a binary operator: the block comments written on its
    /// line stay on it when the line breaks (`docs/spec/fmt.md` 2.6). Anywhere else a comment
    /// that starts a line goes on a line of its own.
    pub(crate) operand: bool,
}

impl Wrap {
    /// A space or a line break.
    pub(crate) const LINE: Wrap = Wrap {
        soft: false,
        force: false,
        close: false,
        operand: false,
    };
}

/// The details of [`Sep::Line`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LineSep {
    /// A blank line written right after the previous token is kept (as one).
    pub(crate) lead_blank: bool,
    /// A blank line written right before the token is kept (as one).
    pub(crate) trail_blank: bool,
    /// The gap is a boundary for directives (`docs/spec/directives.md` 3.1).
    pub(crate) boundary: bool,
    /// The token closes a block (`end`, `until`, `else`): the comments and directives before it
    /// are indented one level deeper, as the last lines of the block (`docs/design/formatter.md`
    /// 4.1).
    pub(crate) close: bool,
}

impl Sep {
    /// An item of a list (a declaration, a statement) after another.
    pub(crate) const ITEM: Sep = Sep::Line(LineSep {
        lead_blank: true,
        trail_blank: true,
        boundary: true,
        close: false,
    });
    /// The first item of a block: no blank line right after the opening token.
    pub(crate) const FIRST: Sep = Sep::Line(LineSep {
        lead_blank: false,
        trail_blank: true,
        boundary: true,
        close: false,
    });
    /// A line break inside a statement (`then` and `begin`), where no blank line is kept and a
    /// directive is not at a boundary.
    pub(crate) const BREAK: Sep = Sep::Line(LineSep {
        lead_blank: false,
        trail_blank: false,
        boundary: false,
        close: false,
    });
    /// `else` on its own line.
    pub(crate) const BREAK_CLOSE: Sep = Sep::Line(LineSep {
        lead_blank: false,
        trail_blank: false,
        boundary: false,
        close: true,
    });

    /// The token closing a block (`end`, `until`) after its items (`items`: whether it has any;
    /// no blank line is kept right after the opening token).
    pub(crate) fn close(items: bool) -> Sep {
        Sep::Line(LineSep {
            lead_blank: items,
            trail_blank: false,
            boundary: true,
            close: true,
        })
    }
}

/// A comment, directive or inactive branch in a gap.
#[derive(Clone)]
struct Item {
    tok: SyntaxToken,
    kind: ItemKind,
    /// On a new line: a line break between it and what is before it.
    newline_before: bool,
    /// A blank line between it and what is before it.
    blank_before: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    /// A comment, or a directive whose position does not matter (`{$DEFINE}`, `{$MESSAGE}`, ...:
    /// those without a placement), placed like a comment (`docs/design/formatter.md` 4.6).
    Comment,
    /// A conditional or switch directive: on its own line.
    Directive,
    /// An inactive branch.
    Inactive,
}

/// A run of the trivia of a gap: `toks[range]`.
#[derive(Debug, Clone)]
pub(crate) struct GapPart {
    pub(crate) range: Range<usize>,
    /// Trivia moved away from where they were written (the comments of a `uses` item sorted,
    /// `docs/spec/fmt.md` 8.2): each comment goes on a line of its own, and no blank line is kept
    /// inside the run.
    pub(crate) moved: bool,
}

impl GapPart {
    /// Trivia laid out as written.
    pub(crate) fn written(range: Range<usize>) -> GapPart {
        GapPart {
            range,
            moved: false,
        }
    }
}

/// The trivia between two significant tokens.
struct Gap {
    items: Vec<Item>,
    /// A line break between the last item (or the previous token) and the next token.
    newline_before_next: bool,
    blank_before_next: bool,
}

impl Item {
    /// Whether it can be on a line with tokens after it: a block comment (or a directive placed
    /// like one) without a line break.
    fn fits_in_line(&self) -> bool {
        self.kind == ItemKind::Comment
            && matches!(self.tok.kind(), BLOCK_COMMENT | DIRECTIVE)
            && !self.tok.text().contains(['\n', '\r'])
    }
}

impl Gap {
    /// The gap split before the comments written on the line of the next token: what goes on the
    /// lines before it, and those comments. There are none when the next token starts its line or
    /// one of them cannot be followed by a token.
    fn split_next_line(&self) -> (Gap, &[Item]) {
        let start = self
            .items
            .iter()
            .rposition(|i| i.newline_before)
            .unwrap_or(0);
        let (before, on_line) = self.items.split_at(start);
        let (before, on_line) =
            if self.newline_before_next || !on_line.iter().all(Item::fits_in_line) {
                (&self.items[..], &[][..])
            } else {
                (before, on_line)
            };
        let before = Gap {
            items: before.to_vec(),
            newline_before_next: true,
            // The blank line before the comments split off, or that of the gap as it is
            blank_before_next: on_line
                .first()
                .map_or(self.blank_before_next, |i| i.blank_before),
        };
        (before, on_line)
    }
}

/// What the rules need of the whole file, and what they have emitted so far.
pub(crate) struct Fmt<'a> {
    source: &'a str,
    /// All the tokens of the file, trivia included, in order.
    toks: Vec<SyntaxToken>,
    /// The index in `toks` of each significant token, by its start.
    sig: HashMap<TextSize, usize>,
    /// The index in `toks` of the last token emitted (its gap is placed).
    last: Option<usize>,
    pub(crate) unformatted: Vec<Unformatted>,
    placements: &'a [(TextSize, Placement)],
    /// The conditional blocks.
    blocks: Nesting<()>,
    /// The positions the parser reported W0005 at (directives outside a boundary), sorted.
    non_boundary: &'a [TextSize],
    /// The index in `toks` of a significant token whose gap [`Fmt::lead`] has placed already.
    led: Option<usize>,
    /// The spelling of the names of the file.
    names: Names,
    /// The ranges `puy-fmt: off` keeps as they are (`docs/spec/fmt.md` 5.4): the index in `toks`
    /// of their first significant token, and of their last.
    off: HashMap<usize, usize>,
    /// The index in `toks` of the last token of the range kept by `puy-fmt: off` last output: the
    /// tokens up to it are out already, and the rules emit nothing for them.
    skip_upto: Option<usize>,
    /// The inactive branches (by start) formatted in another reading of the file
    /// (`docs/spec/fmt.md` 5.3): nothing is output for them, the lines are joined in later.
    filled: &'a HashSet<TextSize>,
}

/// The parts of the directive processing the rules use, and what the formatter decided of the
/// ranges to keep.
pub(crate) struct DirectiveInfo<'a> {
    pub(crate) placements: &'a [(TextSize, Placement)],
    pub(crate) blocks: &'a [TextRange],
    /// Sorted.
    pub(crate) non_boundary: &'a [TextSize],
    /// The ranges `puy-fmt: off` keeps: the starts of their first and last significant tokens.
    pub(crate) off: &'a [(TextSize, TextSize)],
    /// The inactive branches formatted in another reading, by start.
    pub(crate) filled: &'a HashSet<TextSize>,
}

/// The whole file (`docs/spec/fmt.md` 2.1): its byte order mark and `#!` line, its one top-level
/// node, the comments after it and one line break.
/// All the tokens of `root`, trivia included, in order.
pub(crate) fn all_tokens(root: &SyntaxNode) -> Vec<SyntaxToken> {
    root.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .collect()
}

/// The whole file: `root`, whose tokens are `toks` ([`all_tokens`]).
pub(crate) fn source_file(
    root: &SyntaxNode,
    toks: Vec<SyntaxToken>,
    source: &str,
    info: DirectiveInfo<'_>,
) -> (Doc, Vec<Unformatted>) {
    let sig = toks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.kind().is_trivia())
        .map(|(i, t)| (t.text_range().start(), i))
        .collect::<HashMap<TextSize, usize>>();
    let off = info
        .off
        .iter()
        .filter_map(|(a, b)| Some((*sig.get(a)?, *sig.get(b)?)))
        .collect();
    let names = Names::new(&toks);
    let mut f = Fmt {
        source,
        toks,
        sig,
        last: None,
        unformatted: Vec::new(),
        placements: info.placements,
        blocks: Nesting::new(info.blocks.iter().map(|&b| (b, ()))),
        non_boundary: info.non_boundary,
        led: None,
        names,
        off,
        skip_upto: None,
        filled: info.filled,
    };
    let mut out = Vec::new();
    let laid_out = f.file(root, &mut out);
    if laid_out.is_none() {
        // Only a gap at the top level the rules cannot place gets here (an inactive branch that
        // starts on the line of its directive): keep it all
        let text = root.text().to_string();
        let kept = text.trim_end_matches([' ', '\t', '\r', '\n']);
        let unformatted = vec![Unformatted {
            range: TextRange::at(0.into(), TextSize::of(kept)),
            reason: UnformattedReason::Unsupported,
        }];
        return (
            Doc::concat(vec![Doc::verbatim(kept), Doc::HardLine]),
            unformatted,
        );
    }
    (Doc::concat(out), f.unformatted)
}

impl Fmt<'_> {
    fn file(&mut self, root: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
        // The byte order mark is kept and the `#!` line stays first (`docs/design/formatter.md` 4.4)
        let mut first = Sep::Start;
        for (i, t) in self.toks.iter().enumerate() {
            match t.kind() {
                BOM => {
                    out.push(Doc::text(t.text()));
                    self.last = Some(i);
                }
                SHEBANG => {
                    out.push(Doc::text(t.text().trim_end()));
                    self.last = Some(i);
                    first = Sep::FIRST;
                }
                WHITESPACE | NEWLINE => {}
                _ => break,
            }
        }
        let parts = parts(root);
        match parts.as_slice() {
            [] => {}
            [SyntaxElement::Node(top)] => self.node(top, first, out)?,
            _ => return None,
        }
        // The comments after the last token, then one line break
        let eof = self.toks.len() - 1;
        let ls = LineSep {
            lead_blank: true,
            trail_blank: false,
            boundary: true,
            close: false,
        };
        let gap = self.gap(eof);
        let start = self.last.is_none() || first == Sep::Start && self.no_text_yet(out);
        self.place_line_gap(&gap, ls, !start, false, out)?;
        out.push(Doc::HardLine);
        Some(())
    }

    /// Whether nothing but a byte order mark has been output.
    fn no_text_yet(&self, out: &[Doc]) -> bool {
        out.iter()
            .all(|d| matches!(d, Doc::Text(s) if s.chars().all(|c| c == '\u{FEFF}')))
    }

    /// Lays out `n` by the rule for its kind, or keeps it as it is when there is none or the rule
    /// cannot place its gaps. `sep` is the layout of its first token.
    ///
    /// A directive outside a boundary (W0005) keeps the smallest item of a list holding it
    /// (`docs/spec/fmt.md` 5.2): a node not laid out as an item gives up, and the item around it
    /// is kept.
    pub(crate) fn node(&mut self, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        if let Some(first) = first_token(n) {
            let i = self.index(&first);
            if self.skipped(i) {
                return Some(());
            }
            if let Some(&end) = self.off.get(&i) {
                return self.keep_off(i, end, sep, out);
            }
        }
        let (last, led, skip_upto, len, unformatted) = (
            self.last,
            self.led,
            self.skip_upto,
            out.len(),
            self.unformatted.len(),
        );
        let item = match sep {
            Sep::Line(ls) => ls.boundary,
            Sep::Start => true,
            _ => false,
        };
        // An item followed on its line by an inactive branch that cannot be laid out is kept
        // with it, up to the directive closing the branch (`docs/spec/fmt.md` 2.7)
        if self.rule(n, sep, out).is_some()
            && !(item && self.last.is_some_and(|i| self.stuck_after(i)))
        {
            return Some(());
        }
        self.last = last;
        self.led = led;
        self.skip_upto = skip_upto;
        out.truncate(len);
        self.unformatted.truncate(unformatted);
        if !item && self.non_boundary_in(n) {
            return None;
        }
        self.verbatim(n, sep, out)
    }

    /// Whether the token at `i` is in a range `puy-fmt: off` kept, output already.
    fn skipped(&self, i: usize) -> bool {
        self.skip_upto.is_some_and(|end| i <= end)
    }

    /// The range `puy-fmt: off` keeps, from the significant token at `first` to the one at
    /// `last`, as it is (`docs/spec/fmt.md` 5.4). The marker before it is placed as a comment.
    fn keep_off(&mut self, first: usize, last: usize, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        self.place_gap(first, sep, out)?;
        let range = TextRange::new(
            self.toks[first].text_range().start(),
            self.toks[last].text_range().end(),
        );
        self.unformatted.push(Unformatted {
            range,
            reason: UnformattedReason::FmtOff,
        });
        out.push(Doc::verbatim(&self.source[range]));
        self.last = Some(last);
        self.skip_upto = Some(last);
        Some(())
    }

    /// Whether a directive or inactive branch outside a boundary (W0005) is among the tokens of
    /// `n`.
    fn non_boundary_in(&self, n: &SyntaxNode) -> bool {
        let mut tokens = significant_tokens(n);
        let Some(first) = tokens.next() else {
            return false;
        };
        let last = tokens.last().unwrap_or_else(|| first.clone());
        self.non_boundary_between(self.index(&first), self.index(&last))
    }

    /// Whether a directive or inactive branch outside a boundary is among `toks[a..=b]`.
    fn non_boundary_between(&self, a: usize, b: usize) -> bool {
        self.toks[a..=b]
            .iter()
            .any(|t| matches!(t.kind(), DIRECTIVE | INACTIVE) && self.outside_boundary(t))
    }

    fn rule(&mut self, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        match n.kind() {
            PROGRAM => decl::program(self, n, sep, out),
            UNIT => decl::unit(self, n, sep, out),
            SCRIPT => decl::script(self, n, sep, out),
            INTERFACE_SECTION | IMPLEMENTATION_SECTION => decl::unit_section(self, n, sep, out),
            USES_CLAUSE => uses::uses(self, n, sep, out),
            CONST_SECTION | VAR_SECTION | TYPE_SECTION | RESOURCESTRING_SECTION => {
                decl::section(self, n, sep, out)
            }
            ROUTINE_DECL | ROUTINE_HEADER_DECL | METHOD_DECL => decl::routine(self, n, sep, out),
            CLASS_VAR_SECTION => decl::section(self, n, sep, out),
            INIT_SECTION | FINAL_SECTION => stmt::init_section(self, n, sep, out),
            COMPOUND_STMT => stmt::compound(self, n, sep, out),
            IF_STMT => stmt::if_stmt(self, n, sep, out),
            WHILE_STMT | FOR_STMT | EXCEPTION_HANDLER => stmt::loop_stmt(self, n, sep, out),
            CASE_STMT => stmt::case_stmt(self, n, sep, out),
            CASE_ARM => stmt::case_arm(self, n, sep, out),
            TRY_STMT => stmt::try_stmt(self, n, sep, out),
            REPEAT_STMT => stmt::repeat_stmt(self, n, sep, out),
            _ => expr::inline(self, n, sep, out),
        }
    }

    /// `n` as its original text, from its first significant token to its last, listed as
    /// unsupported (`docs/spec/fmt.md` 1.4). Its line breaks become `LF`; the lines after the
    /// first keep their own indentation.
    fn verbatim(&mut self, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        let mut tokens = significant_tokens(n);
        let Some(first) = tokens.next() else {
            return Some(());
        };
        let last = tokens.last().unwrap_or_else(|| first.clone());
        self.verbatim_range(&first, &last, sep, out)
    }

    /// The source from the significant token `first` to `last` as it is ([`Fmt::verbatim`]).
    pub(crate) fn verbatim_range(
        &mut self,
        first: &SyntaxToken,
        last: &SyntaxToken,
        sep: Sep,
        out: &mut Vec<Doc>,
    ) -> Option<()> {
        let first_index = self.index(first);
        if self.skipped(first_index) {
            return Some(());
        }
        self.place_gap(first_index, sep, out)?;
        let start = first.text_range().start();
        let end_index = self.closing_directives(start, self.index(last));
        let range = TextRange::new(start, self.toks[end_index].text_range().end());
        let reason = if self.non_boundary_between(first_index, end_index) {
            UnformattedReason::NonBoundaryDirective
        } else {
            UnformattedReason::Unsupported
        };
        self.unformatted.push(Unformatted { range, reason });
        out.push(Doc::verbatim(&self.source[range]));
        self.last = Some(end_index);
        Some(())
    }

    /// The index of the last token of the conditional directives and inactive branches right
    /// after `toks[end]`, on its line, of the blocks opened at `start` or later: those go with a
    /// range kept from `start` to `toks[end]` (`X := 1 {$IFDEF A} + 2 {$ENDIF}`,
    /// `docs/spec/fmt.md` 1.4), with the block comments on the line between them. `end` when
    /// there are none.
    fn closing_directives(&self, start: TextSize, end: usize) -> usize {
        let mut end_index = end;
        for (i, t) in self.toks.iter().enumerate().skip(end + 1) {
            match (t.kind(), self.placement(t)) {
                (WHITESPACE, _) => {}
                (BLOCK_COMMENT, _) if !t.text().contains(['\n', '\r']) => {}
                (DIRECTIVE | INACTIVE, Some(Placement::Conditional { block_start }))
                    if block_start >= start =>
                {
                    end_index = i;
                }
                _ => break,
            }
        }
        end_index
    }

    /// Whether an inactive branch the gap after the token at `i` cannot place starts on the line
    /// of `toks[i]`: one not formatted in another reading that starts on the line of its
    /// directive, or whose next directive does not start a line (`procedure P; {$IFDEF X}
    /// inline; {$ENDIF}`). The item ending at `toks[i]` is kept with it (`docs/spec/fmt.md` 2.7).
    pub(crate) fn stuck_after(&self, i: usize) -> bool {
        let end = self.closing_directives(self.toks[i].text_range().end(), i);
        self.toks[i + 1..=end].iter().any(|t| {
            t.kind() == INACTIVE
                && !self.filled.contains(&t.text_range().start())
                && inactive_doc(t.text()).is_none()
        })
    }

    /// Whether a directive or inactive branch is between the significant tokens `a` and `b`.
    pub(crate) fn directive_between(&self, a: &SyntaxToken, b: &SyntaxToken) -> bool {
        self.toks[self.index(a) + 1..self.index(b)]
            .iter()
            .any(|t| matches!(t.kind(), DIRECTIVE | INACTIVE) && self.placement(t).is_some())
    }

    /// Places the gap before the significant token `t` laid out by `sep`, without `t`: the token
    /// emitted next, `t`, adds no gap whatever its own layout. Lets a rule put the line break and
    /// comments before a part outside the indentation of the part's continuation lines.
    pub(crate) fn lead(&mut self, t: &SyntaxToken, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        let i = self.index(t);
        if self.skipped(i) {
            return Some(());
        }
        self.place_gap(i, sep, out)?;
        self.last = i.checked_sub(1);
        self.led = Some(i);
        Some(())
    }

    /// Whether the author broke the line, or wrote a comment, between the significant token `t`
    /// and the one before it.
    pub(crate) fn written_break(&self, t: &SyntaxToken) -> bool {
        self.written_gap(t).iter().any(|t| {
            matches!(
                t.kind(),
                NEWLINE | LINE_COMMENT | DOC_COMMENT | BLOCK_COMMENT | DIRECTIVE | INACTIVE
            )
        })
    }

    /// Whether a comment or directive is between the significant token `t` and the one before it.
    pub(crate) fn comment_before(&self, t: &SyntaxToken) -> bool {
        self.written_gap(t).iter().any(|t| {
            matches!(
                t.kind(),
                LINE_COMMENT | DOC_COMMENT | BLOCK_COMMENT | DIRECTIVE | INACTIVE
            )
        })
    }

    /// The trivia between the significant token `t` and the one before it.
    fn written_gap(&self, t: &SyntaxToken) -> &[SyntaxToken] {
        let next = self.index(t);
        let start = self.toks[..next]
            .iter()
            .rposition(|t| !t.kind().is_trivia())
            .map_or(0, |i| i + 1);
        &self.toks[start..next]
    }

    /// The significant token before `t` in the file.
    pub(crate) fn token_before(&self, t: &SyntaxToken) -> Option<&SyntaxToken> {
        self.toks[..self.index(t)]
            .iter()
            .rev()
            .find(|t| !t.kind().is_trivia())
    }

    /// Emits the significant token `t` laid out by `sep` after the previous one, with the gap
    /// between them.
    pub(crate) fn token(&mut self, t: &SyntaxToken, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        let i = self.index(t);
        if self.skipped(i) {
            return Some(());
        }
        self.place_gap(i, sep, out)?;
        out.push(self.token_doc(t));
        self.last = Some(i);
        Some(())
    }

    /// Whether the significant token `t` is on the same line as the last token emitted: no line
    /// break in the gap before it.
    pub(crate) fn same_line(&self, t: &SyntaxToken) -> bool {
        let gap = self.gap(self.index(t));
        !gap.newline_before_next && gap.items.iter().all(|i| !i.newline_before)
    }

    /// Whether the gap before `t` holds no comment or directive.
    pub(crate) fn plain_gap(&self, t: &SyntaxToken) -> bool {
        self.gap(self.index(t)).items.is_empty()
    }

    /// The source text of `range`.
    pub(crate) fn text(&self, range: TextRange) -> &str {
        &self.source[range]
    }

    /// The token at `i` of all the tokens of the file, trivia included.
    pub(crate) fn tok(&self, i: usize) -> &SyntaxToken {
        &self.toks[i]
    }

    /// The index of the last token emitted (its gap placed), if any.
    pub(crate) fn last(&self) -> Option<usize> {
        self.last
    }

    /// Records that the tokens up to `toks[i]` are emitted.
    pub(crate) fn set_last(&mut self, i: usize) {
        self.last = Some(i);
    }

    /// Whether the token at `i` is in a range `puy-fmt: off` keeps (`docs/spec/fmt.md` 5.4).
    pub(crate) fn kept_off(&self, i: usize) -> bool {
        self.off.iter().any(|(&a, &b)| a <= i && i <= b)
    }

    pub(crate) fn index(&self, t: &SyntaxToken) -> usize {
        *self
            .sig
            .get(&t.text_range().start())
            .expect("the rules emit the significant tokens of the tree")
    }

    fn token_doc(&self, t: &SyntaxToken) -> Doc {
        let text = t.text();
        if t.kind() == STRING_LIT && text.contains(['\n', '\r']) {
            // The indentation of the source line the literal starts on, in characters (a tab is
            // one, as the lexer counts what it strips: `docs/spec/lexical.md` 3.5)
            let start = usize::from(t.text_range().start());
            let line_start = self.source[..start]
                .rfind(['\n', '\r'])
                .map_or(0, |i| i + 1);
            let line = &self.source[line_start..start];
            let source_indent = line.len() - line.trim_start_matches([' ', '\t']).len();
            return Doc::Multiline {
                text: text.replace("\r\n", "\n").replace('\r', "\n"),
                source_indent,
            };
        }
        // Reserved words, directives and the names of `System` (`docs/spec/fmt.md` chapter 4)
        match self.names.spelling(t) {
            Some(spelled) => Doc::text(spelled),
            None => Doc::text(text),
        }
    }

    /// The trivia between the last token emitted and the token at `next`.
    fn gap(&self, next: usize) -> Gap {
        let start = self.last.map_or(0, |i| i + 1);
        self.gap_of(&[GapPart::written(start..next)])
    }

    /// The trivia of `parts`, one after the other, as one gap.
    fn gap_of(&self, parts: &[GapPart]) -> Gap {
        let mut items: Vec<Item> = Vec::new();
        let mut newlines = 0;
        let runs = parts
            .iter()
            .flat_map(|p| self.toks[p.range.clone()].iter().map(move |t| (t, p.moved)));
        for (t, moved) in runs {
            let kind = match t.kind() {
                NEWLINE => {
                    newlines = if moved { newlines.max(1) } else { newlines + 1 };
                    continue;
                }
                LINE_COMMENT | DOC_COMMENT | BLOCK_COMMENT => ItemKind::Comment,
                DIRECTIVE if self.placement(t).is_some() => ItemKind::Directive,
                DIRECTIVE => ItemKind::Comment,
                INACTIVE => ItemKind::Inactive,
                _ => continue, // spaces (the byte order mark and `#!` line are placed first)
            };
            let after_line_comment = items
                .last()
                .is_some_and(|i| matches!(i.tok.kind(), LINE_COMMENT | DOC_COMMENT));
            items.push(Item {
                tok: t.clone(),
                kind,
                newline_before: newlines > 0 || after_line_comment || moved,
                blank_before: newlines > 1,
            });
            newlines = 0;
        }
        let after_line_comment = items
            .last()
            .is_some_and(|i| matches!(i.tok.kind(), LINE_COMMENT | DOC_COMMENT));
        Gap {
            items,
            newline_before_next: newlines > 0 || after_line_comment,
            blank_before_next: newlines > 1,
        }
    }

    fn placement(&self, t: &SyntaxToken) -> Option<Placement> {
        let pos = t.text_range().start();
        self.placements
            .binary_search_by_key(&pos, |(p, _)| *p)
            .ok()
            .map(|i| self.placements[i].1)
    }

    /// Whether the parser found the directive or inactive branch `t` outside a boundary (W0005).
    fn outside_boundary(&self, t: &SyntaxToken) -> bool {
        let key = match self.placement(t) {
            Some(Placement::Conditional { block_start }) => block_start,
            _ => t.text_range().start(),
        };
        self.non_boundary.binary_search(&key).is_ok()
    }

    /// How deep the directive `t` is in conditional blocks (`docs/design/formatter.md` 4.6): the
    /// blocks around it, its own block not counted for `{$IF}`, `{$ELSE}` and `{$ENDIF}`.
    fn directive_depth(&self, t: &SyntaxToken) -> u16 {
        let key = match self.placement(t) {
            Some(Placement::Conditional { block_start }) => block_start,
            _ => t.text_range().start(),
        };
        let depth = self
            .blocks
            .before(key)
            .filter(|(b, _)| b.start() < key && key < b.end())
            .count();
        u16::try_from(depth).unwrap_or(u16::MAX)
    }

    /// Places the gap before the token at `next`, laid out by `sep`. `None` when the gap holds
    /// what `sep` cannot place (a line break or line comment between tokens kept on one line, a
    /// directive outside a boundary).
    fn place_gap(&mut self, next: usize, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        if self.led.take() == Some(next) {
            return Some(());
        }
        let gap = self.gap(next);
        self.place(&gap, sep, out)
    }

    /// Places the trivia of `parts` as the gap before the significant token `t` laid out by
    /// `sep`, in place of the trivia written before it ([`Fmt::lead`]): `t` is emitted next with
    /// no gap. The caller emits every token of the parts once, in some order, and sets
    /// [`Fmt::set_last`] after them.
    pub(crate) fn lead_with(
        &mut self,
        t: &SyntaxToken,
        parts: &[GapPart],
        sep: Sep,
        out: &mut Vec<Doc>,
    ) -> Option<()> {
        let gap = self.gap_of(parts);
        self.place(&gap, sep, out)?;
        let i = self.index(t);
        self.last = i.checked_sub(1);
        self.led = Some(i);
        Some(())
    }

    /// Places `gap` laid out by `sep` ([`Fmt::place_gap`]).
    fn place(&mut self, gap: &Gap, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
        let inline = |item: &Item| !item.newline_before && item.fits_in_line();
        match sep {
            Sep::Tight | Sep::Space | Sep::Soft => {
                // A line break where none can be is dropped, unless comments are in the gap
                // (`docs/spec/fmt.md` 3.1)
                if gap.newline_before_next && !gap.items.is_empty() {
                    return None;
                }
                if !gap.items.iter().all(inline) {
                    return None;
                }
                let first = match sep {
                    Sep::Soft => Doc::Line,
                    _ if gap.items.is_empty() && sep == Sep::Tight => return Some(()),
                    _ => Doc::text(" "),
                };
                out.push(first);
                inline_comments(&gap.items, out);
                Some(())
            }
            Sep::Join => {
                if !gap.items.is_empty() {
                    return None;
                }
                out.push(Doc::text(" "));
                Some(())
            }
            Sep::Wrap(w) => {
                if w.force || gap.newline_before_next || !gap.items.iter().all(inline) {
                    let ls = LineSep {
                        lead_blank: false,
                        trail_blank: false,
                        boundary: false,
                        close: w.close,
                    };
                    if !w.operand {
                        return self.place_line_gap(gap, ls, true, true, out);
                    }
                    let (before, on_line) = gap.split_next_line();
                    // A blank line between two comments is kept, whichever line the second is on
                    let ls = LineSep {
                        trail_blank: !on_line.is_empty(),
                        ..ls
                    };
                    self.place_line_gap(&before, ls, true, true, out)?;
                    inline_comments(on_line, out);
                    return Some(());
                }
                out.push(if w.soft { Doc::SoftLine } else { Doc::Line });
                inline_comments(&gap.items, out);
                Some(())
            }
            Sep::Line(ls) => self.place_line_gap(gap, ls, true, true, out),
            Sep::Start => {
                let ls = LineSep {
                    lead_blank: false,
                    trail_blank: true,
                    boundary: true,
                    close: false,
                };
                let any = !gap.items.is_empty();
                self.place_line_gap(gap, ls, false, any, out)
            }
        }
    }

    /// Places a gap whose next token goes on a new line (`docs/design/formatter.md` 4.1, 4.3,
    /// 4.6): the comments on the line of the previous token after it, each other comment and each
    /// directive on its own line, at most one blank line where one was written. `first_break`:
    /// whether a line break is needed before the first own-line item (not at the start of the
    /// file); `final_break`: whether to end with the line break before the next token.
    fn place_line_gap(
        &mut self,
        gap: &Gap,
        ls: LineSep,
        first_break: bool,
        final_break: bool,
        out: &mut Vec<Doc>,
    ) -> Option<()> {
        let mut body: Vec<Doc> = Vec::new();
        let mut at_start = !first_break;
        for (i, item) in gap.items.iter().enumerate() {
            let blank_ok = i > 0 || ls.lead_blank;
            match item.kind {
                ItemKind::Comment if !item.newline_before => {
                    if !at_start {
                        body.push(Doc::text(" "));
                    }
                    body.push(comment_doc(&item.tok));
                }
                ItemKind::Comment => {
                    if !at_start {
                        body.push(Doc::HardLine);
                        if item.blank_before && blank_ok {
                            body.push(Doc::HardLine);
                        }
                    }
                    body.push(comment_doc(&item.tok));
                }
                ItemKind::Directive => {
                    if !ls.boundary || self.outside_boundary(&item.tok) {
                        return None;
                    }
                    let mut line = Vec::new();
                    if !at_start {
                        if item.blank_before && blank_ok {
                            body.push(Doc::HardLine);
                        }
                        line.push(Doc::HardLine);
                    }
                    line.push(Doc::text(item.tok.text().trim_end()));
                    // Where the lines of a branch formatted in another reading go
                    line.push(Doc::Mark(item.tok.text_range().start()));
                    body.push(Doc::indent(
                        self.directive_depth(&item.tok),
                        Doc::concat(line),
                    ));
                }
                ItemKind::Inactive => {
                    if !ls.boundary || self.outside_boundary(&item.tok) {
                        return None;
                    }
                    if !self.filled.contains(&item.tok.text_range().start()) {
                        body.push(inactive_doc(item.tok.text())?);
                    }
                }
            }
            at_start = false;
        }
        if ls.close {
            out.push(Doc::indent(1, Doc::concat(body)));
        } else {
            out.extend(body);
        }
        if final_break && !at_start {
            let blank_ok = ls.trail_blank && (!gap.items.is_empty() || ls.lead_blank);
            if gap.blank_before_next && blank_ok {
                out.push(Doc::HardLine);
            }
            out.push(Doc::HardLine);
        }
        Some(())
    }
}

/// Comments on the line of the token after them, each followed by a space.
fn inline_comments(items: &[Item], out: &mut Vec<Doc>) {
    for item in items {
        out.push(comment_doc(&item.tok));
        out.push(Doc::text(" "));
    }
}

/// A comment as it is, but for the spaces at the ends of its lines (`docs/design/formatter.md`
/// 4.2). A comment over several lines keeps the indentation of its lines after the first.
pub(crate) fn comment_doc(t: &SyntaxToken) -> Doc {
    let text = t.text().replace("\r\n", "\n").replace('\r', "\n");
    if !text.contains('\n') {
        return Doc::text(text.trim_end());
    }
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    Doc::Verbatim(lines.join("\n"))
}

/// An inactive branch: the lines between its directives as they are (`docs/spec/fmt.md` 2.6).
/// `None` when it does not start on the line after its directive or the next directive does not
/// start a line.
fn inactive_doc(text: &str) -> Option<Doc> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let (head, rest) = text.split_at(text.find('\n')?);
    let (lines, tail) = rest.split_at(rest.rfind('\n')?);
    let blank = |s: &str| s.chars().all(|c| matches!(c, ' ' | '\t'));
    if !blank(head) || !blank(&tail[1..]) {
        return None;
    }
    Some(Doc::Verbatim(lines.to_string()))
}

/// The children of `n` but for its trivia.
pub(crate) fn parts(n: &SyntaxNode) -> Vec<SyntaxElement> {
    n.children_with_tokens()
        .filter(|e| !e.kind().is_trivia() && e.kind() != EOF)
        .collect()
}

/// The significant tokens of `n`, in order (not `EOF`).
pub(crate) fn significant_tokens(n: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> + use<> {
    n.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|t| !t.kind().is_trivia() && t.kind() != EOF)
}

/// The first significant token of `n`.
pub(crate) fn first_token(n: &SyntaxNode) -> Option<SyntaxToken> {
    significant_tokens(n).next()
}

/// The first significant token of `part`.
pub(crate) fn first_token_of(part: &SyntaxElement) -> Option<SyntaxToken> {
    match part {
        SyntaxElement::Token(t) => Some(t.clone()),
        SyntaxElement::Node(n) => first_token(n),
    }
}
