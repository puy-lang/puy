//! The `license` of `puy.toml`: SPDX license expressions checked against the bundled SPDX
//! License List (`docs/spec/packages.md` 11, `docs/design/packages.md` 2.12).
//!
//! [`check`] reads an expression and gives its problems with their places in the text; the
//! manifest makes E2513 and W0038 of them, and `puy licenses` uses them to mark the licenses of
//! the dependency packages it does not know.

mod tables;

use std::ops::Range;

pub use tables::LIST_VERSION;

/// How deep the parentheses of an expression may go.
const MAX_DEPTH: usize = 64;

/// What is wrong with a part of an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// The expression does not follow the grammar; nothing after it is checked.
    Syntax,
    /// An operator not written in capitals: read as the operator, so the expression still reads.
    Operator,
    /// A license or an exception in the place of the other.
    Misuse,
    /// An identifier that is not on the list (`id` as written).
    Unknown(String),
    /// A deprecated identifier (W0038).
    Deprecated,
}

/// A problem of an expression.
#[derive(Debug, Clone)]
pub struct Problem {
    pub kind: Kind,
    /// The bytes of the expression it is about (empty at the end of the text).
    pub range: Range<usize>,
    pub message: String,
    /// What to write at `range` instead, one suggestion each.
    pub replacements: Vec<String>,
    pub notes: Vec<String>,
}

impl Problem {
    fn new(kind: Kind, range: Range<usize>, message: String) -> Problem {
        Problem {
            kind,
            range,
            message,
            replacements: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// An error (E2513), else a warning (W0038).
    pub fn is_error(&self) -> bool {
        self.kind != Kind::Deprecated
    }
}

/// The note of an identifier that is not on the list.
fn not_listed_note() -> String {
    format!(
        "the identifiers are those of the SPDX License List {LIST_VERSION}; a license that is \
         not on it is written `LicenseRef-<name>`, with its text in the file of `license-file`"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    And,
    Or,
    With,
}

impl Op {
    fn text(self) -> &'static str {
        match self {
            Op::And => "AND",
            Op::Or => "OR",
            Op::With => "WITH",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// An identifier, and whether `+` follows it
    Id(String, bool),
    Op(Op),
    Open,
    Close,
}

/// Splits `text` into tokens with their ranges. An operator not in capitals is a token of the
/// operator and a problem. `Err` at a character that cannot be in an expression.
fn tokens(text: &str, problems: &mut Vec<Problem>) -> Result<Vec<(Token, Range<usize>)>, Problem> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b' ' || c == b'\t' {
            i += 1;
            continue;
        }
        if c == b'(' || c == b')' {
            let t = if c == b'(' { Token::Open } else { Token::Close };
            out.push((t, i..i + 1));
            i += 1;
            continue;
        }
        if c.is_ascii_alphanumeric() || c == b'.' || c == b'-' {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'-')
            {
                i += 1;
            }
            let word = &text[start..i];
            let op = [Op::And, Op::Or, Op::With]
                .into_iter()
                .find(|op| word.eq_ignore_ascii_case(op.text()));
            if let Some(op) = op {
                if word != op.text() {
                    let mut p = Problem::new(
                        Kind::Operator,
                        start..i,
                        format!("operator `{word}` must be written `{}`", op.text()),
                    );
                    p.replacements.push(op.text().to_string());
                    problems.push(p);
                }
                out.push((Token::Op(op), start..i));
                continue;
            }
            let plus = bytes.get(i) == Some(&b'+');
            if plus {
                i += 1;
            }
            out.push((Token::Id(word.to_string(), plus), start..i));
            continue;
        }
        let ch = text[i..].chars().next().expect("inside the text");
        return Err(Problem::new(
            Kind::Syntax,
            i..i + ch.len_utf8(),
            format!("invalid license expression: unexpected character `{ch}`"),
        ));
    }
    Ok(out)
}

/// Reads the tokens by the grammar of the expressions, checking each identifier.
struct Parser<'a> {
    tokens: &'a [(Token, Range<usize>)],
    at: usize,
    /// The length of the text (the place of an error at its end)
    end: usize,
    problems: Vec<Problem>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&(Token, Range<usize>)> {
        self.tokens.get(self.at)
    }

    fn here(&self) -> Range<usize> {
        self.peek().map_or(self.end..self.end, |(_, r)| r.clone())
    }

    fn syntax(&self, what: &str) -> Problem {
        Problem::new(
            Kind::Syntax,
            self.here(),
            format!("invalid license expression: {what}"),
        )
    }

    fn or_expr(&mut self, depth: usize) -> Result<(), Problem> {
        self.and_expr(depth)?;
        while matches!(self.peek(), Some((Token::Op(Op::Or), _))) {
            self.at += 1;
            self.and_expr(depth)?;
        }
        Ok(())
    }

    fn and_expr(&mut self, depth: usize) -> Result<(), Problem> {
        self.with_expr(depth)?;
        while matches!(self.peek(), Some((Token::Op(Op::And), _))) {
            self.at += 1;
            self.with_expr(depth)?;
        }
        Ok(())
    }

    fn with_expr(&mut self, depth: usize) -> Result<(), Problem> {
        // Only a license identifier takes an exception, not a parenthesized expression
        let simple = matches!(self.peek(), Some((Token::Id(..), _)));
        self.primary(depth)?;
        if matches!(self.peek(), Some((Token::Op(Op::With), _))) {
            if !simple {
                return Err(self.syntax("`WITH` can follow only a license identifier"));
            }
            self.at += 1;
            match self.peek().cloned() {
                Some((Token::Id(id, plus), r)) => {
                    self.at += 1;
                    if plus {
                        return Err(Problem::new(
                            Kind::Syntax,
                            r.end - 1..r.end,
                            "invalid license expression: `+` cannot follow an exception"
                                .to_string(),
                        ));
                    }
                    self.exception(&id, r);
                }
                _ => return Err(self.syntax("expected an exception after `WITH`")),
            }
            if matches!(self.peek(), Some((Token::Op(Op::With), _))) {
                return Err(self.syntax("only one exception can follow a license"));
            }
        }
        Ok(())
    }

    fn primary(&mut self, depth: usize) -> Result<(), Problem> {
        match self.peek().cloned() {
            Some((Token::Open, _)) => {
                if depth >= MAX_DEPTH {
                    return Err(self.syntax("the parentheses are nested too deeply"));
                }
                self.at += 1;
                self.or_expr(depth + 1)?;
                match self.peek() {
                    Some((Token::Close, _)) => {
                        self.at += 1;
                        Ok(())
                    }
                    None => Err(self.syntax("expected `)`")),
                    Some(_) => Err(self.syntax("expected `AND`, `OR`, `WITH` or `)`")),
                }
            }
            Some((Token::Id(id, plus), r)) => {
                self.at += 1;
                self.license(&id, plus, r)
            }
            _ => Err(self.syntax("expected a license identifier")),
        }
    }

    /// The license `id` (with `+` when `plus`) at `r`.
    fn license(&mut self, id: &str, plus: bool, r: Range<usize>) -> Result<(), Problem> {
        if let Some(name) = id.strip_prefix("LicenseRef-") {
            if name.is_empty() {
                return Err(Problem::new(
                    Kind::Syntax,
                    r,
                    "invalid license expression: `LicenseRef-` needs a name after it".to_string(),
                ));
            }
            if plus {
                return Err(Problem::new(
                    Kind::Syntax,
                    r.end - 1..r.end,
                    format!("invalid license expression: `+` cannot follow `{id}`"),
                ));
            }
            return Ok(());
        }
        // `GPL-2.0+` is itself a (deprecated) identifier of the list
        let with_plus = format!("{id}+");
        if plus && let Some(deprecated) = lookup(tables::LICENSES, &with_plus) {
            if deprecated {
                self.deprecated("license", &with_plus, r);
            }
            return Ok(());
        }
        let id_range = r.start..r.start + id.len();
        match lookup(tables::LICENSES, id) {
            Some(true) => self.deprecated("license", id, id_range),
            Some(false) => {}
            None if lookup(tables::EXCEPTIONS, id).is_some() => {
                self.problems.push(Problem::new(
                    Kind::Misuse,
                    id_range,
                    format!("`{id}` is a license exception; write it after a license and `WITH`"),
                ));
            }
            None => {
                let mut p = Problem::new(
                    Kind::Unknown(id.to_string()),
                    id_range,
                    format!("unknown license `{id}`"),
                );
                p.replacements = suggestions(tables::LICENSES, id, true);
                p.notes.push(not_listed_note());
                self.problems.push(p);
            }
        }
        Ok(())
    }

    /// The exception `id` after `WITH`, at `r`.
    fn exception(&mut self, id: &str, r: Range<usize>) {
        match lookup(tables::EXCEPTIONS, id) {
            Some(true) => self.deprecated("license exception", id, r),
            Some(false) => {}
            None if lookup(tables::LICENSES, id).is_some() => {
                self.problems.push(Problem::new(
                    Kind::Misuse,
                    r,
                    format!(
                        "`{id}` is a license, not an exception; join licenses with `AND` or `OR`"
                    ),
                ));
            }
            None => {
                let mut p = Problem::new(
                    Kind::Unknown(id.to_string()),
                    r,
                    format!("unknown license exception `{id}`"),
                );
                p.replacements = suggestions(tables::EXCEPTIONS, id, false);
                p.notes.push(format!(
                    "the identifiers are those of the SPDX License List {LIST_VERSION}"
                ));
                self.problems.push(p);
            }
        }
    }

    fn deprecated(&mut self, what: &str, id: &str, r: Range<usize>) {
        let mut p = Problem::new(Kind::Deprecated, r, format!("{what} `{id}` is deprecated"));
        if let Some((replacements, note)) = replacement(id) {
            p.replacements = replacements.iter().map(|s| s.to_string()).collect();
            p.notes.extend(note.map(str::to_string));
        }
        self.problems.push(p);
    }
}

/// Whether `id` is in `table` (exactly), and whether it is deprecated.
fn lookup(table: &[(&str, bool)], id: &str) -> Option<bool> {
    table
        .binary_search_by(|(i, _)| i.as_bytes().cmp(id.as_bytes()))
        .ok()
        .map(|at| table[at].1)
}

/// What replaces the deprecated `id`.
fn replacement(id: &str) -> Option<(&'static [&'static str], Option<&'static str>)> {
    tables::REPLACEMENTS
        .iter()
        .find(|(i, _, _)| *i == id)
        .map(|(_, r, note)| (*r, *note))
}

/// `text` in lower case, with the runs of spaces, `-` and `_` as one space (the keys of
/// [`tables::VARIANTS`]).
fn folded(text: &str) -> String {
    let mut out = String::new();
    for word in text.split([' ', '\t', '-', '_']).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&word.to_ascii_lowercase());
    }
    out
}

/// The variants table's identifiers for `text`.
fn variant(text: &str) -> Option<&'static [&'static str]> {
    let key = folded(text);
    tables::VARIANTS
        .iter()
        .find(|(v, _)| *v == key)
        .map(|(_, ids)| *ids)
}

/// What an unknown `id` may have meant: the identifier of `table` that differs only in case (or
/// what replaces it, when it is deprecated), else (`variants`) the identifiers of a common
/// variant.
fn suggestions(table: &[(&str, bool)], id: &str, variants: bool) -> Vec<String> {
    if let Some((right, deprecated)) = table.iter().find(|(i, _)| i.eq_ignore_ascii_case(id)) {
        if *deprecated
            && let Some((replacements, _)) = replacement(right)
            && !replacements.is_empty()
        {
            return replacements.iter().map(|s| s.to_string()).collect();
        }
        return vec![right.to_string()];
    }
    if variants {
        return variant(id)
            .map(|ids| ids.iter().map(|s| s.to_string()).collect())
            .unwrap_or_default();
    }
    Vec::new()
}

/// Checks the license expression `text` (`docs/spec/packages.md` 11.1): the problems in the
/// order of the text. A syntax error is the only problem besides the operators before it.
pub fn check(text: &str) -> Vec<Problem> {
    // A common way of writing a license that is not an expression (`MIT License`)
    if lookup(tables::LICENSES, text.trim()).is_none()
        && let Some(ids) = variant(text)
    {
        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len();
        let mut p = Problem::new(
            Kind::Unknown(text.trim().to_string()),
            start..end.max(start),
            format!("`{}` is not an SPDX license expression", text.trim()),
        );
        p.replacements = ids.iter().map(|s| s.to_string()).collect();
        p.notes.push(not_listed_note());
        return vec![p];
    }
    let mut problems = Vec::new();
    let toks = match tokens(text, &mut problems) {
        Ok(t) => t,
        Err(p) => {
            problems.push(p);
            return problems;
        }
    };
    let mut parser = Parser {
        tokens: &toks,
        at: 0,
        end: text.len(),
        problems,
    };
    let parsed = parser.or_expr(0).and_then(|()| match parser.peek() {
        None => Ok(()),
        Some((Token::Close, _)) => Err(parser.syntax("unexpected `)`")),
        Some(_) => Err(parser.syntax("expected `AND`, `OR` or `WITH`")),
    });
    let mut problems = parser.problems;
    if let Err(p) = parsed {
        problems.retain(|q| q.kind == Kind::Operator && q.range.start < p.range.start);
        problems.push(p);
    }
    problems.sort_by_key(|p| p.range.start);
    problems
}

/// The expression a package with `license-file` and no `license` stands for
/// (`docs/spec/packages.md` 11.1): `LicenseRef-` and its name, without `@` and with `-` for `/`.
pub fn license_ref(package: &str) -> String {
    format!(
        "LicenseRef-{}",
        package.trim_start_matches('@').replace('/', "-")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The problems of `text` as `kind range message => replacements` lines.
    fn show(text: &str) -> Vec<String> {
        check(text)
            .iter()
            .map(|p| {
                let kind = match &p.kind {
                    Kind::Syntax => "syntax",
                    Kind::Operator => "operator",
                    Kind::Misuse => "misuse",
                    Kind::Unknown(_) => "unknown",
                    Kind::Deprecated => "deprecated",
                };
                format!(
                    "{kind} {}..{} {} => {}",
                    p.range.start,
                    p.range.end,
                    p.message,
                    p.replacements.join(" | ")
                )
            })
            .collect()
    }

    // Expressions of the grammar with listed identifiers have no problem.
    #[test]
    fn valid_expressions() {
        for text in [
            "MIT",
            "MIT OR Apache-2.0",
            "(MIT OR Apache-2.0) AND BSD-3-Clause",
            "GPL-2.0-only WITH Classpath-exception-2.0",
            "GPL-2.0-or-later+",
            "LicenseRef-acme-eula",
            "MIT AND (LicenseRef-x OR (Zlib))",
            "  MIT\tOR  0BSD ",
        ] {
            assert_eq!(show(text), Vec::<String>::new(), "{text}");
        }
    }

    // The errors of the grammar, each at its place (the end of the text when it ends early).
    #[test]
    fn syntax_errors() {
        for (text, expected) in [
            (
                "",
                "syntax 0..0 invalid license expression: expected a license identifier => ",
            ),
            (
                "MIT OR",
                "syntax 6..6 invalid license expression: expected a license identifier => ",
            ),
            (
                "MIT Apache-2.0",
                "syntax 4..14 invalid license expression: expected `AND`, `OR` or `WITH` => ",
            ),
            (
                "(MIT",
                "syntax 4..4 invalid license expression: expected `)` => ",
            ),
            (
                "MIT)",
                "syntax 3..4 invalid license expression: unexpected `)` => ",
            ),
            (
                "MIT, Zlib",
                "syntax 3..4 invalid license expression: unexpected character `,` => ",
            ),
            (
                "MIT WITH",
                "syntax 8..8 invalid license expression: expected an exception after `WITH` => ",
            ),
            (
                "LicenseRef-a+",
                "syntax 12..13 invalid license expression: `+` cannot follow `LicenseRef-a` => ",
            ),
            (
                "LicenseRef-",
                "syntax 0..11 invalid license expression: `LicenseRef-` needs a name after it => ",
            ),
            (
                "(MIT OR Apache-2.0) WITH Classpath-exception-2.0",
                "syntax 20..24 invalid license expression: `WITH` can follow only a license identifier => ",
            ),
            (
                "MIT WITH Classpath-exception-2.0 WITH Autoconf-exception-2.0",
                "syntax 33..37 invalid license expression: only one exception can follow a license => ",
            ),
        ] {
            assert_eq!(show(text), vec![expected.to_string()], "{text}");
        }
    }

    // Operators are written in capitals; the lower-case ones are read as operators.
    #[test]
    fn operators_in_capitals() {
        assert_eq!(
            show("MIT or Apache-2.0 And Zlib"),
            vec![
                "operator 4..6 operator `or` must be written `OR` => OR",
                "operator 18..21 operator `And` must be written `AND` => AND",
            ]
        );
    }

    // An unknown identifier suggests the spelling of the list, or the identifiers of a variant.
    #[test]
    fn unknown_identifiers() {
        assert_eq!(
            show("mit"),
            vec!["unknown 0..3 unknown license `mit` => MIT"]
        );
        assert_eq!(
            show("Apache2 OR MIT"),
            vec!["unknown 0..7 unknown license `Apache2` => Apache-2.0"]
        );
        assert_eq!(
            show("gpl-3.0"),
            vec!["unknown 0..7 unknown license `gpl-3.0` => GPL-3.0-only"]
        );
        assert_eq!(
            show("Foo-1.0"),
            vec!["unknown 0..7 unknown license `Foo-1.0` => "]
        );
        assert_eq!(
            show("MIT WITH classpath-exception-2.0"),
            vec![
                "unknown 9..32 unknown license exception `classpath-exception-2.0` => Classpath-exception-2.0"
            ]
        );
    }

    // A whole value that is a common variant suggests its identifiers, all of them when it may
    // mean more than one.
    #[test]
    fn variants() {
        assert_eq!(
            show("MIT License"),
            vec!["unknown 0..11 `MIT License` is not an SPDX license expression => MIT"]
        );
        assert_eq!(
            show("GPLv3"),
            vec![
                "unknown 0..5 `GPLv3` is not an SPDX license expression => GPL-3.0-only | GPL-3.0-or-later"
            ]
        );
        assert_eq!(
            show(" Public Domain "),
            vec![
                "unknown 1..14 `Public Domain` is not an SPDX license expression => Unlicense | CC0-1.0"
            ]
        );
    }

    // Licenses and exceptions in the place of the other.
    #[test]
    fn misplaced_exceptions() {
        assert_eq!(
            show("Classpath-exception-2.0"),
            vec![
                "misuse 0..23 `Classpath-exception-2.0` is a license exception; write it after a license and `WITH` => "
            ]
        );
        assert_eq!(
            show("GPL-2.0-only WITH MIT"),
            vec![
                "misuse 18..21 `MIT` is a license, not an exception; join licenses with `AND` or `OR` => "
            ]
        );
    }

    // Deprecated identifiers are warnings with what replaces them; `GPL-2.0+` is one identifier.
    #[test]
    fn deprecated_identifiers() {
        assert_eq!(
            show("GPL-3.0 OR GPL-2.0+"),
            vec![
                "deprecated 0..7 license `GPL-3.0` is deprecated => GPL-3.0-only",
                "deprecated 11..19 license `GPL-2.0+` is deprecated => GPL-2.0-or-later",
            ]
        );
        assert_eq!(
            show("LGPL-2.1-only WITH Nokia-Qt-exception-1.1"),
            vec![
                "deprecated 19..41 license exception `Nokia-Qt-exception-1.1` is deprecated => Qt-LGPL-exception-1.1"
            ]
        );
        let p = check("eCos-2.0");
        assert_eq!(p.len(), 1);
        assert!(!p[0].is_error());
        assert_eq!(
            p[0].notes,
            vec!["write the main license followed by `WITH eCos-exception-2.0`"]
        );
    }

    // Parentheses deeper than the limit are an error, not a deep recursion.
    #[test]
    fn deep_parentheses() {
        let text = format!("{}MIT{}", "(".repeat(100), ")".repeat(100));
        assert_eq!(
            show(&text),
            vec![
                "syntax 64..65 invalid license expression: the parentheses are nested too deeply => "
            ]
        );
    }

    // The tables are in byte order, which `lookup` relies on.
    #[test]
    fn tables_in_order() {
        for table in [tables::LICENSES, tables::EXCEPTIONS] {
            for pair in table.windows(2) {
                assert!(pair[0].0.as_bytes() < pair[1].0.as_bytes(), "{}", pair[1].0);
            }
        }
    }

    // The name a package with only `license-file` stands for.
    #[test]
    fn license_refs() {
        assert_eq!(license_ref("@acme/http-kit"), "LicenseRef-acme-http-kit");
        assert_eq!(license_ref("tool"), "LicenseRef-tool");
    }
}
