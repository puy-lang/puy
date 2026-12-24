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
//! cases and the examples, with a seeded generator, and checks the same of each result
//! (`PUY_FMT_FUZZ_RUNS`, default 1000, and `PUY_FMT_FUZZ_SEED`).

use puy_core::diagnostics::DiagnosticSink;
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
    text: &'static [u8],
    expected: &'static [&'static str],
}

/// The sources under `tests/` and `examples/`, then the units of the standard library (their own
/// files; the included fragments are not files the formatter reads alone).
fn all_sources() -> Vec<Source> {
    let mut sources: Vec<Source> = ALL_SOURCES
        .iter()
        .map(|&(path, text, expected)| Source {
            path: path.to_string(),
            text,
            expected,
        })
        .collect();
    for unit in puy_stdlib::UNITS {
        let file = &unit.files[0];
        sources.push(Source {
            path: format!("crates/puy-stdlib/units/{}", file.path),
            text: file.text().as_bytes(),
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
        failures.extend(check_source(&s.path, s.text, s.expected, &mut unsupported));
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
    let mut files: Vec<(String, &[u8])> = Vec::new();
    for unit in puy_stdlib::UNITS {
        for file in unit.files {
            let path = format!("{STDLIB_UNITS}/{}", file.path);
            files.push((path, file.text().as_bytes()));
        }
    }
    let stdlib = files.len();
    for &(path, text, _) in ALL_SOURCES {
        if is_kept(path) {
            files.push((path.to_string(), text));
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

/// `source` with some of the runs of spaces and line breaks between its tokens changed: each
/// stays at least one character, and keeps a line break where one ends a line comment or
/// starts the file's first line after a `#!` line. The runs before the first token stay.
fn mutate(rng: &mut Rng, source: &[u8]) -> Vec<u8> {
    let mut sources = SourceMap::new();
    let id = sources.add(SourceFile::new("<fuzz>", source.to_vec()));
    let mut sink = DiagnosticSink::new();
    let tokens = puy_core::lexer::lex(id, sources.get(id), &mut sink, false).tokens;
    let space = |k: SyntaxKind| matches!(k, SyntaxKind::WHITESPACE | SyntaxKind::NEWLINE);
    // How often a run changes: from every run to one in eight
    let odds = 1 + rng.index(8);
    let mut out = Vec::with_capacity(source.len() + 64);
    let mut i = 0;
    let mut seen_token = false;
    while i < tokens.len() {
        let t = &tokens[i];
        if !space(t.kind) {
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

// Changing the spaces and line breaks between the tokens of a source the formatter accepts
// leaves one it accepts, and its formatted text keeps the program and is formatted already.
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
        // Spaces and line breaks never make an error, so no error is expected
        let failures = check_source(&name, &input, &[], &mut unsupported);
        assert!(
            failures.is_empty(),
            "{}\n--- input\n{}",
            failures.join("\n\n"),
            String::from_utf8_lossy(&input)
        );
    }
}
