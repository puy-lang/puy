//! `puy i18n` (`docs/spec/i18n.md`): extracts the texts to translate (`resourcestring`s and the
//! calls of `TrN`) from the analysis of programs into a gettext template, merges the template
//! into the translations, makes a translation from the template, and checks the translations.

pub(crate) mod check;
mod format;
mod merge;
mod plurals;

use std::collections::HashMap;
use std::path::Path;

use puy_core::diagnostics::json::JsonWriter;
use puy_core::driver::compile;
use puy_core::sema::hir::TranslatableText;
use puy_po::{Catalog, Comment, Entry};

use crate::args::{Format, I18nArgs, I18nCommand, Options};
use crate::{Source, compile_options, output, read_source};

/// The flag of an entry whose original text has `Format` specifiers (`docs/spec/i18n.md` 2.3).
const FORMAT_FLAG: &str = "object-pascal-format";

/// The name of the template in the translations' directory.
const TEMPLATE: &str = "messages.pot";

/// Why a command stopped.
enum Stop {
    /// A problem reported as `error: …` (exit code 1).
    Error(String),
    /// Already reported (the diagnostics of a compilation, F0002), with this exit code.
    Reported(u8),
}

type Res<T> = Result<T, Stop>;

fn fail<T>(message: &str) -> Res<T> {
    Err(Stop::Error(message.to_string()))
}

/// A file a command wrote (or would have written, when its text did not change).
struct Written {
    file: String,
    messages: usize,
    /// `update`: the new, fuzzy and obsolete entries.
    changes: Option<(usize, usize, usize)>,
    /// `init`: the language.
    created: bool,
}

/// What a command did, for its report (`docs/spec/i18n.md` 6).
#[derive(Default)]
struct Outcome {
    files: Vec<Written>,
    warnings: Vec<String>,
}

pub fn run(args: &I18nArgs, opts: &Options) -> u8 {
    if args.command == I18nCommand::Check {
        return check::run(args, opts);
    }
    let mut outcome = Outcome::default();
    let result = match args.command {
        I18nCommand::Extract => extract_command(args, opts, &mut outcome),
        I18nCommand::Update => update_command(args, opts, &mut outcome),
        I18nCommand::Init => init_command(args, &mut outcome),
        I18nCommand::Check => unreachable!("handled above"),
    };
    let error = match &result {
        Err(Stop::Reported(code)) => return *code,
        Err(Stop::Error(message)) => Some(message.as_str()),
        Ok(()) => None,
    };
    match opts.format {
        Format::Json => println!("{}", outcome_json(args.command, &outcome, error)),
        Format::Text => {
            let mut text = String::new();
            for w in &outcome.warnings {
                text.push_str(&format!("warning: {w}\n"));
            }
            for f in &outcome.files {
                let line = match (f.changes, f.created) {
                    (Some((new, fuzzy, obsolete)), _) => format!(
                        "updated `{}`: {new} new, {fuzzy} fuzzy, {obsolete} obsolete",
                        f.file
                    ),
                    (None, true) => format!("created `{}` with {}", f.file, messages(f.messages)),
                    (None, false) => format!("extracted {} to `{}`", messages(f.messages), f.file),
                };
                text.push_str(&line);
                text.push('\n');
            }
            if let Some(e) = error {
                text.push_str(&format!("error: {e}\n"));
            }
            eprint!("{text}");
        }
    }
    if error.is_some() { 1 } else { 0 }
}

fn command_name(command: I18nCommand) -> &'static str {
    match command {
        I18nCommand::Extract => "extract",
        I18nCommand::Update => "update",
        I18nCommand::Init => "init",
        I18nCommand::Check => "check",
    }
}

/// The report of `extract`, `update` and `init` with `--format json` (`puy.i18n/1`).
fn outcome_json(command: I18nCommand, outcome: &Outcome, error: Option<&str>) -> String {
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.i18n/1");
    w.field_string("command", command_name(command));
    w.field_array("files");
    for f in &outcome.files {
        w.begin_object();
        w.field_string("file", &f.file);
        w.field_number("messages", f.messages);
        if let Some((new, fuzzy, obsolete)) = f.changes {
            w.field_number("new", new);
            w.field_number("fuzzy", fuzzy);
            w.field_number("obsolete", obsolete);
        }
        w.end_object();
    }
    w.end_array().end_field();
    w.field_array("warnings");
    for m in &outcome.warnings {
        w.string(m);
    }
    w.end_array().end_field();
    w.field_opt_string("error", error);
    w.end_object();
    w.finish()
}

fn extract_command(args: &I18nArgs, opts: &Options, outcome: &mut Outcome) -> Res<()> {
    let template = extract(&args.operands, opts, &mut outcome.warnings)?;
    write_catalog(&args.output, &template)?;
    outcome.files.push(Written {
        file: args.output.clone(),
        messages: message_count(&template),
        changes: None,
        created: false,
    });
    Ok(())
}

fn update_command(args: &I18nArgs, opts: &Options, outcome: &mut Outcome) -> Res<()> {
    let template = extract(&args.operands, opts, &mut outcome.warnings)?;
    // Read every translation before writing anything: a translation that cannot be read stops
    // the command with nothing written
    let files = translation_files(&args.dir)?;
    let mut merged = Vec::new();
    for path in &files {
        let catalog = read_catalog(path)?;
        let m = merge::merge(&template, &catalog);
        let changes = (m.new, m.fuzzy, m.obsolete_count);
        match Catalog::from_entries(m.entries, m.obsolete) {
            Ok(catalog) => merged.push((catalog, changes)),
            Err(e) => return fail(&format!("cannot update `{path}`: {e}")),
        }
    }
    let template_path = join(&args.dir, TEMPLATE);
    write_catalog(&template_path, &template)?;
    outcome.files.push(Written {
        file: template_path,
        messages: message_count(&template),
        changes: None,
        created: false,
    });
    for (path, (catalog, changes)) in files.iter().zip(merged) {
        write_catalog(path, &catalog)?;
        outcome.files.push(Written {
            file: path.clone(),
            messages: message_count(&catalog),
            changes: Some(changes),
            created: false,
        });
    }
    Ok(())
}

fn init_command(args: &I18nArgs, outcome: &mut Outcome) -> Res<()> {
    let tag = &args.operands[0];
    let template_path = join(&args.dir, TEMPLATE);
    let path = join(&args.dir, &format!("{tag}.po"));
    if Path::new(&path).exists() {
        return fail(&format!("`{path}` already exists"));
    }
    let template = read_catalog(&template_path)?;
    let rule = match plurals::rule(tag) {
        Some(rule) => rule,
        None => {
            outcome.warnings.push(format!(
                "no plural rule is known for `{tag}`; using `{}`",
                plurals::ENGLISH
            ));
            plurals::ENGLISH
        }
    };
    let header = Entry::new(
        None,
        String::new(),
        None,
        vec![Some(format!(
            "Content-Type: text/plain; charset=UTF-8\nLanguage: {tag}\nPlural-Forms: {rule}\n"
        ))],
        Vec::new(),
    );
    let mut entries = vec![header];
    entries.extend(template.entries().iter().filter(|e| !is_header(e)).cloned());
    let draft = match Catalog::from_entries(entries, Vec::new()) {
        Ok(catalog) => catalog,
        Err(e) => return fail(&format!("cannot make `{path}`: {e}")),
    };
    // The forms of the plural entries follow the header's rule
    let nplurals = draft.header().nplurals();
    let entries: Vec<Entry> = draft
        .entries()
        .iter()
        .map(|e| {
            if is_header(e) {
                e.clone()
            } else {
                untranslated(e, nplurals)
            }
        })
        .collect();
    let catalog = match Catalog::from_entries(entries, Vec::new()) {
        Ok(catalog) => catalog,
        Err(e) => return fail(&format!("cannot make `{path}`: {e}")),
    };
    write_catalog(&path, &catalog)?;
    outcome.files.push(Written {
        file: path,
        messages: message_count(&catalog),
        changes: None,
        created: true,
    });
    Ok(())
}

/// The number of entries of `catalog`, without its header (a translation may have none).
fn message_count(catalog: &Catalog) -> usize {
    catalog.entries().iter().filter(|e| !is_header(e)).count()
}

/// `1 message`, `2 messages`.
fn messages(n: usize) -> String {
    if n == 1 {
        "1 message".to_string()
    } else {
        format!("{n} messages")
    }
}

/// The entry of a template with empty translations: one form, or `nplurals` for a plural entry.
fn untranslated(entry: &Entry, nplurals: usize) -> Entry {
    let forms = if entry.msgid_plural.is_some() {
        nplurals
    } else {
        1
    };
    Entry::new(
        entry.context.clone(),
        entry.msgid.clone(),
        entry.msgid_plural.clone(),
        vec![Some(String::new()); forms],
        entry.comments.clone(),
    )
}

fn is_header(entry: &Entry) -> bool {
    entry.context.is_none() && entry.msgid.is_empty()
}

/// `dir/name`, with `/` between them whatever the OS (the paths are shown as written).
fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir.ends_with('/') || dir.ends_with('\\') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// The translations of `dir`: its files with the extension `.po` (in any case), by name, as
/// `TTranslations.LoadDirectory` registers them.
fn translation_files(dir: &str) -> Res<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        // Nothing to merge into yet
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return fail(&format!("cannot read directory `{dir}`: {}", io_text(&e))),
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            Path::new(n)
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("po"))
        })
        .collect();
    names.sort();
    Ok(names.into_iter().map(|n| join(dir, &n)).collect())
}

fn io_text(e: &std::io::Error) -> String {
    puy_host::HostError::from_io(e).fixed_text().to_string()
}

/// Reads and parses a PO file. A failure is reported as `error: …` (exit code 1).
fn read_catalog(path: &str) -> Res<Catalog> {
    let text = read_text(path)?;
    Catalog::parse(&text).or_else(|e| fail(&format!("{path}:{e}")))
}

fn read_text(path: &str) -> Res<String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => return fail(&format!("cannot read `{path}`: {}", io_text(&e))),
    };
    String::from_utf8(bytes).or_else(|_| fail(&format!("`{path}` is not valid UTF-8")))
}

/// Writes a catalog, making its directory; a file whose text would not change is not written
/// (its modification time stays).
fn write_catalog(path: &str, catalog: &Catalog) -> Res<()> {
    let text = catalog.to_po();
    if std::fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    if let Some(dir) = Path::new(path)
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        return fail(&format!("cannot write `{path}`: {}", io_text(&e)));
    }
    std::fs::write(path, text).or_else(|e| fail(&format!("cannot write `{path}`: {}", io_text(&e))))
}

/// A text found by the analysis, with the place and comments of its source.
struct Found {
    text: TranslatableText,
    /// `path:line`.
    reference: String,
    comments: Vec<String>,
    /// For the order: the path and the byte offset.
    path: String,
    offset: u32,
}

/// Compiles the programs and makes the template of their texts (`docs/spec/i18n.md` 2): the
/// header, then an entry per text in the order of the units' names and of the source.
fn extract(programs: &[String], opts: &Options, warnings: &mut Vec<String>) -> Res<Catalog> {
    let mut found: Vec<Found> = Vec::new();
    for program in programs {
        let source = Source::File(program.clone());
        let (path, bytes, script_name) =
            read_source(&source, opts, false).map_err(Stop::Reported)?;
        let (co, mut provider) = match compile_options(&path, &bytes, script_name, opts) {
            Ok(x) => x,
            Err(u) => return Err(Stop::Reported(u.emit(&path, &bytes, opts, false))),
        };
        let out = compile(&path, bytes, &mut provider, &co);
        let has_errors = out.diagnostics.iter().any(|d| d.is_error());
        if !out.diagnostics.is_empty() {
            output::emit_diagnostics(&out.diagnostics, &out.sources, opts, false, None);
        }
        let Some(hir) = out.stages.hir.as_ref().filter(|_| !has_errors) else {
            return Err(Stop::Reported(1));
        };
        for t in &hir.texts {
            let f = out.sources.get(t.span.file);
            let at = f.line_col(t.span.range.start());
            let line_start = f.line_start(at.line - 1);
            found.push(Found {
                reference: format!("{}:{}", f.path, at.line),
                comments: leading_comments(&f.bytes[..usize::from(line_start)]),
                path: f.path.clone(),
                offset: u32::from(t.span.range.start()),
                text: t.clone(),
            });
        }
    }
    found.sort_by(|a, b| {
        (a.text.unit.to_ascii_lowercase(), &a.path, a.offset).cmp(&(
            b.text.unit.to_ascii_lowercase(),
            &b.path,
            b.offset,
        ))
    });
    found.dedup_by(|a, b| a.path == b.path && a.offset == b.offset);
    let mut entries: Vec<Entry> = vec![Entry::new(
        None,
        String::new(),
        None,
        vec![Some(
            "Content-Type: text/plain; charset=UTF-8\n".to_string(),
        )],
        Vec::new(),
    )];
    let mut keys: HashMap<(Option<String>, String), usize> = HashMap::new();
    for f in found {
        let t = &f.text;
        // An empty text is not looked up (the empty message ID is the header)
        if t.msgid.is_empty() {
            continue;
        }
        let key = (t.context.clone(), t.msgid.clone());
        if let Some(&k) = keys.get(&key) {
            let entry: &mut Entry = &mut entries[k];
            if entry.msgid_plural != t.plural {
                warnings.push(format!(
                    "{}: `{}` is already extracted with another plural text; this one is left out",
                    f.reference, t.msgid
                ));
                continue;
            }
            for c in f.comments {
                let c = Comment::Extracted(c);
                if !entry.comments.contains(&c) {
                    // Before the references
                    let at = entry
                        .comments
                        .iter()
                        .position(|c| !matches!(c, Comment::Extracted(_)))
                        .unwrap_or(entry.comments.len());
                    entry.comments.insert(at, c);
                }
            }
            let reference = Comment::Reference(f.reference);
            if !entry.comments.contains(&reference) {
                let at = entry
                    .comments
                    .iter()
                    .position(|c| matches!(c, Comment::Flags(_)))
                    .unwrap_or(entry.comments.len());
                entry.comments.insert(at, reference);
            }
            continue;
        }
        let mut comments: Vec<Comment> = f.comments.into_iter().map(Comment::Extracted).collect();
        comments.push(Comment::Reference(f.reference));
        let is_format = format::arguments(&t.msgid).is_some()
            || t.plural
                .as_deref()
                .is_some_and(|p| format::arguments(p).is_some());
        if is_format {
            comments.push(Comment::Flags(vec![FORMAT_FLAG.to_string()]));
        }
        let forms = if t.plural.is_some() { 2 } else { 1 };
        keys.insert(key, entries.len());
        entries.push(Entry::new(
            t.context.clone(),
            t.msgid.clone(),
            t.plural.clone(),
            vec![Some(String::new()); forms],
            comments,
        ));
    }
    Catalog::from_entries(entries, Vec::new())
        .or_else(|e| fail(&format!("cannot make the template: {e}")))
}

/// The comments on the lines just before a declaration or a call (`src` is the source up to the
/// start of its line; `docs/spec/i18n.md` 2.2): the comments that fill whole lines, up to an
/// empty line or a line with code. A directive (`{$…}`) and inline metadata (`(*! puy`) end
/// them. Each line of a comment is one entry, without its markers and the spaces around.
fn leading_comments(src: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(src);
    let mut lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::new();
    while let Some(line) = lines.pop() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("//") {
            out.push(rest.trim_start_matches('/').trim().to_string());
            continue;
        }
        let block = if t.ends_with('}') {
            Some(("{", "}"))
        } else if t.ends_with("*)") {
            Some(("(*", "*)"))
        } else {
            None
        };
        let Some((open, close)) = block else { break };
        // The lines of the block comment, from its last line back to the one it starts on
        let mut body = vec![t];
        // The line without its closing marker: `(*)` closes a comment begun on a line above
        let before = &t[..t.len() - close.len()];
        if !before.starts_with(open) {
            // Code before a comment on the same line (`x := 1; { tail }`)
            if before.contains(open) {
                break;
            }
            loop {
                let Some(l) = lines.pop().map(str::trim) else {
                    return finish_comments(out);
                };
                body.push(l);
                if l.starts_with(open) {
                    break;
                }
                if l.contains(open) {
                    return finish_comments(out);
                }
            }
        }
        let first = body.last().copied().unwrap_or_default();
        if first.starts_with("{$") || first.starts_with("(*$") || first.starts_with("(*!") {
            break;
        }
        // A comment on one line that does not end there (`{ a } x := 1; { b }`) is code
        let joined = body.iter().rev().copied().collect::<Vec<_>>().join("\n");
        let inner = &joined[open.len()..joined.len() - close.len()];
        if inner.contains(close) {
            break;
        }
        for l in inner.lines().rev() {
            out.push(l.trim().trim_start_matches('*').trim().to_string());
        }
    }
    finish_comments(out)
}

/// The comment lines in source order, without empty lines at the ends.
fn finish_comments(mut lines: Vec<String>) -> Vec<String> {
    lines.reverse();
    while lines.first().is_some_and(String::is_empty) {
        lines.remove(0);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::leading_comments;

    // The comments that fill the lines just above are taken in order, stopping at an empty line,
    // at code and at a directive.
    #[test]
    fn leading_comments_stop_at_code_and_empty_lines() {
        for (src, expected) in [
            ("x := 1;\n// one\n  //  two\n", vec!["one", "two"]),
            ("// far\n\n// near\n", vec!["near"]),
            ("{ a\n  b }\n", vec!["a", "b"]),
            ("(* c *)\n/// d\n", vec!["c", "d"]),
            ("{$IFDEF X}\n", vec![]),
            ("x := 1; { tail }\n", vec![]),
            ("{ a } x := 1; { b }\n", vec![]),
            ("(* a\n(*)\n", vec!["a", "("]),
        ] {
            assert_eq!(leading_comments(src.as_bytes()), expected, "{src:?}");
        }
    }
}
