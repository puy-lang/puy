//! `puy i18n check` (`docs/spec/i18n.md` 5): the errors and warnings of the translations, a
//! summary per language, and exit code 1 when there are errors.

use std::collections::HashSet;
use std::path::Path;

use puy_core::diagnostics::json::JsonWriter;
use puy_po::{Catalog, Comment, Entry};

use super::{
    Res, Stop, TEMPLATE, extract, fail, format, is_header, join, read_catalog, translation_files,
};
use crate::args::{Format, I18nArgs, Options};

/// The flag that turns the format check off for an entry (gettext's convention).
const NO_FORMAT_FLAG: &str = "no-object-pascal-format";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Severity {
    Error,
    Warning,
}

impl Severity {
    fn name(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

struct Problem {
    severity: Severity,
    /// 0 when the problem has no position in the file.
    line: usize,
    column: usize,
    message: String,
}

/// The check of one translation.
struct Report {
    path: String,
    /// The language tag: the file name without its extension.
    language: String,
    translated: usize,
    fuzzy: usize,
    untranslated: usize,
    /// Entries the template does not have (0 without a template).
    obsolete: usize,
    problems: Vec<Problem>,
}

impl Report {
    fn errors(&self) -> usize {
        self.problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .count()
    }

    fn warnings(&self) -> usize {
        self.problems
            .iter()
            .filter(|p| p.severity == Severity::Warning)
            .count()
            + self.fuzzy
            + self.untranslated
            + self.obsolete
    }
}

pub(super) fn run(args: &I18nArgs, opts: &Options) -> u8 {
    let mut warnings: Vec<String> = Vec::new();
    let (reports, error) = match check(args, opts, &mut warnings) {
        Ok(reports) => (reports, None),
        Err(Stop::Reported(code)) => return code,
        Err(Stop::Error(message)) => (Vec::new(), Some(message)),
    };
    let errors: usize =
        reports.iter().map(Report::errors).sum::<usize>() + usize::from(error.is_some());
    let warning_count: usize = reports.iter().map(Report::warnings).sum::<usize>() + warnings.len();
    match opts.format {
        Format::Json => println!(
            "{}",
            json(&reports, &warnings, error.as_deref(), errors, warning_count)
        ),
        Format::Text => {
            let mut text = String::new();
            for w in &warnings {
                text.push_str(&format!("warning: {w}\n"));
            }
            if let Some(e) = &error {
                text.push_str(&format!("error: {e}\n"));
                eprint!("{text}");
                return 1;
            }
            for r in &reports {
                for p in &r.problems {
                    if p.line == 0 {
                        text.push_str(&format!(
                            "{}: {}: {}\n",
                            r.path,
                            p.severity.name(),
                            p.message
                        ));
                    } else {
                        text.push_str(&format!(
                            "{}:{}:{}: {}: {}\n",
                            r.path,
                            p.line,
                            p.column,
                            p.severity.name(),
                            p.message
                        ));
                    }
                }
                text.push_str(&format!(
                    "{}: {} translated, {} fuzzy, {} untranslated, {} obsolete\n",
                    r.language, r.translated, r.fuzzy, r.untranslated, r.obsolete
                ));
            }
            text.push_str(&format!(
                "checked {}: {}, {}\n",
                count(reports.len(), "translation"),
                count(errors, "error"),
                count(warning_count, "warning")
            ));
            eprint!("{text}");
        }
    }
    if errors > 0 { 1 } else { 0 }
}

/// Checks each translation of the directory against the template: the one extracted from the
/// programs given, or else the one in the directory (if any).
fn check(args: &I18nArgs, opts: &Options, warnings: &mut Vec<String>) -> Res<Vec<Report>> {
    let template_path = join(&args.dir, TEMPLATE);
    let template = if !args.operands.is_empty() {
        Some(extract(&args.operands, opts, warnings)?)
    } else if Path::new(&template_path).is_file() {
        Some(read_catalog(&template_path)?)
    } else {
        None
    };
    if !Path::new(&args.dir).is_dir() {
        return fail(&format!(
            "cannot read directory `{}`: directory not found",
            args.dir
        ));
    }
    let files = translation_files(&args.dir)?;
    Ok(files
        .iter()
        .map(|path| check_file(path, template.as_ref()))
        .collect())
}

/// The errors of the translation `path` as `puy i18n check` reports them without a template
/// (`puy publish` refuses a translation with errors; `docs/spec/packages.md` 10.4): its line and
/// column (0 without a position) and the message.
pub(crate) fn translation_errors(path: &str) -> Vec<(usize, usize, String)> {
    translation_problems(path)
        .1
        .into_iter()
        .filter(|p| p.error)
        .map(|p| (p.line, p.column, p.message))
        .collect()
}

/// An error or a warning of `puy i18n check` in a translation, checked without a template.
pub(crate) struct TranslationProblem {
    pub error: bool,
    /// 0 when the problem has no position in the file.
    pub line: usize,
    /// In Unicode scalar values from 1, as the diagnostics count them.
    pub column: usize,
    pub message: String,
}

/// The errors and warnings of the translation `path` as `puy i18n check` reports them without a
/// template (`puy check` gives them as W0045; `docs/spec/packages.md` 10.4), in the order
/// `puy i18n check` gives them, with the bytes read (empty when the file cannot be read), which
/// the positions are in. The counts of the summary (fuzzy, untranslated) are not problems.
pub(crate) fn translation_problems(path: &str) -> (Vec<u8>, Vec<TranslationProblem>) {
    let read = std::fs::read(path);
    let bytes = read.as_ref().map(Vec::clone).unwrap_or_default();
    let problems = check_read(path, read, None)
        .problems
        .into_iter()
        .map(|p| TranslationProblem {
            error: p.severity == Severity::Error,
            line: p.line,
            column: p.column,
            message: p.message,
        })
        .collect();
    (bytes, problems)
}

/// `1 error`, `2 errors`.
fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

fn json(
    reports: &[Report],
    messages: &[String],
    error: Option<&str>,
    errors: usize,
    warnings: usize,
) -> String {
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.i18n-check/1");
    w.field_array("warnings");
    for m in messages {
        w.string(m);
    }
    w.end_array().end_field();
    w.field_opt_string("error", error);
    w.field_array("translations");
    for r in reports {
        w.begin_object();
        w.field_string("file", &r.path);
        w.field_string("language", &r.language);
        w.field_number("translated", r.translated);
        w.field_number("fuzzy", r.fuzzy);
        w.field_number("untranslated", r.untranslated);
        w.field_number("obsolete", r.obsolete);
        w.field_array("problems");
        for p in &r.problems {
            w.begin_object();
            w.field_string("severity", p.severity.name());
            if p.line == 0 {
                w.field_null("line");
                w.field_null("column");
            } else {
                w.field_number("line", p.line);
                w.field_number("column", p.column);
            }
            w.field_string("message", &p.message);
            w.end_object();
        }
        w.end_array().end_field();
        w.end_object();
    }
    w.end_array().end_field();
    w.field_object("summary");
    w.field_number("errors", errors);
    w.field_number("warnings", warnings);
    w.end_object().end_field();
    w.end_object();
    w.finish()
}

fn check_file(path: &str, template: Option<&Catalog>) -> Report {
    check_read(path, std::fs::read(path), template)
}

/// The check of the translation `path`, whose bytes are `read`.
fn check_read(path: &str, read: std::io::Result<Vec<u8>>, template: Option<&Catalog>) -> Report {
    let language = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut report = Report {
        path: path.to_string(),
        language,
        translated: 0,
        fuzzy: 0,
        untranslated: 0,
        obsolete: 0,
        problems: Vec::new(),
    };
    let error = |line, column, message: String| Problem {
        severity: Severity::Error,
        line,
        column,
        message,
    };
    let text = match read {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                report
                    .problems
                    .push(error(0, 0, "the file is not valid UTF-8".to_string()));
                return report;
            }
        },
        Err(e) => {
            report.problems.push(error(
                0,
                0,
                format!("cannot read the file: {}", super::io_text(&e)),
            ));
            return report;
        }
    };
    let catalog = match Catalog::parse(&text) {
        Ok(catalog) => catalog,
        Err(e) => {
            report
                .problems
                .push(error(e.line, e.column, e.kind.message().to_string()));
            return report;
        }
    };
    let header = catalog.header();
    if header.uses_default_plural_forms() {
        let line = catalog
            .entries()
            .iter()
            .find(|e| is_header(e))
            .map_or(0, |e| e.line);
        report.problems.push(Problem {
            severity: Severity::Warning,
            line,
            column: if line == 0 { 0 } else { 1 },
            message: format!(
                "no `Plural-Forms` header; using `nplurals={}; plural={};`",
                header.nplurals(),
                header.plural_expression()
            ),
        });
    }
    let nplurals = header.nplurals();
    let mut keys: HashSet<(Option<&str>, &str)> = HashSet::new();
    for entry in catalog.entries().iter().filter(|e| !is_header(e)) {
        keys.insert((entry.context.as_deref(), &entry.msgid));
        if let Some(t) = template
            && t.entries()
                .iter()
                .all(|e| e.context != entry.context || e.msgid != entry.msgid)
        {
            report.obsolete += 1;
        }
        let forms_ok = check_forms(entry, nplurals, &mut report.problems);
        if entry.is_fuzzy() {
            report.fuzzy += 1;
            continue;
        }
        let complete = entry
            .translations
            .iter()
            .all(|f| f.as_deref().is_some_and(|f| !f.is_empty()));
        if forms_ok && complete {
            report.translated += 1;
        } else {
            report.untranslated += 1;
        }
        check_format(entry, &mut report.problems);
    }
    // The template's entries the translation does not have yet
    if let Some(t) = template {
        report.untranslated += t
            .entries()
            .iter()
            .filter(|e| !is_header(e))
            .filter(|e| !keys.contains(&(e.context.as_deref(), e.msgid.as_str())))
            .count();
    }
    report
}

/// The number of forms of a plural entry is `nplurals`, with none missing.
fn check_forms(entry: &Entry, nplurals: usize, problems: &mut Vec<Problem>) -> bool {
    if entry.msgid_plural.is_none() {
        return true;
    }
    let written = entry.translations.iter().filter(|f| f.is_some()).count();
    if written == nplurals && entry.translations.len() == nplurals {
        return true;
    }
    problems.push(Problem {
        severity: Severity::Error,
        line: entry.line,
        column: 1,
        message: format!(
            "expected {} (`nplurals={nplurals}`), found {}",
            forms_text(nplurals),
            forms_list(entry)
        ),
    });
    false
}

fn forms_text(n: usize) -> String {
    let list: Vec<String> = (0..n).map(|i| format!("`msgstr[{i}]`")).collect();
    list.join(", ")
}

fn forms_list(entry: &Entry) -> String {
    let list: Vec<String> = entry
        .translations
        .iter()
        .enumerate()
        .filter(|(_, f)| f.is_some())
        .map(|(i, _)| format!("`msgstr[{i}]`"))
        .collect();
    if list.is_empty() {
        "none".to_string()
    } else {
        list.join(", ")
    }
}

/// The translations read the same `Format` arguments as the original (`docs/spec/i18n.md` 5.2):
/// the message ID, or for a plural entry its plural text. An empty translation is not checked.
fn check_format(entry: &Entry, problems: &mut Vec<Problem>) {
    let off = entry
        .comments
        .iter()
        .any(|c| matches!(c, Comment::Flags(f) if f.iter().any(|f| f == NO_FORMAT_FLAG)));
    if off {
        return;
    }
    let original = entry.msgid_plural.as_deref().unwrap_or(&entry.msgid);
    let Some(wanted) = format::arguments(original) else {
        return;
    };
    for (i, form) in entry.translations.iter().enumerate() {
        let Some(form) = form.as_deref().filter(|f| !f.is_empty()) else {
            continue;
        };
        let found = format::arguments(form);
        if found.as_ref() == Some(&wanted) {
            continue;
        }
        let what = if entry.msgid_plural.is_some() {
            format!("`msgstr[{i}]`")
        } else {
            "the translation".to_string()
        };
        // A text with `%` that is not a valid format string fails `Format`
        if found.is_none() && form.contains('%') && !only_escaped_percents(form) {
            problems.push(Problem {
                severity: Severity::Error,
                line: entry.line,
                column: 1,
                message: format!("{what} is not a valid `Format` string"),
            });
            continue;
        }
        let found = found.unwrap_or_default();
        // A form may leave arguments out (`%d` of "%d files" in "Eine Datei", or in a language
        // with one form): a warning, as the form may serve other numbers too
        let dropped = entry.msgid_plural.is_some() && found.iter().all(|a| wanted.contains(a));
        problems.push(Problem {
            severity: if dropped {
                Severity::Warning
            } else {
                Severity::Error
            },
            line: entry.line,
            column: 1,
            message: format!(
                "{what} reads the `Format` arguments {}, but the original reads {}",
                arguments_text(&found),
                arguments_text(&wanted)
            ),
        });
    }
}

/// Whether every `%` of `text` is part of `%%`.
fn only_escaped_percents(text: &str) -> bool {
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '%' && chars.next() != Some('%') {
            return false;
        }
    }
    true
}

/// `0:s, 1:d`, or `none`.
fn arguments_text(args: &[(usize, char)]) -> String {
    if args.is_empty() {
        return "none".to_string();
    }
    let list: Vec<String> = args.iter().map(|(i, k)| format!("`{i}:{k}`")).collect();
    list.join(", ")
}
