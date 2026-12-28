//! Diagnostic output (text is colored, JSON is passed through; `docs/spec/diagnostics.md`
//! chapter 10).

use crate::args::{Color, Format, Options};
use puy_core::diagnostics::{Diagnostic, json, render};
use puy_core::fix::FixResult;
use puy_core::source::SourceMap;

/// How `opts` asks for the diagnostics and the reports of the end to be written.
pub fn reporter(opts: &Options) -> crate::runtime::launch::Reporter {
    crate::runtime::launch::Reporter {
        json: opts.format == Format::Json,
        color: match opts.color {
            Color::Auto => crate::runtime::launch::ColorChoice::Auto,
            Color::Always => crate::runtime::launch::ColorChoice::Always,
            Color::Never => crate::runtime::launch::ColorChoice::Never,
        },
    }
}

/// Writes a long text to the standard output. A reader that stops early (`| head`) is no error.
pub fn write_stdout(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

/// Emits compile diagnostics. `to_stdout` is for `puy check` JSON (stdout). `fix_files` are the
/// files `puy fix` would rewrite (`CompileOutput::files`), when a file was given: the `puy fix`
/// hint counts the fixes in them.
pub fn emit_diagnostics(
    diags: &[Diagnostic],
    sources: &SourceMap,
    opts: &Options,
    to_stdout: bool,
    fix_files: Option<&[puy_core::source::FileId]>,
) {
    match opts.format {
        Format::Json => {
            let line = json::diagnostics_json(diags, sources);
            if to_stdout {
                println!("{line}");
            } else {
                crate::runtime::launch::Reporter::write_json_line(line);
            }
        }
        Format::Text => {
            let mut text = render::render_all(diags, sources);
            if let Some(files) = fix_files {
                let n = puy_core::fix::applicable_fix_count(diags, files);
                if n > 0 {
                    text.push_str(&format!(
                        "help: {n} fix{} can be applied with `puy fix`\n",
                        if n == 1 { "" } else { "es" }
                    ));
                }
            }
            text.push_str(&explain_hint(diags));
            if text.is_empty() {
                return;
            }
            reporter(opts).write_text(text);
        }
    }
}

/// Emits a diagnostic without a location (F0002, etc.) on one line.
pub fn emit_standalone(d: &Diagnostic, opts: &Options, to_stdout: bool) {
    reporter(opts).standalone(d, to_stdout);
}

/// Emits a diagnostic without a location to the standard error with its notes under it in the
/// text too, as `  = note: …` lines (as the errors of the cache without a directory), for the
/// diagnostics whose notes say what to install or set: the E2515 of the custom runtime
/// (`docs/spec/build.md` 6.7) and W0044 (2.5). As [`emit_standalone`] in JSON.
pub fn emit_standalone_with_notes(d: &Diagnostic, opts: &Options) {
    if opts.format == Format::Json || d.notes.is_empty() {
        emit_standalone(d, opts, false);
        return;
    }
    let mut text = render::headline(d);
    for note in &d.notes {
        text.push_str(&format!(
            "\n  = note: {}",
            note.replace('\n', "\n          ")
        ));
    }
    emit_text(&format!("{text}\n"), opts);
}

/// Fatal error (exit code 101).
pub fn emit_fatal(code: &str, message: &str, opts: &Options) {
    reporter(opts).fatal(code, message);
}

/// Writes text of rendered diagnostics and lines of the CLI to stderr, colored as
/// [`emit_diagnostics`] colors them (`puy fmt`; `docs/spec/fmt.md` 6.1).
pub fn emit_text(text: &str, opts: &Options) {
    reporter(opts).write_text(text.to_string());
}

/// The `puy explain` hint line (`diagnostics.md` 10.4): codes of emitted diagnostics that have an
/// explanation, in location order without duplicates. Empty if no code has an explanation.
pub fn explain_hint(diags: &[Diagnostic]) -> String {
    let mut codes: Vec<String> = Vec::new();
    for d in diags {
        if let Some(c) = d.code
            && puy_core::diagnostics::explain::has(c)
        {
            let s = c.to_string();
            if !codes.contains(&s) {
                codes.push(s);
            }
        }
    }
    match codes.len() {
        0 => String::new(),
        1 => format!(
            "help: for more information about {0}, try `puy explain {0}`\n",
            codes[0]
        ),
        n => {
            let head = codes[..n - 1].join(", ");
            format!(
                "help: for more information about {head} or {}, try `puy explain <code>`\n",
                codes[n - 1]
            )
        }
    }
}

/// Output of `puy fix` (10.7). `written` are the files written, in order. With `failure` (F0002
/// for a file that could not be written), it stands in for the remaining diagnostics, which point
/// into sources not all written (`docs/spec/units.md` 8.3).
pub fn emit_fix_result(
    r: &FixResult,
    written: &[String],
    failure: Option<&Diagnostic>,
    opts: &Options,
) {
    let no_sources = SourceMap::new();
    let (diags, diag_sources) = match failure {
        Some(d) => (std::slice::from_ref(d), &no_sources),
        None => (r.diagnostics.as_slice(), &r.sources),
    };
    let applied = r.applied.iter().filter(|a| written.contains(&a.file));
    match opts.format {
        Format::Json => {
            let mut w = json::JsonWriter::new();
            w.begin_object();
            w.field_string("schema", "puy.fix/1");
            w.field_array("applied");
            for a in applied {
                let mut sources = SourceMap::new();
                sources.add(puy_core::source::SourceFile::new(
                    a.file.as_str(),
                    a.source_before.clone(),
                ));
                // The edits' file ids are those of the round's compilation; their positions are
                // looked up in `source_before`, the only file here
                let edits: Vec<_> = a
                    .edits
                    .iter()
                    .map(|e| {
                        let mut e = e.clone();
                        e.file = puy_core::source::FileId(0);
                        e
                    })
                    .collect();
                w.begin_object();
                w.field_string("code", &a.code);
                w.field_string("file", &a.file);
                w.field_number("round", a.round);
                w.field_string("title", &a.title);
                w.field_array("edits");
                for e in &edits {
                    json::write_edit(&mut w, &sources, e);
                }
                w.end_array().end_field();
                w.end_object();
            }
            w.end_array().end_field();
            w.field_array("skipped");
            for s in &r.skipped {
                w.begin_object();
                w.field_string("code", &s.code);
                w.field_string("file", &s.file);
                w.field_number("line", s.line);
                w.field_number("column", s.column);
                w.field_string("title", &s.title);
                w.field_string("reason", "included-file");
                w.field_array("edits");
                for e in &s.edits {
                    json::write_edit(&mut w, &r.sources, e);
                }
                w.end_array().end_field();
                w.end_object();
            }
            w.end_array().end_field();
            w.field_number("rounds", r.rounds);
            w.field_bool("converged", r.converged);
            w.key("diagnostics")
                .raw(&json::diagnostics_json(diags, diag_sources))
                .end_field();
            w.end_object();
            println!("{}", w.finish());
        }
        Format::Text => {
            let mut text = match failure {
                // Like F0002 for a file that cannot be read (10.5): one line, no summary
                Some(d) => format!("{}\n", render::render_diagnostic(d, &no_sources)),
                None => render::render_all(diags, diag_sources),
            };
            for path in written {
                let n = r.applied.iter().filter(|a| &a.file == path).count();
                text.push_str(&format!(
                    "fixed {path} ({n} fix{})\n",
                    if n == 1 { "" } else { "es" }
                ));
            }
            if written.is_empty() && failure.is_none() {
                text.push_str("nothing to fix\n");
            }
            if !r.skipped.is_empty() {
                let n = r.skipped.len();
                let note = if n == 1 {
                    "note: 1 safe fix is in an included file and was not applied:\n".to_string()
                } else {
                    format!("note: {n} safe fixes are in included files and were not applied:\n")
                };
                text.push_str(&note);
                for s in &r.skipped {
                    text.push_str(&format!(
                        "  {}:{}:{}: {}\n",
                        s.file, s.line, s.column, s.title
                    ));
                }
            }
            if !r.converged {
                text.push_str("note: stopped after 10 rounds; run `puy fix` again to continue\n");
            }
            text.push_str(&explain_hint(diags));
            reporter(opts).write_text(text);
        }
    }
}
