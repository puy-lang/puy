//! The check that formatting kept the program (`docs/spec/fmt.md` 7.1): `puy fmt` runs it on
//! every file before writing it.
//!
//! Formatting changes only the trivia and the spelling of some names, so the check reads both
//! texts again and compares what must not change:
//!
//! 1. the tokens other than trivia, by kind and text (the reserved words and the names chapter 4
//!    spells may differ in case only as the formatter spells them; strings by their values, for
//!    the lines of a multiline string move with it);
//! 2. the comments, directives, shebang and BOM, in order, by text (line breaks of any kind and
//!    the spaces at the ends of lines aside);
//! 3. the shape of the syntax tree without its trivia, in each reading the formatter took its
//!    output from (the inactive branches made active as they were there).
//!
//! The first two compare the tokens as the lexer makes them, before the directives fold the
//! inactive ranges, so they see the inactive branches too, formatted or not.
//!
//! The formatter sorts the items of `uses` (`docs/spec/fmt.md` chapter 8), so the checks compare
//! them as sets: the first two read both texts with the items of each `uses` clause sorted
//! between two directives, and its comments there sorted too ([`Lexed::order`]); the third with
//! the items of each `uses` clause sorted by their shapes.

use std::borrow::Cow;

use puy_core::diagnostics::DiagnosticSink;
use puy_core::lexer::{self, Token};
use puy_core::source::{FileId, SourceFile, TextSize};
use puy_core::syntax::{SyntaxElement, SyntaxKind, SyntaxNode};
use rowan::WalkEvent;

use crate::{FormatOutcome, branches, fragment, names};

/// What differs between a source and its formatted text: an error of the formatter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeaningChange {
    /// What differs, with the line of the formatted text where it does.
    pub detail: String,
}

/// Checks that the formatted text of `outcome` keeps the program of `source`
/// (`docs/spec/fmt.md` 7.1). A refused file (no text) has nothing to check.
pub fn check_meaning(source: &[u8], outcome: &FormatOutcome) -> Result<(), MeaningChange> {
    let Some(formatted) = outcome.text.as_deref() else {
        return Ok(());
    };
    // A fragment is compared inside the unit made around it, as it was read (the lines in the
    // messages are then those of the unit)
    let (before, after): (Cow<'_, [u8]>, Cow<'_, [u8]>) = match outcome.fragment {
        Some(kind) => (
            Cow::Owned(fragment::wrap(kind, source).unit),
            Cow::Owned(fragment::wrap(kind, formatted.as_bytes()).unit),
        ),
        None => (Cow::Borrowed(source), Cow::Borrowed(formatted.as_bytes())),
    };
    let after: &[u8] = &after;
    let old = Lexed::new(&before);
    let new = Lexed::new(after);
    compare_tokens(&old, &new)?;
    compare_trivia(&old, &new)?;
    for reading in &outcome.readings {
        compare_tree(after, reading, &old, &new)?;
    }
    Ok(())
}

/// A reading of the source the formatter took its output from, as check 3 compares it.
#[derive(Debug, Clone)]
pub(crate) struct SourceReading {
    /// The branches chosen.
    selected: Vec<(TextSize, usize)>,
    /// The shape of its tree ([`shape`]).
    shape: Vec<Step>,
}

impl SourceReading {
    /// The reading `r` (without errors: the formatter took its output from it).
    pub(crate) fn new(r: &branches::Reading) -> SourceReading {
        SourceReading {
            selected: r.selected.clone(),
            shape: shape(&r.root),
        }
    }
}

fn change(detail: String) -> MeaningChange {
    MeaningChange { detail }
}

/// A text and its tokens as the lexer makes them.
struct Lexed<'a> {
    bytes: &'a [u8],
    file: SourceFile,
    tokens: Vec<Token>,
    /// The indices of `tokens` in the order the checks read them ([`Lexed::order`]).
    order: Vec<usize>,
}

impl<'a> Lexed<'a> {
    fn new(bytes: &'a [u8]) -> Lexed<'a> {
        let file = SourceFile::new("<input>", bytes.to_vec());
        let mut sink = DiagnosticSink::new();
        let tokens = lexer::lex(FileId(0), &file, &mut sink, false).tokens;
        let mut lexed = Lexed {
            bytes,
            file,
            tokens,
            order: Vec::new(),
        };
        lexed.order = lexed.order();
        lexed
    }

    /// The indices of the tokens in the order of the text, but for the `uses` clauses
    /// ([`Lexed::uses_end`]): the parts between two directives read as their comments sorted by
    /// text, then their items (the tokens between two `,` / `;`) sorted by text in lowercase, each
    /// followed by the `,` / `;` in its place.
    fn order(&self) -> Vec<usize> {
        let n = self.tokens.len();
        let mut out = Vec::with_capacity(n);
        let mut i = 0;
        while i < n {
            out.push(i);
            if self.tokens[i].kind != SyntaxKind::USES_KW {
                i += 1;
                continue;
            }
            let end = self.uses_end(i);
            let mut group_start = i + 1;
            for j in i + 1..=end {
                let boundary = j == end
                    || matches!(
                        self.tokens[j].kind,
                        SyntaxKind::DIRECTIVE | SyntaxKind::INACTIVE
                    );
                if boundary {
                    self.sorted_group(group_start, j, &mut out);
                    if j < end {
                        out.push(j);
                    }
                    group_start = j + 1;
                }
            }
            i = end;
        }
        out
    }

    /// The end (exclusive) of the `uses` clause whose `uses` is the token `at`. The tokens are
    /// those of the text before the conditional blocks are folded, so the clause may hold several
    /// branches each ending with `;`: it ends at the first `;` outside the conditional blocks
    /// opened after `uses`, with the comments on its line, or at the directive closing such a
    /// block right after a `;` (`{$IFDEF X} A; {$ELSE} B; {$ENDIF}`), or at the directive closing
    /// a block opened before `uses`.
    fn uses_end(&self, at: usize) -> usize {
        let n = self.tokens.len();
        let mut depth = 0usize;
        let mut after_semicolon = false;
        for j in at + 1..n {
            let t = &self.tokens[j];
            match t.kind {
                SyntaxKind::DIRECTIVE => match conditional(self.text(t)) {
                    Some(true) => depth += 1,
                    Some(false) if depth == 0 => return j,
                    Some(false) => {
                        depth -= 1;
                        if depth == 0 && after_semicolon {
                            return j + 1;
                        }
                    }
                    None => {}
                },
                SyntaxKind::SEMICOLON if depth == 0 => {
                    let mut end = j + 1;
                    while end < n
                        && matches!(
                            self.tokens[end].kind,
                            SyntaxKind::WHITESPACE
                                | SyntaxKind::LINE_COMMENT
                                | SyntaxKind::DOC_COMMENT
                                | SyntaxKind::BLOCK_COMMENT
                        )
                    {
                        end += 1;
                    }
                    return end;
                }
                kind if !kind.is_trivia() => after_semicolon = kind == SyntaxKind::SEMICOLON,
                _ => {}
            }
        }
        n
    }

    /// The tokens `from..to` of a `uses` clause, between two directives, in the order
    /// [`Lexed::order`] reads them.
    fn sorted_group(&self, from: usize, to: usize, out: &mut Vec<usize>) {
        let mut comments = Vec::new();
        let mut items: Vec<Vec<usize>> = vec![Vec::new()];
        let mut seps = Vec::new();
        for j in from..to {
            let kind = self.tokens[j].kind;
            if matches!(kind, SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE) {
                continue;
            }
            if kind.is_trivia() {
                comments.push(j);
            } else if matches!(kind, SyntaxKind::COMMA | SyntaxKind::SEMICOLON) {
                seps.push(j);
                items.push(Vec::new());
            } else {
                items.last_mut().expect("one item at least").push(j);
            }
        }
        comments.sort_by_cached_key(|&j| plain(self.text(&self.tokens[j])));
        items.sort_by_cached_key(|item| {
            item.iter()
                .map(|&j| self.text(&self.tokens[j]).to_ascii_lowercase())
                .collect::<Vec<_>>()
        });
        out.extend(comments);
        for (k, item) in items.into_iter().enumerate() {
            out.extend(item);
            out.extend(seps.get(k));
        }
    }

    fn text(&self, t: &Token) -> &'a str {
        std::str::from_utf8(&self.bytes[t.start() as usize..t.end() as usize]).unwrap_or("")
    }

    /// The line (from 1) of the position `pos`.
    fn line(&self, pos: TextSize) -> u32 {
        self.file.line_col(pos).line
    }

    /// The line of the token `i` of `of`, or of the end of the text after the last one.
    fn line_of(&self, of: &[&Token], i: usize) -> u32 {
        match of.get(i) {
            Some(t) => self.line(t.range.start()),
            None => self.line(TextSize::from(
                u32::try_from(self.bytes.len()).expect("a source fits in u32"),
            )),
        }
    }

    /// The tokens that are not trivia.
    fn code(&self) -> Vec<&Token> {
        self.ordered().filter(|t| !t.kind.is_trivia()).collect()
    }

    /// The tokens in the order the checks read them.
    fn ordered(&self) -> impl Iterator<Item = &Token> {
        self.order.iter().map(|&i| &self.tokens[i])
    }

    /// The trivia kept by text: comments, directives, the shebang and the BOM.
    fn kept_trivia(&self) -> Vec<&Token> {
        self.ordered()
            .filter(|t| {
                t.kind.is_trivia()
                    && !matches!(t.kind, SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE)
            })
            .collect()
    }

    /// The positions of the directives, in order.
    fn directives(&self) -> Vec<TextSize> {
        self.tokens
            .iter()
            .filter(|t| t.kind == SyntaxKind::DIRECTIVE)
            .map(|t| t.range.start())
            .collect()
    }
}

/// Check 1: the tokens other than trivia. A symbol the parser splits (`>=` after type
/// parameters is `>` and `=`) may be written as its parts, and the other way round.
fn compare_tokens(old: &Lexed<'_>, new: &Lexed<'_>) -> Result<(), MeaningChange> {
    let a = old.code();
    let b = new.code();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
            if x.kind == y.kind && same_token(x.kind, old.text(x), new.text(y)) {
                i += 1;
                j += 1;
                continue;
            }
            if let Some(n) = parts_of(old.text(x), new, &b[j..]) {
                i += 1;
                j += n;
                continue;
            }
            if let Some(n) = parts_of(new.text(y), old, &a[i..]) {
                i += n;
                j += 1;
                continue;
            }
        }
        let shown = |l: &Lexed<'_>, of: &[&Token], k: usize| {
            of.get(k).map_or("the end of the file".to_string(), |t| {
                format!("`{}`", l.text(t))
            })
        };
        return Err(change(format!(
            "line {} of the formatted text has {} in place of {} (line {} of the source)",
            new.line_of(&b, j),
            shown(new, &b, j),
            shown(old, &a, i),
            old.line_of(&a, i),
        )));
    }
    Ok(())
}

/// How many of the tokens `of` (of `l`), two or more, are the symbol `text` split into its parts.
fn parts_of(text: &str, l: &Lexed<'_>, of: &[&Token]) -> Option<usize> {
    if !text.bytes().all(|c| c.is_ascii_punctuation()) {
        return None;
    }
    let mut rest = text;
    for (n, t) in of.iter().enumerate() {
        rest = rest
            .strip_prefix(l.text(t))
            .filter(|_| !l.text(t).is_empty())?;
        if rest.is_empty() {
            return (n >= 1).then_some(n + 1);
        }
    }
    None
}

/// Whether the token `a` of the source may be `b` in the formatted text, both of the kind `kind`.
fn same_token(kind: SyntaxKind, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if kind == SyntaxKind::STRING_LIT {
        return match (
            lexer::string_literal_value(a.as_bytes(), 0),
            lexer::string_literal_value(b.as_bytes(), 0),
        ) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        };
    }
    if !a.eq_ignore_ascii_case(b) {
        return false;
    }
    let lower = a.to_ascii_lowercase();
    // A reserved word or a directive in lowercase, a name of `System` as declared
    // (`docs/spec/fmt.md` chapter 4)
    if kind.is_reserved_word() {
        return b == lower;
    }
    kind == SyntaxKind::IDENT && (b == lower || names::builtin_spelling(&lower) == Some(b))
}

/// Check 2: the comments, directives, shebang and BOM.
fn compare_trivia(old: &Lexed<'_>, new: &Lexed<'_>) -> Result<(), MeaningChange> {
    let a = old.kept_trivia();
    let b = new.kept_trivia();
    for i in 0..a.len().max(b.len()) {
        let same = match (a.get(i), b.get(i)) {
            (Some(x), Some(y)) => x.kind == y.kind && plain(old.text(x)) == plain(new.text(y)),
            _ => false,
        };
        if !same {
            let what = |of: &[&Token]| match of.get(i) {
                Some(t) if t.kind == SyntaxKind::DIRECTIVE => "a directive",
                Some(t) if t.kind == SyntaxKind::SHEBANG => "the shebang",
                Some(t) if t.kind == SyntaxKind::BOM => "the BOM",
                Some(_) => "a comment",
                None => "nothing",
            };
            return Err(change(format!(
                "line {} of the formatted text has {} in place of {} on line {} of the source",
                new.line_of(&b, i),
                what(&b),
                what(&a),
                old.line_of(&a, i),
            )));
        }
    }
    Ok(())
}

/// Whether the directive `text` opens a conditional block (`Some(true)`: `{$IF}`, `{$IFDEF}`,
/// `{$IFNDEF}`, `{$IFOPT}`) or closes one (`Some(false)`: `{$ENDIF}`, `{$IFEND}`).
fn conditional(text: &str) -> Option<bool> {
    let body = text
        .strip_prefix("{$")
        .or_else(|| text.strip_prefix("(*$"))?;
    let name: String = body
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect::<String>()
        .to_ascii_uppercase();
    match name.as_str() {
        "IF" | "IFDEF" | "IFNDEF" | "IFOPT" => Some(true),
        "ENDIF" | "IFEND" => Some(false),
        _ => None,
    }
}

/// The text of a comment or directive with its line breaks made `LF` and without the spaces at
/// the ends of its lines.
fn plain(text: &str) -> String {
    let lf = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = lf
        .split('\n')
        .map(|l| l.trim_end_matches([' ', '\t']))
        .collect();
    lines.join("\n")
}

/// Check 3: the shape of the tree, in the reading `reading` of the source (the formatted text is
/// read with the same directives chosen).
fn compare_tree(
    after: &[u8],
    reading: &SourceReading,
    old: &Lexed<'_>,
    new: &Lexed<'_>,
) -> Result<(), MeaningChange> {
    let selected = &reading.selected;
    // Check 2 found the directives in the same order: the block opened by the n-th directive of
    // the source is opened by the n-th of the formatted text
    let old_dirs = old.directives();
    let new_dirs = new.directives();
    let moved: Vec<(TextSize, usize)> = selected
        .iter()
        .map(|&(pos, branch)| {
            let n = old_dirs
                .binary_search(&pos)
                .expect("a chosen block opens at a directive");
            (new_dirs[n], branch)
        })
        .collect();
    let b = branches::read(after, &moved)
        .ok()
        .filter(|r| r.errors.is_empty())
        .map(|r| shape(&r.root));
    let which = || {
        if selected.is_empty() {
            String::new()
        } else {
            format!(
                " with the branches after the directives on lines {} made active",
                selected
                    .iter()
                    .map(|&(p, _)| new.line(moved_pos(p, &old_dirs, &new_dirs)).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    };
    match b {
        Some(b) if b == reading.shape => Ok(()),
        None => Err(change(format!(
            "the formatted text does not parse{}",
            which()
        ))),
        Some(_) => Err(change(format!(
            "the syntax tree of the formatted text differs from that of the source{}",
            which()
        ))),
    }
}

fn moved_pos(pos: TextSize, old_dirs: &[TextSize], new_dirs: &[TextSize]) -> TextSize {
    old_dirs
        .binary_search(&pos)
        .ok()
        .and_then(|n| new_dirs.get(n).copied())
        .unwrap_or(pos)
}

/// One step of the walk over a tree: a node entered or left, or a token.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Enter(SyntaxKind),
    Leave,
    Token(SyntaxKind),
}

/// The nodes and the tokens other than trivia of `root`, in order, with where each node ends.
/// The walk does not use the Rust stack but for the items of a `uses` clause, which are shallow.
fn shape(root: &SyntaxNode) -> Vec<Step> {
    let mut out = Vec::new();
    let mut walk = root.preorder_with_tokens();
    while let Some(event) = walk.next() {
        match event {
            WalkEvent::Enter(SyntaxElement::Token(t)) => {
                if !t.kind().is_trivia() {
                    out.push(Step::Token(t.kind()));
                }
            }
            WalkEvent::Enter(SyntaxElement::Node(n)) if n.kind() == SyntaxKind::USES_CLAUSE => {
                // The items as a set: sorted by their shapes, in the places of the items
                let mut items: Vec<Vec<Step>> = n
                    .children()
                    .filter(|c| c.kind() == SyntaxKind::USES_ITEM)
                    .map(|c| shape(&c))
                    .collect();
                items.sort();
                let mut items = items.into_iter();
                out.push(Step::Enter(n.kind()));
                for c in n.children_with_tokens() {
                    match c {
                        SyntaxElement::Node(c) if c.kind() == SyntaxKind::USES_ITEM => {
                            out.extend(items.next().expect("one shape for each item"));
                        }
                        SyntaxElement::Node(c) => out.extend(shape(&c)),
                        SyntaxElement::Token(t) if !t.kind().is_trivia() => {
                            out.push(Step::Token(t.kind()));
                        }
                        SyntaxElement::Token(_) => {}
                    }
                }
                // Its `Leave` comes next
                walk.skip_subtree();
            }
            WalkEvent::Enter(SyntaxElement::Node(n)) => out.push(Step::Enter(n.kind())),
            WalkEvent::Leave(SyntaxElement::Node(_)) => out.push(Step::Leave),
            WalkEvent::Leave(SyntaxElement::Token(_)) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatOptions, format};

    /// The outcome of formatting `source`, with its text replaced by `text`.
    fn with_text(source: &str, text: &str) -> Result<(), MeaningChange> {
        let mut outcome = format(source.as_bytes(), &FormatOptions::default());
        outcome.text = Some(text.to_string());
        check_meaning(source.as_bytes(), &outcome)
    }

    // What the formatter writes keeps the program: names respelled, strings and comments moved.
    #[test]
    fn formatted_text_keeps_the_program() {
        let source = "program P;\r\nBEGIN\r\n    writeln('a');   { c\r\n  d }\r\n  if True then {$IFDEF X} x {$ENDIF};\r\nEND.\r\n";
        let outcome = format(source.as_bytes(), &FormatOptions::default());
        assert!(outcome.text.is_some());
        assert_eq!(check_meaning(source.as_bytes(), &outcome), Ok(()));
    }

    // A token changed, a name respelled in another case or a comment changed is a change of the
    // program, reported with its line in the formatted text.
    #[test]
    fn changes_are_found() {
        let source = "program P;\nbegin\n  WriteLn(1); // a\nend.\n";
        for (text, detail) in [
            (
                "program P;\nbegin\n  WriteLn(2); // a\nend.\n",
                "line 3 of the formatted text has `2` in place of `1` (line 3 of the source)",
            ),
            (
                "program P;\nbegin\n  WRITELN(1); // a\nend.\n",
                "line 3 of the formatted text has `WRITELN` in place of `WriteLn` (line 3 of the source)",
            ),
            (
                "program P;\nbegin\n  WriteLn(1); // b\nend.\n",
                "line 3 of the formatted text has a comment in place of a comment on line 3 of the source",
            ),
            (
                "program P;\nbegin\n  WriteLn(1);\nend.\n",
                "line 5 of the formatted text has nothing in place of a comment on line 3 of the source",
            ),
        ] {
            assert_eq!(
                with_text(source, text),
                Err(change(detail.to_string())),
                "{text}"
            );
        }
    }

    // A symbol the parser splits may be written as its parts (`TA<T>= record` as `TA<T> = record`).
    #[test]
    fn split_symbols_are_kept() {
        let source = "type\n  TA<T>= record\n  end;\nbegin\nend.\n";
        let text = "type\n  TA<T> = record\n  end;\nbegin\nend.\n";
        assert_eq!(with_text(source, text), Ok(()));
        assert_eq!(
            with_text(source, "type\n  TA<T> > record\n  end;\nbegin\nend.\n"),
            Err(change(
                "line 2 of the formatted text has `>` in place of `>=` (line 2 of the source)"
                    .to_string()
            ))
        );
    }

    // The same tokens and directives in another tree (a statement moved into a conditional
    // block) change the program.
    #[test]
    fn another_tree_is_a_change() {
        let source = "program P;\nbegin\n{$IFDEF X}\n  A;\n{$ENDIF}\n  B;\nend.\n";
        let text = "program P;\nbegin\n{$IFDEF X}\n  A;\n  B;\n{$ENDIF}\nend.\n";
        assert_eq!(
            with_text(source, text),
            Err(change(
                "the syntax tree of the formatted text differs from that of the source".to_string()
            ))
        );
    }

    // The units of `uses` and their comments are compared as sets between two directives:
    // sorted, the program is the same (`docs/spec/fmt.md` 8.3).
    #[test]
    fn sorted_uses_keep_the_program() {
        let source = "uses B, { b } a.X, C;\nbegin\nend.\n";
        let text = "uses\n  a.X,\n  B, { b }\n  C;\nbegin\nend.\n";
        assert_eq!(with_text(source, text), Ok(()));
    }

    // A unit moved past a directive, or a comment of `uses` changed, is a change of the program.
    #[test]
    fn uses_changes_are_found() {
        let source = "uses\n  B,\n{$IFDEF X}\n  A,\n{$ENDIF}\n  C; // c\nbegin\nend.\n";
        for (text, detail) in [
            (
                "uses\n  A,\n{$IFDEF X}\n  B,\n{$ENDIF}\n  C; // c\nbegin\nend.\n",
                "line 2 of the formatted text has `A` in place of `B` (line 2 of the source)",
            ),
            (
                "uses\n  B,\n{$IFDEF X}\n  A,\n{$ENDIF}\n  C; // d\nbegin\nend.\n",
                "line 6 of the formatted text has a comment in place of a comment on line 6 of the source",
            ),
        ] {
            assert_eq!(
                with_text(source, text),
                Err(change(detail.to_string())),
                "{text}"
            );
        }
    }

    // A `uses` whose branches each end with `;` is one clause to the check: the units of each
    // branch are compared as a set.
    #[test]
    fn uses_with_a_semicolon_in_each_branch() {
        let source = "uses\n{$IFDEF X}\n  B, A;\n{$ELSE}\n  D, C;\n{$ENDIF}\nbegin\nend.\n";
        let outcome = format(source.as_bytes(), &FormatOptions::default());
        assert_eq!(check_meaning(source.as_bytes(), &outcome), Ok(()));
        let text = "uses\n{$IFDEF X}\n  A, C;\n{$ELSE}\n  D, B;\n{$ENDIF}\nbegin\nend.\n";
        assert_eq!(
            with_text(source, text),
            Err(change(
                "line 3 of the formatted text has `C` in place of `B` (line 3 of the source)"
                    .to_string()
            ))
        );
    }

    // An inactive branch formatted in another reading is compared in that reading too.
    #[test]
    fn readings_of_inactive_branches_are_compared() {
        let source = "program P;\nbegin\n{$IFDEF X}\n      A;\n{$ELSE}\n  B;\n{$ENDIF}\nend.\n";
        let outcome = format(source.as_bytes(), &FormatOptions::default());
        assert_eq!(outcome.readings.len(), 2);
        assert_eq!(check_meaning(source.as_bytes(), &outcome), Ok(()));
    }
}
