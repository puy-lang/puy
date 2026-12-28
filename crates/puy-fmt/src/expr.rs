//! The parts laid out on one line and broken when too long: expressions, lists, type
//! references, the declarations of a section, the headings of routines and the simple statements
//! (`docs/spec/fmt.md` 2.5, chapter 3), and the types with members of their own (records,
//! classes, interfaces, helpers) and anonymous methods inside them.
//!
//! Their tokens are put on one line with the spaces of [`space_between`]. Where a line may break
//! (`docs/design/formatter.md` 3.5): after a binary operator (`+2` levels), inside a bracketed
//! list (one item to a line, one level in), after `:=` and before the `.` of a chain of calls
//! (`+2` levels). A line break the author wrote at one of those places stays; one written
//! anywhere else is dropped.

use SyntaxKind::*;
use puy_core::syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use crate::decl;
use crate::doc::Doc;
use crate::rules::{Fmt, Sep, Wrap, first_token, first_token_of, parts};

/// The continuation lines of an expression or declaration: two levels deeper than its first line,
/// apart from the block bodies one level in (`docs/design/formatter.md` 3.5).
pub(crate) const CONTINUATION: u16 = 2;

/// How many `.` after the first call make a chain break before them, rather than inside the
/// brackets of its last calls, when it does not fit on the line (`docs/spec/fmt.md` 3.10).
const CHAIN_LINKS: usize = 2;

/// `n` laid out on one line, its first token by `sep`, broken where it does not fit. The
/// attributes before a declaration go on lines of their own before it.
pub(crate) fn inline(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    let parts = parts(n);
    let (skip, sep) = if n.kind() == PARAM_GROUP {
        (0, sep)
    } else {
        attributes(f, &parts, sep, out)?
    };
    if skip > 0 {
        return inline_parts(f, &parts[skip..], sep, out);
    }
    let Some(first) = first_token(n) else {
        return Some(());
    };
    f.lead(&first, sep, out)?;
    let mut inner = Vec::new();
    node(f, n, &mut inner)?;
    out.push(Doc::indent(CONTINUATION, Doc::concat(inner)));
    Some(())
}

/// `parts` laid out on one line, the first token by `sep`, the continuation lines
/// [`CONTINUATION`] levels deeper than the first.
pub(crate) fn inline_parts(
    f: &mut Fmt<'_>,
    parts: &[SyntaxElement],
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let Some(first) = parts.iter().find_map(first_token_of) else {
        return Some(());
    };
    f.lead(&first, sep, out)?;
    let mut inner = Vec::new();
    walk(f, parts, &mut inner)?;
    out.push(Doc::indent(CONTINUATION, Doc::concat(inner)));
    Some(())
}

/// The attribute lists at the start of a declaration (`[Test]`; `docs/design/formatter.md` 7.1),
/// the first laid out by `sep`: each on its own line, but those the author wrote on one line stay
/// on it. Returns how many parts they are and the layout of what follows them (on the next line).
pub(crate) fn attributes(
    f: &mut Fmt<'_>,
    parts: &[SyntaxElement],
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<(usize, Sep)> {
    let mut count = 0;
    for part in parts {
        let SyntaxElement::Node(list) = part else {
            break;
        };
        if list.kind() != ATTRIBUTE_LIST {
            break;
        }
        let s = if count == 0 {
            sep
        } else if f.written_break(&first_token_of(part)?) {
            Sep::BREAK
        } else {
            Sep::Space
        };
        inline(f, list, s, out)?;
        count += 1;
    }
    Some((count, if count == 0 { sep } else { Sep::BREAK }))
}

/// The tokens and nodes of `parts` one after another, each token laid out by [`auto`].
fn walk(f: &mut Fmt<'_>, parts: &[SyntaxElement], out: &mut Vec<Doc>) -> Option<()> {
    let mut i = 0;
    while i < parts.len() {
        match &parts[i] {
            SyntaxElement::Token(t) => {
                token(f, t, out)?;
                // The right side of `:=` (and the value of a constant or variable after `=`) on
                // the same line, or on the next when even its first line does not fit there
                // (`docs/design/formatter.md` 3.5)
                let value = t.kind() == ASSIGN
                    || (t.kind() == EQ
                        && t.parent().is_some_and(|p| {
                            matches!(p.kind(), CONST_DECL | VAR_DECL | INLINE_CONST_DECL)
                        }));
                if value && let Some(SyntaxElement::Node(rhs)) = parts.get(i + 1) {
                    let mut line = Vec::new();
                    f.lead(&first_token(rhs)?, Sep::Wrap(Wrap::LINE), &mut line)?;
                    out.push(Doc::group(Doc::concat(line)));
                    node(f, rhs, out)?;
                    i += 1;
                }
            }
            SyntaxElement::Node(c) => node(f, c, out)?,
        }
        i += 1;
    }
    Some(())
}

/// The significant token `t` with the space [`space_between`] puts after the token before it.
fn token(f: &mut Fmt<'_>, t: &SyntaxToken, out: &mut Vec<Doc>) -> Option<()> {
    let sep = auto(f, t);
    f.token(t, sep, out)
}

/// The layout of the significant token `t` on the line of the token before it: one space or
/// none ([`space_between`]).
pub(crate) fn auto(f: &Fmt<'_>, t: &SyntaxToken) -> Sep {
    match f.token_before(t) {
        Some(before) if space_between(before, t) => Sep::Space,
        _ => Sep::Tight,
    }
}

/// A node inside a part laid out on one line.
fn node(f: &mut Fmt<'_>, n: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
    match n.kind() {
        BINARY_EXPR => binary(f, n, out),
        RECORD_TYPE | HELPER_TYPE => members(f, n, out),
        // `class … end` and `interface … end`; without `end` a forward declaration or a class
        // without members (`class(Exception)`)
        CLASS_TYPE | INTERFACE_TYPE if n.children_with_tokens().any(|e| e.kind() == END_KW) => {
            members(f, n, out)
        }
        ANON_ROUTINE => anon_routine(f, n, out),
        ARG_LIST | PARAM_LIST | ENUM_TYPE | ARRAY_CONST | RECORD_CONST | ARRAY_CTOR | TYPE_ARGS
        | TYPE_PARAMS | ATTRIBUTE_LIST | CLASS_PARENTS | PROPERTY_PARAMS | GENERIC_TYPE_REF
        | ARRAY_TYPE => list(f, &parts(n), out),
        CALL_EXPR | FIELD_EXPR | INDEX_EXPR | DEREF_EXPR => postfix(f, n, out),
        // A statement or a routine is laid out over lines of its own (an anonymous method holds
        // them, in its body); the error nodes are not in a file the formatter accepts
        COMPOUND_STMT | IF_STMT | WHILE_STMT | FOR_STMT | REPEAT_STMT | CASE_STMT | TRY_STMT
        | ROUTINE_DECL | ROUTINE_BODY | ERROR_NODE => None,
        _ => walk(f, &parts(n), out),
    }
}

/// A chain of binary operators of one precedence (`A + B - C`), broken after an operator where
/// the rest does not fit (`docs/design/formatter.md` 3.5). Each operand is a group of its own, so
/// that an operand of a lower precedence chain stays on one line while it fits: the chain of the
/// lowest precedence breaks first. A line break the author wrote before or after an operator
/// stays after it; one before it with comments in between stays where it is.
fn binary(f: &mut Fmt<'_>, n: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
    let Some((operands, ops)) = chain(n) else {
        return walk(f, &parts(n), out);
    };
    let mut first = Vec::new();
    node(f, &operands[0], &mut first)?;
    out.push(Doc::group(Doc::concat(first)));
    for (op, operand) in ops.iter().zip(&operands[1..]) {
        let mut line = Vec::new();
        let before = f.written_break(op);
        if before && f.comment_before(op) {
            f.token(op, Sep::Wrap(Wrap::LINE), &mut line)?;
            node(f, operand, &mut line)?;
        } else {
            // A line break before the operator moves after it. An operand laid out over lines
            // of its own (an anonymous method) starts on the line of the operator
            f.token(op, Sep::Space, out)?;
            let first = first_token(operand)?;
            let sep = if !before && !f.written_break(&first) && over_lines(operand) {
                Sep::Space
            } else {
                Sep::Wrap(Wrap {
                    force: before,
                    operand: true,
                    ..Wrap::LINE
                })
            };
            f.lead(&first, sep, &mut line)?;
            node(f, operand, &mut line)?;
        }
        out.push(Doc::group(Doc::concat(line)));
    }
    Some(())
}

/// Whether `n` holds a part always laid out over lines of its own: an anonymous method, a record.
fn over_lines(n: &SyntaxNode) -> bool {
    n.descendants().any(|d| {
        matches!(
            d.kind(),
            ANON_ROUTINE | RECORD_TYPE | CLASS_BODY | INTERFACE_BODY
        )
    })
}

/// The operands and operators of the chain of binary operators of the precedence of `n`'s own
/// (`A + B - C` is `(A + B) - C`: the left operand of the same precedence is part of the chain).
/// `None` when `n` is not an operand, an operator and an operand.
fn chain(n: &SyntaxNode) -> Option<(Vec<SyntaxNode>, Vec<SyntaxToken>)> {
    let shape = |n: &SyntaxNode| match parts(n).as_slice() {
        [
            SyntaxElement::Node(l),
            SyntaxElement::Token(op),
            SyntaxElement::Node(r),
        ] => Some((l.clone(), op.clone(), r.clone())),
        _ => None,
    };
    let (_, op, _) = shape(n)?;
    let level = precedence(op.kind())?;
    let mut rights = Vec::new();
    let mut ops = Vec::new();
    let mut current = n.clone();
    let first = loop {
        let Some((l, op, r)) = shape(&current) else {
            break current;
        };
        if precedence(op.kind()) != Some(level) {
            break current;
        }
        rights.push(r);
        ops.push(op);
        if l.kind() != BINARY_EXPR {
            break l;
        }
        current = l;
    };
    rights.reverse();
    ops.reverse();
    let mut operands = vec![first];
    operands.extend(rights);
    Some((operands, ops))
}

/// The precedence of a binary operator (`docs/spec/grammar.md` 1.5): relational, additive,
/// multiplicative.
fn precedence(kind: SyntaxKind) -> Option<u8> {
    Some(match kind {
        EQ | NE | LT | GT | LE | GE | IN_KW | IS_KW => 1,
        PLUS | MINUS | OR_KW | XOR_KW => 2,
        STAR | SLASH | DIV_KW | MOD_KW | AND_KW | SHL_KW | SHR_KW | AS_KW => 3,
        _ => return None,
    })
}

/// An operand with what is written after it: calls, indexes and fields (`Grid(A).Name('x')[0]`;
/// `docs/spec/fmt.md` 3.10). Everything up to the first call stays on the line it starts on. The
/// chain after it breaks before every `.` when it does not fit and has [`CHAIN_LINKS`] of them,
/// or when the author broke the line or wrote a comment before a `.` (from that one on, if it is
/// before the first call). A chain that does not break before its `.` breaks only inside its brackets.
fn postfix(f: &mut Fmt<'_>, n: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
    // The nodes nest to the left, the last link outermost
    let mut links = Vec::new();
    let mut operand = n.clone();
    while matches!(
        operand.kind(),
        CALL_EXPR | FIELD_EXPR | INDEX_EXPR | DEREF_EXPR
    ) {
        let mut link = parts(&operand);
        if !matches!(link.first(), Some(SyntaxElement::Node(_))) {
            break;
        }
        let kind = operand.kind();
        operand = link.remove(0).into_node()?;
        links.push((kind, link));
    }
    if links.is_empty() {
        return walk(f, &parts(n), out);
    }
    links.reverse();

    let dot = |(kind, link): &(SyntaxKind, Vec<SyntaxElement>)| match link.first() {
        Some(SyntaxElement::Token(t)) if *kind == FIELD_EXPR => Some(t.clone()),
        _ => None,
    };
    let after_first_call = links
        .iter()
        .position(|(kind, _)| *kind == CALL_EXPR)
        .map_or(links.len(), |i| i + 1);
    let written = links
        .iter()
        .position(|link| dot(link).is_some_and(|dot| f.written_break(&dot)));
    let chain = written.map_or(after_first_call, |i| i.min(after_first_call));
    let dots = links[chain..].iter().filter_map(dot).count();
    let breaks = written.is_some() || dots >= CHAIN_LINKS;

    node(f, &operand, out)?;
    for (kind, link) in &links[..chain] {
        postfix_link(f, *kind, link, out)?;
    }
    let mut rest = Vec::new();
    for link in &links[chain..] {
        let (kind, tokens) = link;
        match dot(link) {
            Some(dot) if breaks => {
                let wrap = Wrap {
                    soft: true,
                    force: written.is_some(),
                    close: false,
                    operand: false,
                };
                f.token(&dot, Sep::Wrap(wrap), &mut rest)?;
                walk(f, &tokens[1..], &mut rest)?;
            }
            _ => postfix_link(f, *kind, tokens, &mut rest)?,
        }
    }
    if breaks {
        let rest = Doc::indent(CONTINUATION, Doc::concat(rest));
        out.push(Doc::group(Doc::from_line(rest)));
    } else {
        out.extend(rest);
    }
    Some(())
}

/// One link of [`postfix`] (what follows its operand) on the line of the operand.
fn postfix_link(
    f: &mut Fmt<'_>,
    kind: SyntaxKind,
    link: &[SyntaxElement],
    out: &mut Vec<Doc>,
) -> Option<()> {
    if kind == INDEX_EXPR {
        list(f, link, out)
    } else {
        walk(f, link, out)
    }
}

/// The parts of a node holding a bracketed list (`F(A, B)`, `[1, 2]`, `TList<Integer>`,
/// `(Red, Green)`): on one line while it fits, and otherwise the opening bracket at the end of
/// the line, one item to a line one level in, and the closing bracket on a line of its own at
/// the indentation of the line it was opened on (`docs/design/formatter.md` 3.5). A line break
/// the author wrote after the opening bracket, between two items or before the closing bracket
/// breaks the whole list. Without the shape of a list the parts are laid out on one line. The
/// brackets of a call around a single array (`F([A, B])`) do not break, unless a comment is
/// between the two brackets: the array inside does.
fn list(f: &mut Fmt<'_>, parts: &[SyntaxElement], out: &mut Vec<Doc>) -> Option<()> {
    let open = parts
        .iter()
        .position(|p| matches!(p.kind(), L_PAREN | L_BRACK | LT));
    let close = parts
        .iter()
        .rposition(|p| matches!(p.kind(), R_PAREN | R_BRACK | GT));
    let (Some(open), Some(close)) = (open, close) else {
        return walk(f, parts, out);
    };
    let mut items: Vec<(&SyntaxNode, Option<&SyntaxToken>)> = Vec::new();
    for part in parts.get(open + 1..close).unwrap_or_default() {
        match part {
            SyntaxElement::Node(n) => items.push((n, None)),
            SyntaxElement::Token(t) if matches!(t.kind(), COMMA | SEMICOLON) => {
                match items.last_mut() {
                    Some((_, sep @ None)) => *sep = Some(t),
                    _ => return walk(f, parts, out),
                }
            }
            SyntaxElement::Token(_) => return walk(f, parts, out),
        }
    }
    if items.is_empty() {
        return walk(f, parts, out);
    }
    let (open_tok, close_tok) = (parts[open].as_token()?, parts[close].as_token()?);
    if let [(item, None)] = items.as_slice()
        && only_array(item)
        && !f.comment_before(&first_token(item)?)
        && !f.comment_before(close_tok)
    {
        return walk(f, parts, out);
    }
    let mut broken = f.written_break(close_tok);
    for (item, _) in &items {
        broken |= f.written_break(&first_token(item)?);
    }
    walk(f, &parts[..open], out)?;
    let mut doc = Vec::new();
    token(f, open_tok, &mut doc)?;
    let mut body = Vec::new();
    for (i, (item, sep)) in items.iter().enumerate() {
        let wrap = Wrap {
            soft: i == 0,
            force: broken,
            close: false,
            operand: false,
        };
        inline(f, item, Sep::Wrap(wrap), &mut body)?;
        if let Some(sep) = sep {
            f.token(sep, Sep::Tight, &mut body)?;
        }
    }
    doc.push(Doc::indent(1, Doc::concat(body)));
    let wrap = Wrap {
        soft: true,
        force: broken,
        close: true,
        operand: false,
    };
    f.token(close_tok, Sep::Wrap(wrap), &mut doc)?;
    out.push(Doc::group(Doc::from_line(Doc::concat(doc))));
    walk(f, &parts[close + 1..], out)
}

/// Whether `item` is an argument that is just an array constructor (`[A, B]`).
fn only_array(item: &SyntaxNode) -> bool {
    item.kind() == ARG
        && matches!(parts(item).as_slice(), [SyntaxElement::Node(value)] if value.kind() == ARRAY_CTOR)
}

/// A record, class, interface or helper with its members (`docs/design/formatter.md` 7.1): the
/// heading (`class(TBase)`) on the line of the declaration, then the members one level in, each on
/// its own line, the visibility sections and `end` at the indentation of the declaration's line.
/// The GUID of an interface is on its own line like a member.
fn members(f: &mut Fmt<'_>, n: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
    let parts = parts(n);
    let (SyntaxElement::Token(end), parts) = parts.split_last()? else {
        return None;
    };
    if end.kind() != END_KW {
        return None;
    }
    let body_at = parts
        .iter()
        .position(|p| {
            p.as_node().is_some_and(|c| {
                !matches!(
                    c.kind(),
                    CLASS_PARENTS | HINT_DIRECTIVE | TYPE_REF | GENERIC_TYPE_REF | NESTED_TYPE_REF
                )
            })
        })
        .unwrap_or(parts.len());
    let mut doc = Vec::new();
    walk(f, &parts[..body_at], &mut doc)?;
    let mut items: Vec<SyntaxElement> = Vec::new();
    for part in &parts[body_at..] {
        match part {
            SyntaxElement::Node(c) if matches!(c.kind(), CLASS_BODY | INTERFACE_BODY) => {
                items.extend(crate::rules::parts(c));
            }
            other => items.push(other.clone()),
        }
    }
    for (i, item) in items.iter().enumerate() {
        let sep = if i == 0 { Sep::FIRST } else { Sep::ITEM };
        let SyntaxElement::Node(c) = item else {
            return None;
        };
        if c.kind() == VISIBILITY {
            f.node(c, sep, &mut doc)?;
        } else {
            let mut member = Vec::new();
            f.node(c, sep, &mut member)?;
            doc.push(Doc::indent(1, Doc::concat(member)));
        }
    }
    f.token(end, Sep::close(!items.is_empty()), &mut doc)?;
    out.push(Doc::from_line(Doc::concat(doc)));
    Some(())
}

/// An anonymous method (`docs/design/formatter.md` 7.1): its heading where it is written, and its
/// declarations, `begin` and `end` at the indentation of the line the heading is on.
fn anon_routine(f: &mut Fmt<'_>, n: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
    let parts = parts(n);
    let (SyntaxElement::Node(body), heading) = parts.split_last()? else {
        return None;
    };
    if body.kind() != ROUTINE_BODY {
        return None;
    }
    walk(f, heading, out)?;
    let mut doc = Vec::new();
    decl::body(f, body, &mut doc)?;
    out.push(Doc::from_line(Doc::concat(doc)));
    Some(())
}

/// Whether one space goes between the tokens `a` and `b` on a line (`docs/design/formatter.md`
/// 7.1, `docs/spec/fmt.md` 2.5).
pub(crate) fn space_between(a: &SyntaxToken, b: &SyntaxToken) -> bool {
    let (ka, kb) = (a.kind(), b.kind());
    let parent = |t: &SyntaxToken| t.parent().map(|p| p.kind());
    let generic = |t: &SyntaxToken| {
        matches!(t.kind(), LT | GT)
            && matches!(
                parent(t),
                Some(TYPE_ARGS | TYPE_PARAMS | GENERIC_TYPE_REF | NESTED_TYPE_REF)
            )
    };
    let deref = |t: &SyntaxToken| t.kind() == CARET && parent(t) == Some(DEREF_EXPR);
    // Nothing after an opening bracket, `.`, `..`, `@`, a unary sign or `<` of type arguments
    if matches!(ka, L_PAREN | L_BRACK | DOT | DOTDOT | AT)
        || (ka == LT && generic(a))
        || (matches!(ka, MINUS | PLUS) && parent(a) == Some(UNARY_EXPR))
    {
        return false;
    }
    // Nothing before a closing bracket, `,`, `;`, `:`, `.`, `..`, `^` or the type arguments
    if matches!(
        kb,
        R_PAREN | R_BRACK | COMMA | SEMICOLON | COLON | DOT | DOTDOT
    ) || generic(b)
        || deref(b)
    {
        return false;
    }
    // A width in `Write(X:5:2)`
    if ka == COLON && parent(a) == Some(ARG) {
        return false;
    }
    // The parameters of a procedural type (`reference to procedure(…)`), the parents of a class
    // and the parent of an interface
    if kb == L_PAREN && matches!(parent(b), Some(PARAM_LIST | CLASS_PARENTS | INTERFACE_TYPE)) {
        return false;
    }
    // A call or an index: right after a name, a closing bracket or the type arguments
    if matches!(kb, L_PAREN | L_BRACK) {
        let callee = matches!(ka, IDENT | R_PAREN | R_BRACK | STRING_KW)
            || (ka == GT && generic(a))
            || deref(a)
            || (kb == L_BRACK && matches!(ka, STRING_LIT | ARRAY_KW));
        return !callee;
    }
    true
}
