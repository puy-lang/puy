//! The spelling of names (`docs/design/formatter.md` chapter 6, `docs/spec/fmt.md` chapter 4):
//! the reserved words and the directives the parser read as such are written in lowercase, and
//! the names of `System` (its interface and the compiler's built-ins) as they are declared, unless
//! the file declares a name of the same spelling. No name is resolved: what a token is follows
//! from its kind and its place in the CST alone.

use std::collections::HashSet;

use SyntaxKind::*;
use puy_core::syntax::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};

use crate::builtin_names::BUILTIN_NAMES;

/// What the spelling of the names of one file depends on: the names the file declares.
pub(crate) struct Names {
    /// The names declared in the file, folded as identifiers are (ASCII lowercase;
    /// `docs/design/compiler-pipeline.md` 3.9).
    declared: HashSet<String>,
}

impl Names {
    /// The names a file whose tokens are `toks` declares.
    pub(crate) fn new(toks: &[SyntaxToken]) -> Names {
        let declared = toks
            .iter()
            .filter(|t| t.kind() == IDENT && declares(t))
            .map(|t| t.text().to_ascii_lowercase())
            .collect();
        Names { declared }
    }

    /// The spelling `t` is written with, when it is not its own text: a reserved word or a
    /// directive in lowercase, a name of `System` as declared.
    pub(crate) fn spelling(&self, t: &SyntaxToken) -> Option<String> {
        let text = t.text();
        let kind = t.kind();
        if kind.is_reserved_word() || kind.is_directive() {
            return text
                .bytes()
                .any(|b| b.is_ascii_uppercase())
                .then(|| text.to_ascii_lowercase());
        }
        if kind != IDENT || !refers_to_system(t) {
            return None;
        }
        let lower = text.to_ascii_lowercase();
        if self.declared.contains(&lower) {
            return None;
        }
        let spelled = builtin_spelling(&lower)?;
        (spelled != text).then(|| spelled.to_string())
    }
}

/// The declared spelling of the name of `System` `lower` (ASCII lowercase), if it is one.
pub(crate) fn builtin_spelling(lower: &str) -> Option<&'static str> {
    BUILTIN_NAMES
        .binary_search_by_key(&lower, |(l, _)| l)
        .ok()
        .map(|i| BUILTIN_NAMES[i].1)
}

/// Whether the identifier `t` is a name the file declares: a type, a constant, a variable, a
/// field, a parameter, a type parameter, an enumeration value, a routine or method, a property,
/// an inline variable or constant, a loop variable declared by the loop, or the variable of an
/// exception handler.
fn declares(t: &SyntaxToken) -> bool {
    let Some(parent) = t.parent() else {
        return false;
    };
    match parent.kind() {
        TYPE_DECL | CONST_DECL | ENUM_VALUE | PROPERTY_DECL | INLINE_VAR_DECL
        | INLINE_CONST_DECL | EXCEPTION_HANDLER | IDENT_LIST => true,
        // `for var I := …` declares `I`; `for I := …` uses it
        FOR_VAR => parent.children_with_tokens().any(|e| e.kind() == VAR_KW),
        // The name of a routine or method: the last part of the name in its heading
        // (`procedure TShape.Draw` declares `Draw`)
        QUALIFIED_NAME => {
            parent.parent().is_some_and(|p| p.kind() == ROUTINE_HEADER)
                && last_ident(&parent).as_ref() == Some(t)
        }
        _ => false,
    }
}

/// Whether the identifier `t` is written where a name of `System` can be: a name in an
/// expression, a type name, or the name after `System.` in either. A member (`X.Length`), a name
/// qualified by another unit and a name being declared are not.
fn refers_to_system(t: &SyntaxToken) -> bool {
    let Some(parent) = t.parent() else {
        return false;
    };
    match parent.kind() {
        NAME_REF => true,
        // `System.Length`: the name after the dot
        FIELD_EXPR => {
            last_ident(&parent).as_ref() == Some(t)
                && parent
                    .first_child()
                    .is_some_and(|b| b.kind() == NAME_REF && is_system(&b))
        }
        // A type name: `Integer` or `System.Integer`
        QUALIFIED_NAME => {
            if !parent
                .parent()
                .is_some_and(|p| matches!(p.kind(), TYPE_REF | GENERIC_TYPE_REF))
            {
                return false;
            }
            let idents: Vec<SyntaxToken> = parent
                .children_with_tokens()
                .filter_map(SyntaxElement::into_token)
                .filter(|e| e.kind() == IDENT)
                .collect();
            match idents.as_slice() {
                [only] => only == t,
                [unit, name] => name == t && unit.text().eq_ignore_ascii_case("System"),
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether the name `n` (a `NAME_REF`) is `System`, without type arguments.
fn is_system(n: &SyntaxNode) -> bool {
    let mut parts = n.children_with_tokens().filter(|e| !e.kind().is_trivia());
    matches!(
        (parts.next(), parts.next()),
        (Some(SyntaxElement::Token(t)), None) if t.text().eq_ignore_ascii_case("System")
    )
}

/// The last identifier among the children of `n`.
fn last_ident(n: &SyntaxNode) -> Option<SyntaxToken> {
    n.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|e| e.kind() == IDENT)
        .last()
}
