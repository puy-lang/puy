//! Files, declaration sections and routines (`docs/spec/fmt.md` 2.2, 2.3, 3.4).

use SyntaxKind::*;
use puy_core::syntax::{SyntaxElement, SyntaxKind, SyntaxNode};

use crate::doc::Doc;
use crate::rules::{Fmt, LineSep, Sep, Wrap, parts};
use crate::{expr, stmt};

/// `program Name; … begin … end.`: the heading, the `uses` clause, the declarations and the main
/// block each on its own line, and `.` right after the last `end`.
pub(crate) fn program(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    let mut first = true;
    for part in parts(n) {
        match part {
            SyntaxElement::Node(c) => f.node(&c, if first { sep } else { Sep::ITEM }, out)?,
            SyntaxElement::Token(t) if t.kind() == DOT && !first => f.token(&t, Sep::Tight, out)?,
            SyntaxElement::Token(_) => return None,
        }
        first = false;
    }
    Some(())
}

/// `unit Name; interface … implementation … [initialization …] end.`: each part on its own
/// line, at the left.
pub(crate) fn unit(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    let mut first = true;
    let mut statements = false;
    for part in parts(n) {
        match part {
            SyntaxElement::Node(c) => {
                statements = matches!(c.kind(), INIT_SECTION | FINAL_SECTION);
                f.node(&c, if first { sep } else { Sep::ITEM }, out)?;
            }
            SyntaxElement::Token(t) if t.kind() == END_KW && !first => {
                // After the statements of `initialization` / `finalization`, the `end` closes them
                let s = if statements {
                    Sep::close(true)
                } else {
                    Sep::Line(LineSep {
                        lead_blank: true,
                        trail_blank: true,
                        boundary: true,
                        close: false,
                    })
                };
                f.token(&t, s, out)?;
            }
            SyntaxElement::Token(t) if t.kind() == DOT && !first => f.token(&t, Sep::Tight, out)?,
            SyntaxElement::Token(_) => return None,
        }
        first = false;
    }
    Some(())
}

/// `interface` / `implementation` and the `uses` clause and declarations of the section, each on
/// its own line at the left.
pub(crate) fn unit_section(
    f: &mut Fmt<'_>,
    n: &SyntaxNode,
    sep: Sep,
    out: &mut Vec<Doc>,
) -> Option<()> {
    let mut parts = parts(n).into_iter();
    let keyword = parts.next()?.into_token()?;
    f.token(&keyword, sep, out)?;
    for part in parts {
        f.node(&part.into_node()?, Sep::ITEM, out)?;
    }
    Some(())
}

/// A script (`docs/spec/grammar.md` 1.1): its declarations and statements, each on its own line.
pub(crate) fn script(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    stmt::list(f, &parts(n), sep, out)
}

/// `const` / `type` / `var` / `resourcestring` (and `class var` in a class) on its own line and
/// each declaration on its own line, one level in.
pub(crate) fn section(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    let parts = parts(n);
    let keywords = parts.iter().take_while(|p| p.as_token().is_some()).count();
    if keywords == 0 {
        return None;
    }
    for (i, part) in parts[..keywords].iter().enumerate() {
        f.token(part.as_token()?, if i == 0 { sep } else { Sep::Space }, out)?;
    }
    let mut body = Vec::new();
    for (i, part) in parts[keywords..].iter().enumerate() {
        let s = if i == 0 { Sep::FIRST } else { Sep::ITEM };
        f.node(part.as_node()?, s, &mut body)?;
    }
    out.push(Doc::indent(1, Doc::concat(body)));
    Some(())
}

/// A routine: its attributes on lines of their own, then its heading, `;` and directives on one
/// line (`procedure Run; inline;`), then its declarations and block on their own lines. The
/// routines declared inside it are one level in. Also a heading without a body (in `interface`,
/// `forward`, `external`) and a method heading in a class. When the directives do not fit on the
/// line, it breaks before a directive, two levels in (`docs/design/formatter.md` 7.1).
pub(crate) fn routine(f: &mut Fmt<'_>, n: &SyntaxNode, sep: Sep, out: &mut Vec<Doc>) -> Option<()> {
    let parts = parts(n);
    let (skip, sep) = expr::attributes(f, &parts, sep, out)?;
    let mut first = true;
    // A directive and its `;`, broken before as one
    let mut directive: Option<Vec<Doc>> = None;
    let flush = |directive: &mut Option<Vec<Doc>>, out: &mut Vec<Doc>| {
        if let Some(d) = directive.take() {
            out.push(Doc::group(Doc::indent(expr::CONTINUATION, Doc::concat(d))));
        }
    };
    for part in &parts[skip..] {
        match part {
            SyntaxElement::Token(t) if t.kind() == SEMICOLON && !first => {
                f.token(t, Sep::Tight, directive.as_mut().unwrap_or(&mut *out))?;
            }
            SyntaxElement::Node(c) if c.kind() == ROUTINE_BODY && !first => {
                flush(&mut directive, out);
                body(f, c, out)?;
            }
            SyntaxElement::Node(c) if c.kind() == ROUTINE_HEADER && first => {
                f.node(c, sep, out)?;
            }
            SyntaxElement::Node(c)
                if matches!(
                    c.kind(),
                    ROUTINE_DIRECTIVE | METHOD_DIRECTIVE | HINT_DIRECTIVE
                ) && !first =>
            {
                flush(&mut directive, out);
                let mut d = Vec::new();
                f.node(c, Sep::Wrap(Wrap::LINE), &mut d)?;
                directive = Some(d);
            }
            _ => return None,
        }
        first = false;
    }
    flush(&mut directive, out);
    Some(())
}

/// The declarations and block of a routine, each on its own line at the column of its heading;
/// a routine declared inside one level in. Also the body of an anonymous method.
pub(crate) fn body(f: &mut Fmt<'_>, n: &SyntaxNode, out: &mut Vec<Doc>) -> Option<()> {
    for (i, part) in parts(n).into_iter().enumerate() {
        let c = part.into_node()?;
        let s = if i == 0 {
            Sep::Line(LineSep {
                lead_blank: false,
                trail_blank: true,
                boundary: true,
                close: false,
            })
        } else {
            Sep::ITEM
        };
        if c.kind() == ROUTINE_DECL {
            let mut nested = Vec::new();
            f.node(&c, s, &mut nested)?;
            out.push(Doc::indent(1, Doc::concat(nested)));
        } else {
            f.node(&c, s, out)?;
        }
    }
    Some(())
}
