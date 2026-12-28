//! The formatter over all the sources (`docs/design/formatter.md` 8.2, 8.3; `docs/spec/fmt.md`
//! 7.2): every `.pas` under `tests/` and `examples/` and every unit of the standard library is
//! formatted, and the formatted text must keep the program (`check_meaning`) and format to
//! itself again (idempotence). A source the formatter refuses must be a case that expects those
//! errors. The ranges left as they were for want of a rule (`unsupported`) are listed in
//! `tests/fmt/unsupported.txt`, which `PUY_UPDATE_GOLDEN=1` rewrites.
//!
//! `stdlib_and_examples_are_formatted` checks that the sources kept formatted (the standard
//! library, its fragments included, and `examples/`; `docs/design/formatter.md` 8.4) are.
//!
//! The fuzzing test changes the spaces and line breaks between the tokens of the formatter's
//! cases and the examples, and adds block comments between them, with a seeded generator, and
//! checks the same of each result (`PUY_FMT_FUZZ_RUNS`, default 1000, and `PUY_FMT_FUZZ_SEED`).

use std::borrow::Cow;

use puy_core::diagnostics::DiagnosticSink;
use puy_core::lexer::Token;
use puy_core::source::{SourceFile, SourceMap};
use puy_core::syntax::SyntaxKind;
use puy_fmt::{FormatOptions, UnformattedReason, check_meaning, format};
use puy_testsuite::kept_formatted::{STDLIB_UNITS, first_difference, format_kept, is_kept};

include!(concat!(env!("OUT_DIR"), "/fmt_sources.rs"));

/// The ranges left as `unsupported` in all the sources, one per line.
const UNSUPPORTED: &str = include_str!("../../../tests/fmt/unsupported.txt");

/// A source to check: its path for the messages, its text and the error codes its case expects
/// (`*` for any: a case of `puy fix`).
struct Source {
    path: String,
    text: Cow<'static, [u8]>,
    expected: &'static [&'static str],
}

/// The sources under `tests/` and `examples/`, then the units of the standard library (their own
/// files; the included fragments are not files the formatter reads alone).
fn all_sources() -> Vec<Source> {
    let mut sources: Vec<Source> = ALL_SOURCES
        .iter()
        .map(|&(path, text, expected)| Source {
            path: path.to_string(),
            text: text.into(),
            expected,
        })
        .collect();
    for unit in puy_stdlib::UNITS {
        let file = &unit.files[0];
        sources.push(Source {
            path: format!("crates/puy-stdlib/units/{}", file.path),
            text: file.documented_text().into_bytes().into(),
            expected: &[],
        });
    }
    sources
}

/// Checks the formatting of `source` (`path` in the messages): a refused source only for errors
/// whose codes are in `expected`, otherwise a formatted text that keeps the program and formats
/// to itself. Returns the failures and adds the `unsupported` ranges to `unsupported`.
fn check_source(
    path: &str,
    source: &[u8],
    expected: &[&str],
    unsupported: &mut Vec<String>,
) -> Vec<String> {
    let options = FormatOptions::default();
    let outcome = format(source, &options);
    let mut failures = Vec::new();
    let Some(text) = outcome.text.as_deref() else {
        let mut unexpected: Vec<String> = outcome
            .diagnostics
            .iter()
            .map(|d| {
                d.code
                    .map_or_else(|| "<no code>".to_string(), |c| c.to_string())
            })
            .filter(|c| !expected.contains(&c.as_str()) && !expected.contains(&"*"))
            .collect();
        unexpected.sort();
        unexpected.dedup();
        // A diagnostic without a code is never expected
        if !unexpected.is_empty() || outcome.diagnostics.is_empty() {
            failures.push(format!(
                "{path}: refused for errors its case does not expect: {unexpected:?}"
            ));
        }
        return failures;
    };
    if let Err(e) = check_meaning(source, &outcome) {
        failures.push(format!(
            "{path}: formatting changed the program: {}",
            e.detail
        ));
    }
    let file = SourceFile::new(path, source.to_vec());
    for u in &outcome.unformatted {
        if u.reason == UnformattedReason::Unsupported {
            let start = file.line_col(u.range.start());
            let end = file.line_col(u.range.end());
            unsupported.push(format!(
                "{path}:{}:{}-{}:{}",
                start.line, start.column, end.line, end.column
            ));
        }
    }
    let again = format(text.as_bytes(), &options);
    if again.text.as_deref() != Some(text) {
        failures.push(format!(
            "{path}: formatting the formatted text again changes it:\n--- once\n{text}\n--- twice\n{}",
            again.text.as_deref().unwrap_or("<refused>")
        ));
    }
    failures
}

// Every source formats to a text that keeps the program and is formatted already, and the
// sources refused are the cases that expect those errors (`docs/design/formatter.md` 8.3).
#[test]
fn all_sources_keep_their_meaning_and_format_idempotently() {
    let mut failures = Vec::new();
    let mut unsupported = Vec::new();
    for s in all_sources() {
        failures.extend(check_source(&s.path, &s.text, s.expected, &mut unsupported));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    let mut actual = unsupported.join("\n");
    actual.push('\n');
    // A checkout on Windows may end the lines of the file with CRLF
    if actual == UNSUPPORTED.replace("\r\n", "\n") {
        return;
    }
    if std::env::var_os("PUY_UPDATE_GOLDEN").is_some_and(|v| v == "1") {
        let path = std::path::Path::new(puy_testsuite::TESTS_DIR).join("fmt/unsupported.txt");
        std::fs::write(&path, &actual)
            .unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
        return;
    }
    panic!(
        "the ranges left as `unsupported` changed; check them and update tests/fmt/unsupported.txt \
         with PUY_UPDATE_GOLDEN=1\n--- expected\n{UNSUPPORTED}\n--- actual\n{actual}"
    );
}

// The standard library (each unit's file and the fragments it includes) and the examples are
// formatted already (`docs/design/formatter.md` 8.4), so that they show the one style.
#[test]
fn stdlib_and_examples_are_formatted() {
    let mut files: Vec<(String, Cow<'static, [u8]>)> = Vec::new();
    for unit in puy_stdlib::UNITS {
        for file in unit.files {
            let path = format!("{STDLIB_UNITS}/{}", file.path);
            files.push((path, file.documented_text().into_bytes().into()));
        }
    }
    let stdlib = files.len();
    for &(path, text, _) in ALL_SOURCES {
        if is_kept(path) {
            files.push((path.to_string(), text.into()));
        }
    }
    assert!(files.len() > stdlib, "the examples are among the sources");
    assert!(
        files.iter().all(|(path, _)| is_kept(path)),
        "every file of the standard library is kept formatted"
    );
    let mut failures = Vec::new();
    for (path, text) in &files {
        // A checkout on Windows may end the lines of the files with CRLF
        let text = String::from_utf8_lossy(text).replace("\r\n", "\n");
        match format_kept(path, text.as_bytes()) {
            Ok(formatted) if formatted == text => {}
            Ok(formatted) => failures.push(format!(
                "{path}: not formatted\n{}",
                first_difference(&text, &formatted)
            )),
            Err(e) => failures.push(e),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} files are not formatted; format them with \
         `cargo run -p puy-testsuite --bin fmt-stdlib`\n\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
}

/// A xorshift generator, as in `http_fuzz.rs`.
struct Rng(u64);

impl Rng {
    fn index(&mut self, count: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % count as u64) as usize
    }
}

/// The spaces a run of spaces and line breaks becomes: with a line break, and without.
const BREAKS: &[&str] = &[
    "\n", "\n\n", "\n\n\n", "\r\n", " \n  ", "\n      ", "\t\n\t",
];
const SPACES: &[&str] = &[" ", "  ", "\t", "        "];

/// The block comments added between two tokens: short ones, and one long enough to break most
/// lines it is on. What follows each is a space or a line break of the lists above.
const COMMENTS: &[&str] = &[
    "{ c }",
    "(* c *)",
    "{ a } { b }",
    "{ a comment long enough that the line it is on does not fit any more }",
];

/// Whether a block comment between the significant tokens `before` and `after` can be moved by
/// formatting again: where the line breaks before it, it is put at the start of the line, and
/// formatting that puts it on a line of its own. After a binary operator it stays
/// (`docs/spec/fmt.md` 2.6); these places are still to be decided
/// (`docs/todo/found/M7-225-fmt-comment-before-break.md`), so no comment is added there:
///
/// - before a binary operator (a sign counts as one: only the parser tells them apart);
/// - after `:=`, and after the `=` of a constant or variable (any `=`, as above);
/// - before a directive of a routine, after the `;` of its heading or of another directive;
/// - before an `else` on the line of the statement before it.
fn comment_moves(before: &Token, after: &Token, source: &[u8]) -> bool {
    use SyntaxKind::*;
    let directive = || {
        const DIRECTIVES: &[&str] = &[
            "abstract",
            "assembler",
            "cdecl",
            "deprecated",
            "dispid",
            "dynamic",
            "experimental",
            "export",
            "external",
            "far",
            "final",
            "forward",
            "inline",
            "library",
            "local",
            "message",
            "native",
            "near",
            "overload",
            "override",
            "pascal",
            "platform",
            "register",
            "reintroduce",
            "safecall",
            "static",
            "stdcall",
            "varargs",
            "virtual",
            "winapi",
        ];
        let text = &source[after.start() as usize..after.end() as usize];
        DIRECTIVES
            .iter()
            .any(|d| text.eq_ignore_ascii_case(d.as_bytes()))
    };
    matches!(before.kind, ASSIGN | EQ)
        || matches!(
            after.kind,
            EQ | NE
                | LT
                | GT
                | LE
                | GE
                | IN_KW
                | IS_KW
                | PLUS
                | MINUS
                | OR_KW
                | XOR_KW
                | STAR
                | SLASH
                | DIV_KW
                | MOD_KW
                | AND_KW
                | SHL_KW
                | SHR_KW
                | AS_KW
                | ELSE_KW
        )
        || (before.kind == SEMICOLON && directive())
}

/// For each of `tokens`, whether a block comment can be added before it: not where
/// [`comment_moves`], nor before an item of a `uses` clause, where two comments on one line after
/// a blank line are split (`docs/todo/found/M7-225-fmt-uses-comments-after-blank.md`). Nowhere
/// when the source has a comment where [`comment_moves`] already: a comment added elsewhere on
/// its line can make it move.
fn comment_places(tokens: &[Token], source: &[u8]) -> Vec<bool> {
    let mut places = vec![false; tokens.len()];
    let mut before: Option<&Token> = None;
    // The first token after `before`
    let mut gap = 0;
    let mut in_uses = false;
    for (i, t) in tokens.iter().enumerate() {
        if t.kind.is_trivia() {
            continue;
        }
        if let Some(before) = before {
            let uses_item =
                in_uses && matches!(before.kind, SyntaxKind::USES_KW | SyntaxKind::COMMA);
            if !comment_moves(before, t, source) {
                places[gap..=i].fill(!uses_item);
            } else if tokens[gap..i]
                .iter()
                .any(|t| t.kind == SyntaxKind::BLOCK_COMMENT)
            {
                return vec![false; tokens.len()];
            }
        }
        in_uses = t.kind == SyntaxKind::USES_KW || in_uses && t.kind != SyntaxKind::SEMICOLON;
        before = Some(t);
        gap = i + 1;
    }
    places
}

/// `source` with some of the runs of spaces and line breaks between its tokens changed: each
/// stays at least one character, and keeps a line break where one ends a line comment or
/// starts the file's first line after a `#!` line. The runs before the first token stay. Half of
/// the results also have block comments added between their tokens ([`comment_places`]).
fn mutate(rng: &mut Rng, source: &[u8]) -> Vec<u8> {
    let mut sources = SourceMap::new();
    let id = sources.add(SourceFile::new("<fuzz>", source.to_vec()));
    let mut sink = DiagnosticSink::new();
    let tokens = puy_core::lexer::lex(id, sources.get(id), &mut sink, false).tokens;
    let space = |k: SyntaxKind| matches!(k, SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE);
    // How often a run changes: from every run to one in eight
    let odds = 1 + rng.index(8);
    // How often a comment is added before a token: from one in four to one in 64
    let comment_odds = (rng.index(2) == 0).then(|| 4 << rng.index(5));
    let places = comment_places(&tokens, source);
    let mut out = Vec::with_capacity(source.len() + 64);
    let mut i = 0;
    let mut seen_token = false;
    while i < tokens.len() {
        let t = &tokens[i];
        if !space(t.kind) {
            if let Some(odds) = comment_odds
                && places[i]
                && rng.index(odds) == 0
            {
                out.extend_from_slice(COMMENTS[rng.index(COMMENTS.len())].as_bytes());
                let after = [SPACES, BREAKS][rng.index(2)];
                out.extend_from_slice(after[rng.index(after.len())].as_bytes());
            }
            out.extend_from_slice(&source[t.start() as usize..t.end() as usize]);
            seen_token |= t.kind != SyntaxKind::BOM;
            i += 1;
            continue;
        }
        let start = t.start() as usize;
        let before = i.checked_sub(1).map(|j| tokens[j].kind);
        while i < tokens.len() && space(tokens[i].kind) {
            i += 1;
        }
        let end = tokens[i - 1].end() as usize;
        let run = &source[start..end];
        if !seen_token || rng.index(odds) != 0 {
            out.extend_from_slice(run);
            continue;
        }
        let needs_break = matches!(before, Some(SyntaxKind::LINE_COMMENT | SyntaxKind::SHEBANG));
        let choices = if needs_break || rng.index(2) == 0 {
            BREAKS
        } else {
            SPACES
        };
        out.extend_from_slice(choices[rng.index(choices.len())].as_bytes());
    }
    out
}

fn setting<T: std::str::FromStr>(name: &str, default: T) -> T {
    match std::env::var(name) {
        Ok(value) => value
            .parse()
            .unwrap_or_else(|_| panic!("{name}: invalid value {value:?}")),
        Err(std::env::VarError::NotPresent) => default,
        Err(error) => panic!("{name}: {error}"),
    }
}

// Changing the spaces and line breaks between the tokens of a source the formatter accepts, and
// adding comments between them, leaves one it accepts, and its formatted text keeps the program
// and is formatted already.
#[test]
fn fuzzed_spacing_keeps_meaning_and_formats_idempotently() {
    let options = FormatOptions::default();
    // The inputs of the formatter's cases and the examples that the formatter accepts
    let seeds: Vec<(&str, &[u8])> = ALL_SOURCES
        .iter()
        .filter(|(path, ..)| {
            (path.starts_with("tests/fmt/") && !path.ends_with(".fmt.pas"))
                || path.starts_with("examples/")
        })
        .filter(|(_, text, _)| format(text, &options).text.is_some())
        .map(|&(path, text, _)| (path, text))
        .collect();
    for dir in ["tests/fmt/", "examples/"] {
        assert!(
            seeds.iter().any(|(p, _)| p.starts_with(dir)),
            "the fuzzing has inputs from {dir}"
        );
    }
    let runs = setting("PUY_FMT_FUZZ_RUNS", 1_000);
    let seed = setting("PUY_FMT_FUZZ_SEED", 1u64);
    let mut rng = Rng(if seed == 0 { u64::MAX } else { seed });
    for iteration in 0..runs {
        let (path, text) = seeds[rng.index(seeds.len())];
        let input = mutate(&mut rng, text);
        let name = format!("{path} (seed {seed}, iteration {iteration})");
        let mut unsupported = Vec::new();
        // Spaces, line breaks and comments never make an error, so no error is expected
        let failures = check_source(&name, &input, &[], &mut unsupported);
        assert!(
            failures.is_empty(),
            "{}\n--- input\n{}",
            failures.join("\n\n"),
            String::from_utf8_lossy(&input)
        );
    }
}
