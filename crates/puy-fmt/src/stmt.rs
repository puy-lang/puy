//! Statements and blocks (`docs/spec/fmt.md` 2.4, 3.5).

use SyntaxKind::*;
use puy_core::syntax::{SyntaxElement, SyntaxKind, SyntaxNode};

use crate::doc::Doc;
use crate::expr;
use crate::rules::{Fmt, Sep, first_token, first_token_of, parts, significant_tokens};

/// A list of statements (or, in a script, of declarations and statements) with their `;`: each on
/// its own line, `;` right after it. `first` is the layout of the first one.
pub(crate) fn list(
    f: &mut Fmt<'_>,
    parts: &[SyntaxElement],
    first: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    // The layout of a `;` right after a statement
    let mut after_item: Option<Sep> = None;
    let mut skip_semicolon = false;
    for (i, part) in parts.iter().enumerate() {
        let s = if i == 0 { first } else { Sep::ITEM };
        match part {
            SyntaxElement::Node(c) => {
                // A directive between the statement and its `;` (`X := 1 {$IFDEF A} + 2
                // {$ENDIF};`): the two are kept as they are
                if let (Some(SyntaxElement::Token(semi)), Some(last)) =
                    (parts.get(i + 1), significant_tokens(c).last())
                    && semi.kind() == SEMICOLON
                    && f.directive_between(&last, semi)
                {
                    f.verbatim_range(&first_token(c)?, semi, s, out)?;
                    skip_semicolon = true;
                    continue;
                }
                // An inactive branch that cannot be laid out on the line after its `;`: the
                // statement is kept with it, up to the directive closing it (`docs/spec/fmt.md`
                // 2.7)
                if let Some(SyntaxElement::Token(semi)) = parts.get(i + 1)
                    && semi.kind() == SEMICOLON
                    && f.stuck_after(f.index(semi))
                {
                    f.verbatim_range(&first_token(c)?, semi, s, out)?;
                    skip_semicolon = true;
                    continue;
                }
                f.node(c, s, out)?;
                // An arm of `case` without a statement: a space before its `;` (`1: ;`)
                after_item = if c.kind() == CASE_ARM
                    && significant_tokens(c)
                        .last()
                        .is_some_and(|t| t.kind() == COLON)
                {
                    Some(Sep::Space)
                } else {
                    Some(Sep::Tight)
                };
            }
            SyntaxElement::Token(t) if t.kind() == SEMICOLON && skip_semicolon => {
                skip_semicolon = false;
            }
            SyntaxElement::Token(t) if t.kind() == SEMICOLON => {
                // An empty statement on a line of its own
                f.token(t, after_item.take().unwrap_or(s), out)?;
            }
            SyntaxElement::Token(_) => return None,
        }
    }
    Some(())
}

/// `begin … end`: `begin` and `end` each on its own line at the same column, the statements one
/// level in (§12).
pub(crate) fn compound(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let parts = parts(n);
    let [
        SyntaxElement::Token(begin),
        inner @ ..,
        SyntaxElement::Token(end),
    ] = parts.as_slice()
    else {
        return None;
    };
    if begin.kind() != BEGIN_KW || end.kind() != END_KW {
        return None;
    }
    f.token(begin, sep, out)?;
    block(f, inner, out)?;
    f.token(end, Sep::close(!inner.is_empty()), out)
}

/// The statements of a block, one level in.
fn block(f: &mut Fmt<'_>, inner: &[SyntaxElement], out: &mut Vec<Doc>) -> Option<()> {
    let mut body = Vec::new();
    list(f, inner, Sep::FIRST, &mut body)?;
    out.push(Doc::indent(1, Doc::concat(body)));
    Some(())
}

/// `initialization` / `finalization` (or the old `begin`) of a unit and its statements one level
/// in.
pub(crate) fn init_section(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let parts = parts(n);
    let (SyntaxElement::Token(keyword), inner) = parts.split_first()? else {
        return None;
    };
    f.token(keyword, sep, out)?;
    block(f, inner, out)
}

/// `repeat … until Cond`: `repeat` and `until` at the same column, the statements one level in.
pub(crate) fn repeat_stmt(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let parts = parts(n);
    let until = parts.iter().position(|p| p.kind() == UNTIL_KW)?;
    let (SyntaxElement::Token(repeat), inner) = parts[..until].split_first()? else {
        return None;
    };
    f.token(repeat, sep, out)?;
    block(f, inner, out)?;
    f.token(parts[until].as_token()?, Sep::close(!inner.is_empty()), out)?;
    for part in &parts[until + 1..] {
        f.node(part.as_node()?, Sep::Space, out)?;
    }
    Some(())
}

/// `while Cond do Stmt`, `for … do Stmt` and the handler `on E: Exception do Stmt` of `except`:
/// the heading on one line, then the statement ([`body`]).
pub(crate) fn loop_stmt(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let parts = parts(n);
    let do_at = parts.iter().position(|p| p.kind() == DO_KW)?;
    for (i, part) in parts[..=do_at].iter().enumerate() {
        let s = if i == 0 {
            sep
        } else {
            expr::auto(f, &first_token_of(part)?)
        };
        element(f, part, s, out)?;
    }
    match &parts[do_at + 1..] {
        [] => Some(()),
        [SyntaxElement::Node(s)] => body(f, s, out),
        _ => None,
    }
}

/// `if Cond then Stmt [else Stmt]` (§12, `docs/spec/fmt.md` 2.4): `if … then` on one line, the
/// statements by [`body`], `else` on its own line at the column of `if` and `else if` on one line.
/// An `if` the author wrote on one line, without `begin`, stays on one line while it fits, and
/// breaks before `else` otherwise.
pub(crate) fn if_stmt(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    let parts = parts(n);
    let then_at = parts.iter().position(|p| p.kind() == THEN_KW)?;
    let (head, rest) = parts.split_at(then_at + 1);
    let (then_stmt, else_branch) = match rest {
        [] => (None, None),
        [SyntaxElement::Node(e)] if e.kind() == ELSE_BRANCH => (None, Some(e)),
        [SyntaxElement::Node(s)] => (Some(s), None),
        [SyntaxElement::Node(s), SyntaxElement::Node(e)] if e.kind() == ELSE_BRANCH => {
            (Some(s), Some(e))
        }
        _ => return None,
    };
    let else_parts = else_branch.map(crate::rules::parts);
    let else_stmt = match else_parts.as_deref() {
        None | Some([_]) => None,
        Some([_, SyntaxElement::Node(s)]) => Some(s),
        Some(_) => return None,
    };
    let one_line = else_branch.is_some()
        && !written_over_lines(f, n)
        && [then_stmt, else_stmt]
            .iter()
            .all(|s| s.is_none_or(|s| s.kind() != COMPOUND_STMT));

    let mut inner = Vec::new();
    for (i, part) in head.iter().enumerate() {
        let target = if i == 0 { &mut *out } else { &mut inner };
        element(f, part, if i == 0 { sep } else { Sep::Space }, target)?;
    }
    if let Some(s) = then_stmt {
        body(f, s, &mut inner)?;
    }
    if let Some(parts) = &else_parts {
        let else_kw = parts[0].as_token()?;
        let s = if one_line {
            Sep::Soft
        } else {
            Sep::BREAK_CLOSE
        };
        f.token(else_kw, s, &mut inner)?;
        if let Some(s) = else_stmt {
            let first = first_token(s)?;
            if s.kind() == IF_STMT && f.plain_gap(&first) {
                f.node(s, Sep::Join, &mut inner)?;
            } else {
                body(f, s, &mut inner)?;
            }
        }
    }
    if one_line {
        out.push(Doc::group(Doc::concat(inner)));
    } else {
        out.extend(inner);
    }
    Some(())
}

/// `case X of … end` (`docs/design/formatter.md` 7.1): `case`, `else` and `end` at one column,
/// the arms one level in and the statements of `else` one level in.
pub(crate) fn case_stmt(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let parts = parts(n);
    let of_at = parts.iter().position(|p| p.kind() == OF_KW)?;
    let (SyntaxElement::Token(end), rest) = parts[of_at + 1..].split_last()? else {
        return None;
    };
    if end.kind() != END_KW {
        return None;
    }
    for (i, part) in parts[..=of_at].iter().enumerate() {
        element(f, part, if i == 0 { sep } else { Sep::Space }, out)?;
    }
    let else_at = rest.iter().position(|p| p.kind() == CASE_ELSE);
    let arms = &rest[..else_at.unwrap_or(rest.len())];
    block(f, arms, out)?;
    let mut items = !arms.is_empty();
    if let Some(at) = else_at {
        let [SyntaxElement::Node(else_branch)] = &rest[at..] else {
            return None;
        };
        items = else_block(f, else_branch, items, out)?;
    }
    f.token(end, Sep::close(items), out)
}

/// `else` of `case` or of the handlers of `except`, at the column of the statement, and its
/// statements one level in. `items`: whether there is anything before it in the statement.
/// Returns whether it has statements.
fn else_block(f: &mut Fmt<'_>, n: &SyntaxNode, items: bool, out: &mut Vec<Doc>) -> Option<bool> {
    let parts = parts(n);
    let (SyntaxElement::Token(keyword), inner) = parts.split_first()? else {
        return None;
    };
    f.token(keyword, Sep::close(items), out)?;
    block(f, inner, out)?;
    Some(!inner.is_empty())
}

/// An arm of `case`: its labels on one line, `:`, then the statement by [`body`] (`begin` on the
/// next line at the column of the labels).
pub(crate) fn case_arm(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let parts = parts(n);
    let colon = parts.iter().position(|p| p.kind() == COLON)?;
    expr::inline_parts(f, &parts[..colon], sep, out)?;
    f.token(parts[colon].as_token()?, Sep::Tight, out)?;
    match &parts[colon + 1..] {
        [] => Some(()),
        [SyntaxElement::Node(s)] => body(f, s, out),
        _ => None,
    }
}

/// `try … except … end` and `try … finally … end` (`docs/design/formatter.md` 7.1): `try`,
/// `except` / `finally`, `else` of the handlers and `end` at one column, the statements and the
/// handlers one level in.
pub(crate) fn try_stmt(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let parts = parts(n);
    let [
        SyntaxElement::Token(try_kw),
        inner @ ..,
        SyntaxElement::Node(handlers),
        SyntaxElement::Token(end),
    ] = parts.as_slice()
    else {
        return None;
    };
    if end.kind() != END_KW || !matches!(handlers.kind(), EXCEPT_BLOCK | FINALLY_BLOCK) {
        return None;
    }
    f.token(try_kw, sep, out)?;
    block(f, inner, out)?;
    let handler_parts = crate::rules::parts(handlers);
    let (SyntaxElement::Token(keyword), rest) = handler_parts.split_first()? else {
        return None;
    };
    f.token(keyword, Sep::close(!inner.is_empty()), out)?;
    let else_at = rest.iter().position(|p| p.kind() == HANDLER_ELSE);
    let before = &rest[..else_at.unwrap_or(rest.len())];
    block(f, before, out)?;
    let mut items = !before.is_empty();
    if let Some(at) = else_at {
        let [SyntaxElement::Node(else_branch)] = &rest[at..] else {
            return None;
        };
        items = else_block(f, else_branch, items, out)?;
    }
    f.token(end, Sep::close(items), out)
}

/// The statement after `then`, `do` or `else` (`docs/design/formatter.md` 3.4): `begin` on the
/// next line at the column of the statement it belongs to; another statement on the same line
/// when the author wrote it there, and otherwise on the next line one level in.
fn body(f: &mut Fmt<'_>, s: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
    if s.kind() == COMPOUND_STMT {
        return f.node(s, Sep::BREAK, out);
    }
    let first = first_token(s)?;
    if f.same_line(&first) {
        return f.node(s, Sep::Space, out);
    }
    let mut inner = Vec::new();
    f.node(s, Sep::BREAK, &mut inner)?;
    out.push(Doc::indent(1, Doc::concat(inner)));
    Some(())
}

/// A token or a node of a heading laid out on one line.
fn element(f: &mut Fmt<'_>, part: &SyntaxElement, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    match part {
        SyntaxElement::Node(c) => f.node(c, sep, out),
        SyntaxElement::Token(t) => f.token(t, sep, out),
    }
}

/// Whether the author wrote `n` over more than one line.
fn written_over_lines(f: &Fmt<'_>, n: &SyntaxNode) -> bool {
    let mut tokens = significant_tokens(n);
    let Some(first) = tokens.next() else {
        return false;
    };
    let last = tokens.last().unwrap_or_else(|| first.clone());
    f.text(first.text_range().cover(last.text_range()))
        .contains(['\n', '\r'])
}
