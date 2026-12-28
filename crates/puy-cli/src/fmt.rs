//! `puy fmt` (`docs/spec/fmt.md` chapter 6): finds the sources, formats each with `puy-fmt`,
//! checks that the formatted text keeps the program (7.1) and writes the files that change, or
//! with `--check` shows what would change.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use crate::args::{FmtArgs, Format, Options};
use crate::{diff, glob, manifest, output, runtime};
use puy_core::diagnostics::json::{JsonWriter, write_diagnostic};
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage, render};
use puy_core::driver::{normalize_path, root_prefix};
use puy_core::source::{SourceFile, SourceMap};
use puy_fmt::{FormatOptions, FormatOutcome};

/// Exit codes (`docs/spec/fmt.md` 6.5), from the least to the most severe.
const FAILED: u8 = 1;
const USAGE: u8 = 2;
const FATAL: u8 = 101;

pub fn fmt(args: &FmtArgs, opts: &Options) -> u8 {
    if args.paths.iter().any(|p| p == "-") {
        return stdin(args, opts);
    }
    let targets = match collect(&args.paths, opts) {
        Ok(t) => t,
        Err(code) => return code,
    };
    let mut packages = Packages::default();
    for t in &targets {
        packages.of(&t.path);
    }
    if let Some(code) = packages.stop(args.check, opts) {
        return code;
    }
    let mut report = Report::new(args.check);
    for t in &targets {
        if packages.excluded(&t.path) {
            if t.explicit {
                report
                    .files
                    .push(FileReport::new(&t.path, Status::Excluded));
            }
            continue;
        }
        let bytes = match runtime::read_source_file(&t.path) {
            Ok(b) => b,
            Err(e) => {
                report.failure(&t.path, cannot("read", &t.path, &e), USAGE);
                continue;
            }
        };
        let done = report.format(&t.path, bytes);
        if let Some(text) = done.filter(|_| !args.check)
            && let Err(e) = write_file(&t.path, text.as_bytes())
        {
            let e = puy_host::HostError::from_io(&e);
            report.files.pop();
            report.failure(&t.path, cannot("write", &t.path, &e), USAGE);
        }
    }
    report.emit(opts)
}

/// A file to format, and whether it was named on the command line (rather than found in a
/// folder).
struct Target {
    path: String,
    explicit: bool,
}

/// The files to format (`docs/spec/fmt.md` 6.1): those named, the `.pas` files under the folders
/// named, or without paths those of the package around the working directory. A path that
/// cannot be read (F0002) or a file that is not a source (E2516) ends the command, before
/// anything is written.
fn collect(paths: &[String], opts: &Options) -> Result<Vec<Target>, u8> {
    let mut out = Vec::new();
    if paths.is_empty() {
        let Some(root) = manifest::find_package_root("<eval>") else {
            eprintln!(
                "{}",
                crate::args::usage_text(
                    Some("fmt"),
                    "no package (`puy.toml`) was found; pass the files or folders to format"
                )
            );
            return Err(USAGE);
        };
        let prefix = root_prefix("", root.levels);
        let dir = prefix.trim_end_matches('/');
        walk_into(dir, opts, &mut out)?;
        return Ok(out);
    }
    for p in paths {
        let meta = match std::fs::metadata(p) {
            Ok(m) => m,
            Err(e) => {
                return Err(stop(
                    cannot("read", p, &puy_host::HostError::from_io(&e)),
                    opts,
                ));
            }
        };
        if meta.is_dir() {
            // A root (`/`, `C:\\`) stays as it is: an empty folder is the working directory
            let trimmed = p.trim_end_matches(['/', '\\']);
            let dir = if trimmed.is_empty() || trimmed.ends_with(':') {
                p.as_str()
            } else {
                trimmed
            };
            walk_into(dir, opts, &mut out)?;
            continue;
        }
        if !is_pas(p) {
            // An include file is a part of a source, not formatted alone
            let d = Diagnostic::new(
                Code::E(2516),
                Severity::Error,
                format!("cannot format `{p}`: it is not a Pascal source (`.pas`)"),
                Stage::Driver,
            );
            return Err(stop(d, opts));
        }
        out.push(Target {
            path: p.clone(),
            explicit: true,
        });
    }
    // A file named twice (directly and through its folder) is formatted once
    let mut seen = HashSet::new();
    out.retain(|t| seen.insert(normalize_path(&t.path)));
    // Every file must open, so that one that cannot be read stops the command before any is
    // written (`docs/spec/fmt.md` 6.1)
    for t in &out {
        if let Err(e) = std::fs::File::open(&t.path) {
            return Err(stop(
                cannot("read", &t.path, &puy_host::HostError::from_io(&e)),
                opts,
            ));
        }
    }
    Ok(out)
}

/// Emits a diagnostic that ends the command before anything is formatted: on stdout as JSON
/// (like F0002 of `puy check`; `docs/spec/diagnostics.md` 10.5), else on stderr.
fn stop(d: Diagnostic, opts: &Options) -> u8 {
    output::emit_standalone(&d, opts, true);
    USAGE
}

/// F0002 for a file that cannot be read or written.
fn cannot(verb: &str, path: &str, e: &puy_host::HostError) -> Diagnostic {
    Diagnostic::new(
        Code::F(2),
        Severity::Error,
        format!("cannot {verb} `{path}`: {}", e.fixed_text()),
        Stage::Driver,
    )
}

/// Whether the file `path` is a source `puy fmt` formats: `.pas`, in any case.
fn is_pas(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("pas"))
}

/// Adds the `.pas` files under the folder `dir` (empty for the working directory), in the order
/// of their paths.
fn walk_into(dir: &str, opts: &Options, out: &mut Vec<Target>) -> Result<(), u8> {
    let mut found = Vec::new();
    let base = if dir.is_empty() { "." } else { dir };
    let top = manifest::absolute(Path::new(base));
    walk(Path::new(base), "", &top, &mut found).map_err(|(at, e)| {
        let shown = if at.is_empty() {
            base.to_string()
        } else if dir.is_empty() {
            at
        } else {
            join(dir, &at)
        };
        stop(
            cannot("read", &shown, &puy_host::HostError::from_io(&e)),
            opts,
        )
    })?;
    found.sort();
    out.extend(found.into_iter().map(|rel| Target {
        path: if dir.is_empty() { rel } else { join(dir, &rel) },
        explicit: false,
    }));
    Ok(())
}

/// The path `rel` under the folder `dir`, with one `/` between them.
fn join(dir: &str, rel: &str) -> String {
    if dir.ends_with(['/', '\\']) {
        format!("{dir}{rel}")
    } else {
        format!("{dir}/{rel}")
    }
}

/// The `.pas` files under `base` (`rel` from the folder walked), without following links. The
/// folders whose names start with `.`, the folder `dist` at the root of a package and the folders
/// of other packages (holding a `puy.toml`) are left out (`docs/spec/fmt.md` 6.1), except the
/// members of a workspace whose root is `top` (the folder walked, absolute) or under it
/// (`docs/spec/packages.md` 8.3). The error names the folder (from the one walked) that could not
/// be read.
fn walk(
    base: &Path,
    rel: &str,
    top: &Path,
    out: &mut Vec<String>,
) -> Result<(), (String, std::io::Error)> {
    let package_root = base.join("puy.toml").is_file();
    let entries = std::fs::read_dir(base).map_err(|e| (rel.to_string(), e))?;
    for e in entries {
        let e = e.map_err(|e| (rel.to_string(), e))?;
        let Some(name) = e.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let kind = e.file_type().map_err(|e| (path.clone(), e))?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            let child = e.path();
            let nested = child.join("puy.toml").is_file()
                && !manifest::workspace_root_of(&child).is_some_and(|r| r.starts_with(top));
            if name.starts_with('.') || (package_root && name == "dist") || nested {
                continue;
            }
            walk(&child, &path, top, out)?;
        } else if is_pas(&name) {
            out.push(path);
        }
    }
    Ok(())
}

/// The packages of the files: the patterns of `[fmt]` and the errors of each `puy.toml`.
#[derive(Default)]
struct Packages {
    /// By the path of the root (normalized): the manifest read, `None` when it has errors.
    by_root: HashMap<String, Option<Vec<String>>>,
    /// Each file's root and its path from the root.
    files: HashMap<String, (String, String)>,
    /// The manifests with errors, in the order found.
    failed: Vec<manifest::Loaded>,
}

impl Packages {
    /// Reads the package of the file `path` (once for each package).
    fn of(&mut self, path: &str) {
        let Some(root) = manifest::find_package_root(path) else {
            return;
        };
        let prefix = root_prefix(path, root.levels);
        let key = normalize_path(&prefix);
        let rel = root.file.unwrap_or_default();
        self.files.insert(path.to_string(), (key.clone(), rel));
        if self.by_root.contains_key(&key) {
            return;
        }
        let exclude = match manifest::load_at(&prefix) {
            Some(loaded) if loaded.diagnostics.iter().any(Diagnostic::is_error) => {
                self.failed.push(loaded);
                None
            }
            Some(loaded) => Some(loaded.manifest.map(|m| m.fmt_exclude).unwrap_or_default()),
            None => Some(Vec::new()),
        };
        self.by_root.insert(key, exclude);
    }

    /// Whether `[fmt]` of the package of the file `path` leaves it out.
    fn excluded(&self, path: &str) -> bool {
        let Some((root, rel)) = self.files.get(path) else {
            return false;
        };
        self.by_root
            .get(root)
            .and_then(Option::as_ref)
            .is_some_and(|patterns| patterns.iter().any(|g| glob::names(g, rel)))
    }

    /// When a `puy.toml` has errors, reports them and gives the exit code: nothing is formatted
    /// (`docs/spec/fmt.md` 6.6).
    fn stop(&self, check: bool, opts: &Options) -> Option<u8> {
        if self.failed.is_empty() {
            return None;
        }
        let mut report = Report::new(check);
        for loaded in &self.failed {
            let mut sources = SourceMap::new();
            for (shown, bytes) in &loaded.files {
                sources.add(SourceFile::new(shown.as_str(), bytes.clone()));
            }
            let at = report.sources.len();
            report.sources.push(sources);
            report
                .diagnostics
                .extend(loaded.diagnostics.iter().map(|d| (d.clone(), at)));
        }
        report.code = FAILED;
        Some(report.emit(opts))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Written (with `--check`: would change).
    Formatted,
    Unchanged,
    /// Refused, or not formatted for an error.
    Error,
    /// Named, and left out by `[fmt]`.
    Excluded,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Status::Formatted => "formatted",
            Status::Unchanged => "unchanged",
            Status::Error => "error",
            Status::Excluded => "excluded",
        }
    }
}

/// What happened to one file.
struct FileReport {
    path: String,
    status: Status,
    /// The ranges left as they were: (reason, line, column, end line, end column).
    unformatted: Vec<(&'static str, u32, u32, u32, u32)>,
    /// With `--check`, the diff of a file that would change.
    diff: Option<String>,
}

impl FileReport {
    fn new(path: &str, status: Status) -> FileReport {
        FileReport {
            path: path.to_string(),
            status,
            unformatted: Vec::new(),
            diff: None,
        }
    }
}

/// What the command did, reported at the end (`docs/spec/fmt.md` 6.1, 6.4).
struct Report {
    check: bool,
    /// Whether the files written are listed (not for stdin, written to stdout).
    list_written: bool,
    files: Vec<FileReport>,
    /// The diagnostics, each with the index of its sources in `sources`.
    diagnostics: Vec<(Diagnostic, usize)>,
    sources: Vec<SourceMap>,
    code: u8,
}

impl Report {
    fn new(check: bool) -> Report {
        Report {
            check,
            list_written: true,
            files: Vec::new(),
            diagnostics: Vec::new(),
            sources: Vec::new(),
            code: 0,
        }
    }

    fn fail(&mut self, code: u8) {
        self.code = self.code.max(code);
    }

    /// A file not formatted for a diagnostic without a location.
    fn failure(&mut self, path: &str, d: Diagnostic, code: u8) {
        let at = self.sources.len();
        self.sources.push(SourceMap::new());
        self.diagnostics.push((d, at));
        self.files.push(FileReport::new(path, Status::Error));
        self.fail(code);
    }

    /// Formats the source `bytes` shown as `path` and records the outcome. The formatted text
    /// when it differs from the source and keeps the program.
    fn format(&mut self, path: &str, bytes: Vec<u8>) -> Option<String> {
        let outcome = puy_fmt::format(&bytes, &FormatOptions::default());
        let checked = puy_fmt::check_meaning(&bytes, &outcome);
        let mut sources = SourceMap::new();
        sources.add(SourceFile::new(path, bytes));
        let at = self.sources.len();
        let mut file = FileReport::new(path, Status::Error);
        let FormatOutcome {
            text,
            diagnostics,
            unformatted,
            ..
        } = outcome;
        self.diagnostics
            .extend(diagnostics.into_iter().map(|d| (d, at)));
        let result = match (text, checked) {
            (None, _) => {
                self.fail(FAILED);
                None
            }
            (Some(_), Err(change)) => {
                // One line, as the diagnostics without a location are (the file is not written)
                let d = Diagnostic::new(
                    Code::F(1),
                    Severity::Fatal,
                    format!(
                        "internal error: formatting changed the program in `{path}`: {}",
                        change.detail
                    ),
                    Stage::Driver,
                );
                self.diagnostics.push((d, at));
                self.fail(FATAL);
                None
            }
            (Some(text), Ok(())) => {
                let f = sources.get(puy_core::source::FileId(0));
                file.unformatted = unformatted
                    .iter()
                    .map(|u| {
                        let s = f.line_col(u.range.start());
                        let e = f.line_col(u.range.end());
                        (u.reason.name(), s.line, s.column, e.line, e.column)
                    })
                    .collect();
                if text.as_bytes() == f.bytes.as_slice() {
                    file.status = Status::Unchanged;
                    None
                } else {
                    file.status = Status::Formatted;
                    if self.check {
                        let old =
                            std::str::from_utf8(&f.bytes).expect("a formatted source is UTF-8");
                        let lines =
                            diff::unified_diff(old, &text, path, &format!("{path} (formatted)"));
                        let mut d = lines.join("\n");
                        d.push('\n');
                        file.diff = Some(d);
                        self.fail(FAILED);
                    }
                    Some(text)
                }
            }
        };
        self.sources.push(sources);
        self.files.push(file);
        result
    }

    /// Writes the report and gives the exit code (`docs/spec/fmt.md` 6.1 to 6.5).
    fn emit(&self, opts: &Options) -> u8 {
        match opts.format {
            Format::Json => {
                let mut w = JsonWriter::new();
                w.begin_object();
                w.field_string("schema", "puy.fmt/1");
                w.field_bool("check", self.check);
                w.field_array("files");
                for f in &self.files {
                    w.begin_object();
                    w.field_string("file", &f.path);
                    w.field_string("status", f.status.name());
                    if matches!(f.status, Status::Formatted | Status::Unchanged) {
                        w.field_array("unformatted");
                        for &(reason, line, column, end_line, end_column) in &f.unformatted {
                            w.begin_object();
                            w.field_string("reason", reason);
                            w.field_number("line", line);
                            w.field_number("column", column);
                            w.field_number("end_line", end_line);
                            w.field_number("end_column", end_column);
                            w.end_object();
                        }
                        w.end_array().end_field();
                    }
                    if let Some(d) = &f.diff {
                        w.field_string("diff", d);
                    }
                    w.end_object();
                }
                w.end_array().end_field();
                w.field_array("diagnostics");
                for (d, at) in &self.diagnostics {
                    write_diagnostic(&mut w, d, &self.sources[*at]);
                }
                w.end_array().end_field();
                w.end_object();
                println!("{}", w.finish());
            }
            Format::Text => {
                let mut out = std::io::stdout().lock();
                for f in &self.files {
                    if let Some(d) = &f.diff {
                        let _ = out.write_all(d.as_bytes());
                    }
                }
                let _ = out.flush();
                let mut text = self.rendered();
                if !self.check && self.list_written {
                    for f in self.files.iter().filter(|f| f.status == Status::Formatted) {
                        text.push_str(&format!("formatted {}\n", f.path));
                    }
                }
                output::emit_text(&text, opts);
            }
        }
        self.code
    }

    /// The diagnostics as text, then the `puy explain` hint (`docs/spec/fmt.md` 6.1).
    fn rendered(&self) -> String {
        let parts: Vec<String> = self
            .diagnostics
            .iter()
            .map(|(d, at)| render::render_diagnostic(d, &self.sources[*at]))
            .collect();
        let mut text = parts.join("\n\n");
        if !text.is_empty() {
            text.push('\n');
        }
        let diags: Vec<Diagnostic> = self.diagnostics.iter().map(|(d, _)| d.clone()).collect();
        text.push_str(&output::explain_hint(&diags));
        text
    }
}

/// Writes `text` over the file `path`: to a file beside it, then put in its place with the
/// permissions of the old one (`docs/spec/fmt.md` 6.1). A read-only file is not written; a
/// link is written through. On WASI the file is written in place, and the host refuses what it
/// protects.
fn write_file(path: &str, text: &[u8]) -> std::io::Result<()> {
    // WASI cannot tell or set permissions, so a new file would lose those the host has (and take
    // the place of a read-only one): written in place, where the host refuses what it protects
    if cfg!(target_os = "wasi") {
        return std::fs::write(path, text);
    }
    // Through a link, the file it points to (the link stays)
    let real = std::fs::canonicalize(path)?;
    let p = real.as_path();
    let permissions = std::fs::metadata(p)?.permissions();
    if permissions.readonly() {
        return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    }
    let name = p
        .file_name()
        .expect("a file that was read has a name")
        .to_string_lossy();
    let tmp = p.with_file_name(format!(".{name}.puy-fmt.tmp"));
    let written = std::fs::write(&tmp, text)
        .and_then(|()| std::fs::set_permissions(&tmp, permissions))
        .and_then(|()| std::fs::rename(&tmp, p));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// `puy fmt -` (`docs/spec/fmt.md` 6.3): formats stdin to stdout, or with `--check` shows the
/// diff. `--stdin-path` names the file for `puy.toml`, `[fmt]` and the diagnostics.
fn stdin(args: &FmtArgs, opts: &Options) -> u8 {
    let bytes = match runtime::read_stdin_all() {
        Ok(b) => b,
        Err(e) => return stop(cannot("read", "<stdin>", &e), opts),
    };
    let path = args.stdin_path.as_deref().unwrap_or("<stdin>");
    let mut packages = Packages::default();
    if args.stdin_path.is_some() {
        packages.of(path);
        if let Some(code) = packages.stop(args.check, opts) {
            return code;
        }
    }
    let mut report = Report::new(args.check);
    report.list_written = false;
    if packages.excluded(path) {
        // As it is, so that an editor that replaces its buffer with the output loses nothing
        if args.check {
            report.files.push(FileReport::new(path, Status::Excluded));
        } else {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(&bytes);
            let _ = out.flush();
        }
        return report.emit(opts);
    }
    let changed = report.format(path, bytes);
    let file = report.files.last().expect("the file was formatted");
    if !args.check && file.status != Status::Error {
        let text = match changed {
            Some(text) => text.into_bytes(),
            None => report.sources[report.sources.len() - 1]
                .get(puy_core::source::FileId(0))
                .bytes
                .clone(),
        };
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(&text);
        let _ = out.flush();
    }
    report.emit(opts)
}
