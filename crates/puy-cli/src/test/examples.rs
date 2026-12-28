//! The examples in the documentation that `puy test` checks (`docs/spec/doc-comments.md` 8): how a
//! code block is compiled, and how what it did is judged by its mark and its comments. Where the
//! code blocks come from is not known here ([`super::doc_examples`], [`super::markdown`]).

use std::fmt::Write;
use std::ops::RangeInclusive;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use puy_core::diagnostics::render;
use puy_core::doc::comment::CodeBlock;
use puy_core::driver::{CompileOptions, CompileOutput, ExampleSource, compile_example};
use puy_core::source::{SourceMap, Span};
use puy_core::syntax::SyntaxKind;

use super::*;
use crate::deps::PackageProvider;

/// What is checked of an example.
enum Kind {
    /// `pascal`
    Run,
    /// `pascal no-run`
    Compile,
    /// `pascal compile-fail`
    CompileFail,
    /// Nothing can be: why.
    Wrong(String),
}

/// An example to check.
pub(super) struct Example {
    /// Its name as a test.
    pub(super) name: String,
    /// The unit (or the document) it is reported under.
    suite: String,
    kind: Kind,
    source: ExampleSource,
    lines: RangeInclusive<u32>,
}

/// Where the code of an example is.
struct Place {
    /// The path of its file, from the working directory and from the package root.
    path: String,
    module_path: String,
    /// The line of an example without code.
    line: u32,
    /// See [`ExampleSource::prefix`].
    prefix: Option<String>,
}

/// Whether a code block is an example (`docs/spec/doc-comments.md` 3), whatever its mark.
pub(super) fn is_example(block: &CodeBlock) -> bool {
    block.info.split_whitespace().next() == Some("pascal")
}

/// The name of the example `number` (from 1) of what is called `of`.
pub(super) fn example_name(of: &str, number: u32) -> String {
    match number {
        1 => format!("{of} (example)"),
        n => format!("{of} (example {n})"),
    }
}

/// The files that the paths of the command name.
pub(super) struct Chosen {
    /// From the package root, each ending with `/` for a folder (empty for the root itself).
    /// `None` without paths: every file.
    named: Option<Vec<String>>,
}

impl Chosen {
    pub(super) fn new(args: &TestArgs, root: &PackageRoot) -> Self {
        let from_root = |p: &String| {
            if std::path::Path::new(p).is_dir() {
                let inside = rel_from_root(&format!("{p}/x"), root.levels)?;
                return inside.strip_suffix('x').map(str::to_string);
            }
            rel_from_root(p, root.levels)
        };
        let named = || args.paths.iter().filter_map(from_root).collect();
        Self {
            named: (!args.paths.is_empty()).then(named),
        }
    }

    /// Whether the file `rel` (from the package root) is one of them.
    pub(super) fn has(&self, rel: &str) -> bool {
        let is_in = |n: &str| (n.is_empty() || n.ends_with('/')) && rel.starts_with(n);
        self.named
            .as_ref()
            .is_none_or(|named| named.iter().any(|n| n == rel || is_in(n)))
    }
}

impl Example {
    /// The example of `block`, in a file of `sources` of the package at `prefix`; the rest is as
    /// for [`Example::new`].
    pub(super) fn of_block(
        name: String,
        suite: String,
        block: &CodeBlock,
        sources: &SourceMap,
        prefix: &str,
        uses: Vec<String>,
    ) -> Option<Example> {
        let path = sources.get(block.place.file).path.clone();
        let code: Vec<(u32, String)> = block
            .lines
            .iter()
            .map(|l| {
                let line = sources.get(l.place.file).line_bytes(l.place.line - 1);
                let line = String::from_utf8_lossy(line);
                // The code is the end of the line: it stays at its columns
                let code = l.text.trim_start();
                if code.is_empty() {
                    return (l.place.line, String::new());
                }
                let before = line.strip_suffix(code).unwrap_or_default();
                let blank = |c| if c == '\t' { '\t' } else { ' ' };
                let text = before.chars().map(blank).collect::<String>() + code;
                (l.place.line, text)
            })
            .collect();
        let module_path = path.strip_prefix(prefix).unwrap_or(&path).to_string();
        Example::new(
            name,
            suite,
            &block.info,
            Place {
                path,
                module_path,
                line: block.place.line,
                prefix: Some(prefix.to_string()),
            },
            &code,
            uses,
        )
    }

    /// The example of a code block with the info string `info` and the lines `code`, each with its
    /// number in the file (from 1, in order) and spaces in place of what is before the code on
    /// it. `uses`: the units it uses without naming them. `None` for a block that is not checked.
    fn new(
        name: String,
        suite: String,
        info: &str,
        place: Place,
        code: &[(u32, String)],
        uses: Vec<String>,
    ) -> Option<Example> {
        let mut words = info.split_whitespace();
        if words.next() != Some("pascal") {
            return None;
        }
        let marks: Vec<&str> = words.collect();
        let kind = match marks[..] {
            [] => Kind::Run,
            ["no-run"] => Kind::Compile,
            ["compile-fail"] => Kind::CompileFail,
            ["ignore"] => return None,
            _ => Kind::Wrong(format!(
                "unknown mark `{}`: `no-run`, `compile-fail` or `ignore` can follow `pascal`",
                marks.join(" ")
            )),
        };
        let first = code.first().map_or(place.line, |(n, _)| *n);
        let last = code.last().map_or(first, |(n, _)| *n);
        let mut text = String::new();
        let mut at = 1;
        for (number, line) in code {
            while at < *number {
                text.push('\n');
                at += 1;
            }
            text.push_str(line);
        }
        // An example without code
        text.push_str(&"\n".repeat(first.saturating_sub(at) as usize + 1));
        Some(Example {
            name,
            suite,
            kind,
            source: ExampleSource {
                path: place.path,
                module_path: place.module_path,
                text,
                line: first,
                uses,
                prefix: place.prefix,
            },
            lines: first..=last,
        })
    }

    fn location(&self) -> TestLocation {
        TestLocation {
            unit: self.suite.clone(),
            file: self.source.module_path.clone(),
            line: self.source.line,
        }
    }

    /// Compiles the example, and judges it unless it is to run.
    fn compile(
        &self,
        provider: &mut dyn SourceProvider,
        co: &CompileOptions,
    ) -> Result<Compiled, ExamplesError> {
        let start = Instant::now();
        let done = |outcome, details| {
            let mut report = TestReport::new(self.name.clone(), self.location(), outcome, details);
            report.elapsed = start.elapsed();
            Ok(Compiled::Done(Box::new(report)))
        };
        if let Kind::Wrong(why) = &self.kind {
            let at = format!("{}:{}", self.source.module_path, self.source.line);
            return done(Outcome::Error, format!("error: {why}\n  {at}\n"));
        }
        let mut out = compile_example(&self.source, provider, co);
        let comments = Comments::of(&out, self);
        let missing = comments.missing_warnings(&out, self);
        out.diagnostics.retain(Diagnostic::is_error);
        // The units it uses have errors, whatever the example is
        if !out.diagnostics.is_empty()
            && out
                .diagnostics
                .iter()
                .all(|d| line_in_example(d, &out).is_none())
        {
            return Err(ExamplesError::Unit(out.diagnostics, out.sources));
        }
        if matches!(self.kind, Kind::CompileFail) {
            if comments.errors.is_empty() {
                let at = format!("{}:{}", self.source.module_path, self.source.line);
                return done(
                    Outcome::Error,
                    format!("error: a `compile-fail` example has no `// error: <code>`\n  {at}\n"),
                );
            }
            let mut wrong = comments.wrong_errors(&out, self);
            if !wrong.is_empty() {
                wrong.insert_str(
                    0,
                    "error: the errors are not those of the `// error:` comments\n",
                );
                wrong.push_str(&render::render_all(&out.diagnostics, &out.sources));
                return done(Outcome::Fail, wrong);
            }
        } else if !out.diagnostics.is_empty() {
            let text = render::render_all(&out.diagnostics, &out.sources);
            return done(Outcome::Error, text);
        }
        if !missing.is_empty() {
            return done(Outcome::Fail, missing);
        }
        if !matches!(self.kind, Kind::Run) {
            return done(Outcome::Ok, String::new());
        }
        let raises = match &comments.raises[..] {
            [] => None,
            [one] => Some(one.clone()),
            [_, (line, _), ..] => {
                let at = format!("{}:{line}", self.source.module_path);
                return done(
                    Outcome::Error,
                    format!(
                        "error: more than one `// raises:`; the example ends at the first\n  {at}\n"
                    ),
                );
            }
        };
        let invalid = |e: String| ExamplesError::Module(e);
        let bytes = out
            .module
            .ok_or_else(|| invalid("an example without errors has no module".to_string()))?;
        let module =
            Module::decode(&bytes, puy_core::VERSION).map_err(|e| invalid(e.to_string()))?;
        let module = VerifiedModule::new(Arc::new(module)).map_err(|e| invalid(e.to_string()))?;
        Ok(Compiled::Run(Arc::new(RunnableExample {
            name: self.name.clone(),
            suite: self.suite.clone(),
            file: self.source.module_path.clone(),
            lines: self.lines.clone(),
            skip_class: skip_test_class(module.module()),
            module,
            output: comments.output,
            raises,
        })))
    }
}

/// Why no test is run for the examples.
pub(super) enum ExamplesError {
    /// The units have errors.
    Unit(Vec<Diagnostic>, SourceMap),
    /// The compiler made a module that is not valid.
    Module(String),
}

/// A checked example, or one that is to run.
pub(super) enum Compiled {
    Done(Box<TestReport>),
    Run(Arc<RunnableExample>),
}

/// Compiles the examples on `jobs` threads, this one among them. Of the errors that stop the
/// tests, returns the one of the first example that has one, however many threads there are.
pub(super) fn compile_all(
    examples: &[Example],
    provider: &PackageProvider,
    co: &CompileOptions,
    jobs: usize,
) -> Result<Vec<Compiled>, ExamplesError> {
    // The coverage is of the tests only, and the warnings of an example are what its comments
    // expect, whatever `[warnings]` makes of them
    let mut co = CompileOptions {
        coverage: false,
        ..co.clone()
    };
    co.build.warnings.clear();
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let compiled: Vec<OnceLock<_>> = examples.iter().map(|_| OnceLock::new()).collect();
    let work = || {
        // Every example before one that failed has been taken, and is compiled to the end
        while !failed.load(Ordering::Relaxed) {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(example) = examples.get(i) else {
                return;
            };
            let result = example.compile(&mut &*provider, &co);
            if result.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            let first = compiled[i].set(result).is_ok();
            assert!(first, "each example is taken once");
        }
    };
    std::thread::scope(|s| {
        for _ in 1..jobs {
            // As large as the stack of this one. The others do the work of a thread that cannot
            // be started
            let thread = std::thread::Builder::new().stack_size(runtime::launch::BIG_STACK);
            if thread.spawn_scoped(s, work).is_err() {
                break;
            }
        }
        work();
    });
    // An example that was not compiled comes after one that failed, where this ends
    let compiled = compiled.into_iter().filter_map(OnceLock::into_inner);
    compiled.collect()
}

/// The comments of an example that say what it does, with their lines.
#[derive(Default)]
struct Comments {
    /// `// => text`
    output: Vec<(u32, String)>,
    /// `// raises: class`
    raises: Vec<(u32, String)>,
    /// `// error: code`
    errors: Vec<(u32, String)>,
    /// `// warning: name`
    warnings: Vec<(u32, String)>,
}

impl Comments {
    fn of(out: &CompileOutput, example: &Example) -> Comments {
        let mut found = Comments::default();
        let Some(cst) = &out.stages.cst else {
            return found;
        };
        let file = &out.sources.files()[0];
        let tokens = cst.descendants_with_tokens().filter_map(|e| e.into_token());
        for token in tokens.filter(|t| t.kind() == SyntaxKind::LINE_COMMENT) {
            let line = file.line_col(token.text_range().start()).line;
            let text = token.text().trim_start_matches('/').trim();
            if !example.lines.contains(&line) {
                continue;
            }
            for (mark, list) in [
                ("=>", &mut found.output),
                ("raises:", &mut found.raises),
                ("warning:", &mut found.warnings),
            ] {
                if let Some(rest) = text.strip_prefix(mark) {
                    // The spaces the output starts with are kept after the first
                    let rest = rest.strip_prefix(' ').unwrap_or(rest);
                    list.push((line, rest.to_string()));
                }
            }
        }
        // The errors are found in the text: the comment after a string that does not end is no
        // comment of the program
        for (i, line) in example.source.text.lines().enumerate() {
            for comment in line.split("//").skip(1) {
                if let Some(code) = comment.trim_start().strip_prefix("error:") {
                    found.errors.push((i as u32 + 1, code.trim().to_string()));
                }
            }
        }
        found
    }

    /// The differences between the errors and the comments, a line each.
    fn wrong_errors(&self, out: &CompileOutput, example: &Example) -> String {
        let path = &example.source.module_path;
        let mut text = String::new();
        // An error elsewhere has no line of the example, even where the numbers agree
        let mut errors: Vec<(Option<u32>, String)> = out
            .diagnostics
            .iter()
            .map(|d| (line_in_example(d, out), code_of(d)))
            .collect();
        errors.sort();
        errors.dedup();
        for (line, code) in &self.errors {
            if !errors.iter().any(|(l, c)| *l == Some(*line) && c == code) {
                writeln!(text, "  {path}:{line}: no error {code}").unwrap();
            }
        }
        for (line, code) in &errors {
            let expected = self
                .errors
                .iter()
                .any(|(l, c)| *line == Some(*l) && c == code);
            match line {
                _ if expected => {}
                Some(line) => {
                    writeln!(text, "  {path}:{line}: error {code} has no comment").unwrap();
                }
                None => writeln!(text, "  error {code} is not in the example").unwrap(),
            }
        }
        text
    }

    /// Why the example fails for a `// warning:` nothing was warned of (empty if there is none).
    /// The other warnings are not reported.
    fn missing_warnings(&self, out: &CompileOutput, example: &Example) -> String {
        let warned = |line: u32, name: &str| {
            out.diagnostics.iter().any(|d| {
                !d.is_error()
                    && line_in_example(d, out) == Some(line)
                    && (d.name() == Some(name) || code_of(d) == name)
            })
        };
        let mut text = String::new();
        for (line, name) in &self.warnings {
            let name = name.trim();
            if !warned(*line, name) {
                let path = &example.source.module_path;
                writeln!(text, "error: no warning `{name}`\n  {path}:{line}").unwrap();
            }
        }
        text
    }
}

/// The line of a diagnostic in the file compiled.
fn line_in_example(d: &Diagnostic, out: &CompileOutput) -> Option<u32> {
    let span: Span = out.sources.resolve(d.primary.as_ref()?.span);
    (span.file.0 == 0).then(|| out.sources.line_col(span).line)
}

fn code_of(d: &Diagnostic) -> String {
    d.code.map(|c| c.to_string()).unwrap_or_default()
}

/// An example compiled to run, with what its comments say it does.
pub(super) struct RunnableExample {
    pub(super) name: String,
    suite: String,
    file: String,
    lines: RangeInclusive<u32>,
    pub(super) module: VerifiedModule,
    pub(super) skip_class: Option<u32>,
    output: Vec<(u32, String)>,
    raises: Option<(u32, String)>,
}

impl RunnableExample {
    pub(super) fn location(&self) -> TestLocation {
        TestLocation {
            unit: self.suite.clone(),
            file: self.file.clone(),
            line: *self.lines.start(),
        }
    }

    /// The result of the example from how it ended, as [`judge`] of a test, and what it wrote. An
    /// exception that `// raises:` expects is taken out of `program`, and with it the leaks: the
    /// example stopped there.
    pub(super) fn judge(
        &self,
        program: &mut Option<ExitStatus>,
        last: &mut Option<ExitStatus>,
        timeout: u64,
        stdout: &[u8],
    ) -> (Outcome, String) {
        let mut wrong = String::new();
        if let (Some((line, class)), Some(p)) = (&self.raises, program.as_mut()) {
            let at = format!("  {}:{line}\n", self.file);
            match &p.kind {
                ExitKind::UncaughtException(report) if self.raised(report, *line, class.trim()) => {
                    p.kind = ExitKind::Code(p.code);
                    if let Some(last) = last {
                        last.leaks.clear();
                    }
                }
                ExitKind::UncaughtException(_) => {
                    wrong =
                        format!("error: the exception is not that of `// raises: {class}`\n{at}");
                }
                ExitKind::Code(_) => {
                    wrong = format!("error: no exception: `// raises: {class}`\n{at}");
                }
            }
        }
        let (mut outcome, mut details) =
            super::judge(program.as_ref(), last.as_ref(), timeout, self.skip_class);
        // What the comments say is judged of an example that ended on its own
        let ended = program.as_ref().is_some_and(|p| !p.halted)
            && last.as_ref().is_some_and(|l| l.fini_exceptions.is_empty());
        if outcome == Outcome::Skip || !ended {
            return (outcome, details);
        }
        if wrong.is_empty() && outcome == Outcome::Ok {
            wrong = self.wrong_output(stdout);
        }
        if !wrong.is_empty() {
            outcome = Outcome::Fail;
            details.insert_str(0, &wrong);
        }
        (outcome, details)
    }

    /// Whether the exception is a `class`, or a descendant, that left the line `line`: the
    /// innermost frame in the example (the unit it documents is in the same file).
    fn raised(&self, report: &ExceptionReport, line: u32, class: &str) -> bool {
        let named = |ty: &u32| {
            let name = self.module.module().type_name(*ty).unwrap_or_default();
            // A built-in class has no unit in its name, but can be written with one
            let class = match class.rsplit_once('.') {
                Some((unit, last)) if !name.contains('.') && self.uses_unit(unit) => last,
                _ => class,
            };
            let start = name.len().checked_sub(class.len());
            start.is_some_and(|at| {
                name.get(at..)
                    .is_some_and(|end| end.eq_ignore_ascii_case(class))
                    && (at == 0 || name[..at].ends_with('.'))
            })
        };
        let innermost = report
            .stack
            .iter()
            .find(|f| f.boundary.is_none() && f.file == self.file && self.lines.contains(&f.line));
        innermost.is_some_and(|f| f.line == line) && report.class_types.iter().any(named)
    }

    /// Whether `name` names a unit of the program (`System.SysUtils`, or `SysUtils` for it).
    fn uses_unit(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        let units = &self.module.module().units;
        let mut names = units.iter().map(|u| u.name.to_ascii_lowercase());
        name == "system" || names.any(|u| u == name || u.ends_with(&format!(".{name}")))
    }

    /// The first difference between the lines written and the `// =>` comments; empty without
    /// one, and for an example without such comments.
    fn wrong_output(&self, stdout: &[u8]) -> String {
        if self.output.is_empty() {
            return String::new();
        }
        let stdout = String::from_utf8_lossy(stdout);
        let mut written = stdout.lines().map(str::trim_end);
        let mut expected = self.output.iter();
        let head = "error: the output is not that of the `// =>` comments\n";
        loop {
            let difference = match (expected.next(), written.next()) {
                (None, None) => return String::new(),
                (Some((_, e)), Some(w)) if e.trim_end() == w => continue,
                (Some((line, e)), w) => {
                    let found = w.map_or("the end of the output".to_string(), |w| format!("`{w}`"));
                    format!("{}:{line}: expected `{}`, found {found}", self.file, e)
                }
                (None, Some(w)) => {
                    let (line, _) = self.output.last().expect("there are comments");
                    format!("{}:{line}: `{w}` was written after the last", self.file)
                }
            };
            return format!("{head}  {difference}\n");
        }
    }
}
