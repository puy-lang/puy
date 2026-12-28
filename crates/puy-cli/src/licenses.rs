//! `puy licenses` (`docs/spec/packages.md` 11.3): the licenses of the package (or of a script) and
//! of every package it depends on, directly or not, as a list or with the texts of their license
//! files, and with `--include-toolchain` those of what `puy build` puts into its outputs.

use crate::args::{Format, LicensesArgs, Options};
use crate::deps::{self, Prepared};
use crate::license::{self, Kind};
use crate::manifest::{self, Manifest};
use crate::output;
use crate::prebuilt::Prebuilt;
use puy_core::diagnostics::json::{diagnostics_json, json_string};
use puy_core::diagnostics::{Code, Diagnostic};
use puy_core::driver::{normalize_path, root_prefix};
use puy_core::source::{SourceFile, SourceMap};
use std::collections::BTreeMap;
use std::io::Write;

/// The license of one package.
struct Row {
    name: String,
    version: Option<String>,
    /// The source as the lock file writes it (`None` for the package itself)
    source: Option<String>,
    /// `license` as written, else `LicenseRef-…` for `license-file` alone
    license: Option<String>,
    license_file: Option<String>,
    /// The license files: the notices at the root and `license-file`, in name order, with
    /// their bytes (`None` when one cannot be read)
    files: Vec<(String, Option<Vec<u8>>)>,
    /// The identifiers of `license` that this puy does not know
    unknown: Vec<String>,
    /// `license` is an expression (with known identifiers or not)
    valid: bool,
}

impl Row {
    fn new(
        name: &str,
        version: Option<String>,
        source: Option<String>,
        fields: (Option<String>, Option<String>),
        files: BTreeMap<String, Option<Vec<u8>>>,
    ) -> Row {
        let (written, license_file) = fields;
        let mut unknown = Vec::new();
        let mut valid = true;
        for p in written.as_deref().map(license::check).unwrap_or_default() {
            match p.kind {
                Kind::Unknown(id) => unknown.push(id),
                Kind::Syntax | Kind::Misuse => valid = false,
                Kind::Operator | Kind::Deprecated => {}
            }
        }
        let license = written.or_else(|| license_file.as_ref().map(|_| license::license_ref(name)));
        Row {
            name: name.to_string(),
            version,
            source,
            license,
            license_file,
            files: files.into_iter().collect(),
            unknown,
            valid,
        }
    }

    /// The license as the list shows it, with what is not known about it.
    fn shown(&self) -> String {
        let Some(l) = &self.license else {
            return "(none)".to_string();
        };
        if !self.valid {
            return format!("{l} (not an SPDX expression)");
        }
        if self.unknown.is_empty() {
            return l.clone();
        }
        let ids: Vec<String> = self.unknown.iter().map(|i| format!("`{i}`")).collect();
        format!("{l} (unknown: {})", ids.join(", "))
    }

    fn heading(&self) -> String {
        match &self.version {
            Some(v) => format!("{} {v}", self.name),
            None => self.name.clone(),
        }
    }
}

/// Whether `rel` (a path from the root of a package) is one of its license files.
pub(crate) fn is_license_file(rel: &str, license_file: Option<&str>) -> bool {
    // Keep in sync with PREFIXES in the distribution script third-party-notices.py.
    const PREFIXES: [&str; 6] = [
        "license",
        "licence",
        "copying",
        "notice",
        "copyright",
        "unlicense",
    ];
    (!rel.contains('/')
        && PREFIXES.iter().any(|prefix| {
            rel.as_bytes()
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
        }))
        || license_file.is_some_and(|f| normalize_path(f) == rel)
}

/// The license files of a package on disk whose root is `prefix` (`""` or ending with `/`).
fn files_on_disk(prefix: &str, license_file: Option<&str>) -> BTreeMap<String, Option<Vec<u8>>> {
    let dir = if prefix.is_empty() { "." } else { prefix };
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|t| t.is_file()) && is_license_file(&name, None) {
            out.insert(name.clone(), std::fs::read(format!("{prefix}{name}")).ok());
        }
    }
    if let Some(f) = license_file {
        let rel = normalize_path(f);
        out.insert(rel.clone(), std::fs::read(format!("{prefix}{rel}")).ok());
    }
    out
}

/// The rows of the package and of its dependencies, in the order of the lock file.
fn rows(prefix: &str, m: &Manifest, prepared: &Prepared) -> Vec<Row> {
    // The root of a workspace is no package: its rows are those of all the packages of the
    // workspace (`docs/spec/packages.md` 8.3)
    let mut out: Vec<Row> = m
        .package
        .iter()
        .map(|p| {
            Row::new(
                &p.name,
                p.version.as_ref().map(ToString::to_string),
                None,
                (p.license.clone(), p.license_file.clone()),
                files_on_disk(prefix, p.license_file.as_deref()),
            )
        })
        .collect();
    // The packages it sees, in the order of the lock file (a member sees part of its workspace's)
    for dp in &prepared.packages {
        let locked = prepared
            .locked
            .iter()
            .find(|l| l.name == dp.prefix.package)
            .expect("a package of the lock file");
        let (fields, files) = if dp.editable {
            let toml = std::fs::read(format!("{}puy.toml", dp.root)).unwrap_or_default();
            let fields = manifest::license_fields(&toml);
            let files = files_on_disk(&dp.root, fields.1.as_deref());
            (fields, files)
        } else {
            let archive = prepared
                .provider
                .files_of(&dp.root)
                .expect("a package that is not a path dependency comes from an archive");
            let fields = archive
                .files
                .get("puy.toml")
                .map(|b| manifest::license_fields(b))
                .unwrap_or_default();
            let files = archive
                .files
                .iter()
                .filter(|(rel, _)| is_license_file(rel, fields.1.as_deref()))
                .map(|(rel, b)| (rel.clone(), Some(b.clone())))
                .collect();
            (fields, files)
        };
        out.push(Row::new(
            &locked.name,
            Some(locked.version.to_string()),
            Some(locked.source.clone()),
            fields,
            files,
        ));
    }
    out
}

/// The text of a license file (`None` when it cannot be read or is not UTF-8).
fn text_of(bytes: &Option<Vec<u8>>) -> Option<&str> {
    bytes.as_deref().and_then(|b| std::str::from_utf8(b).ok())
}

/// The list: a line for each package, the columns aligned.
fn list(rows: &[Row]) -> String {
    let cells: Vec<[String; 4]> = rows
        .iter()
        .map(|r| {
            let files: Vec<&str> = r.files.iter().map(|(f, _)| f.as_str()).collect();
            [
                r.name.clone(),
                r.version.clone().unwrap_or_else(|| "-".to_string()),
                r.shown(),
                files.join(", "),
            ]
        })
        .collect();
    let width = |i: usize| {
        cells
            .iter()
            .map(|c| c[i].chars().count())
            .max()
            .unwrap_or(0)
    };
    let widths = [width(0), width(1), width(2)];
    let mut out = String::new();
    for c in &cells {
        let line = format!(
            "{:w0$}  {:w1$}  {:w2$}  {}",
            c[0],
            c[1],
            c[2],
            c[3],
            w0 = widths[0],
            w1 = widths[1],
            w2 = widths[2]
        );
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// The document of `--with-text`: each package with the texts of its license files.
fn with_text(rows: &[Row]) -> String {
    let rule = "=".repeat(72);
    let mut out = String::new();
    for r in rows {
        out.push_str(&format!(
            "{rule}\n{}\nLicense: {}\n{rule}\n\n",
            r.heading(),
            r.shown()
        ));
        if r.files.is_empty() {
            out.push_str("(no license file)\n\n");
        }
        for (path, bytes) in &r.files {
            out.push_str(&format!("--- {path} ---\n\n"));
            match text_of(bytes) {
                Some(t) => {
                    out.push_str(t);
                    if !t.ends_with('\n') {
                        out.push('\n');
                    }
                }
                None if bytes.is_none() => out.push_str("(cannot be read)\n"),
                None => out.push_str("(not UTF-8 text)\n"),
            }
            out.push('\n');
        }
    }
    out
}

/// The field `texts` of a row in the JSON of `--with-text`, after the others.
fn json_texts(r: &Row) -> String {
    let texts: Vec<String> = r
        .files
        .iter()
        .map(|(f, b)| {
            format!(
                "{{\"path\":{},\"text\":{}}}",
                json_string(f),
                text_of(b).map_or("null".to_string(), json_string)
            )
        })
        .collect();
    format!(",\"texts\":[{}]", texts.join(","))
}

fn json(rows: &[Row], texts: bool) -> String {
    let s = |v: &Option<String>| v.as_deref().map_or("null".to_string(), json_string);
    let packages: Vec<String> = rows
        .iter()
        .map(|r| {
            let files: Vec<String> = r.files.iter().map(|(f, _)| json_string(f)).collect();
            let unknown: Vec<String> = r.unknown.iter().map(|i| json_string(i)).collect();
            let mut o = format!(
                "{{\"name\":{},\"version\":{},\"source\":{},\"license\":{},\"license_file\":{},\"files\":[{}],\"unknown\":[{}],\"valid\":{}",
                json_string(&r.name),
                s(&r.version),
                s(&r.source),
                s(&r.license),
                s(&r.license_file),
                files.join(","),
                unknown.join(","),
                r.valid
            );
            if texts {
                o.push_str(&json_texts(r));
            }
            o.push('}');
            o
        })
        .collect();
    format!("[{}]", packages.join(","))
}

/// What the outputs of `puy build` hold of Puy itself (`--include-toolchain`).
struct Toolchain {
    /// The target of the runtime (`linux-x64`, `web`)
    target: String,
    /// Puy, with its license, its notices and those of the third-party software in the runtime
    row: Row,
    /// The runtime of the outputs is built on this computer, and the notices are the release's
    may_differ: bool,
}

impl Toolchain {
    fn json(&self, texts: bool) -> String {
        let files: Vec<String> = self.row.files.iter().map(|(f, _)| json_string(f)).collect();
        let texts = if texts {
            json_texts(&self.row)
        } else {
            String::new()
        };
        format!(
            "{{\"version\":{},\"target\":{},\"license\":{},\"files\":[{}],\"may_differ\":{}{texts}}}",
            json_string(puy_core::VERSION),
            json_string(&self.target),
            json_string(PUY_LICENSE),
            files.join(","),
            self.may_differ
        )
    }
}

/// The license of Puy (`LICENSE`).
const PUY_LICENSE: &str = "MIT";

/// The project whose licenses are asked for, and what was read of it.
struct Project {
    /// The path the manifest was looked for from (`"<eval>"`: the working directory)
    path: String,
    loaded: manifest::Loaded,
    /// The files the diagnostics point into: the program, if one is given, and the manifests
    files: Vec<(String, Vec<u8>)>,
    /// The text of the inline metadata of a script outside a package
    metadata: Option<String>,
}

impl Project {
    /// The project of the program `file`, or of the working directory: `None` when there is none.
    fn read(file: Option<&str>, opts: &Options) -> Result<Option<Project>, u8> {
        let Some(file) = file else {
            return Ok(manifest::load_package().map(|loaded| Project {
                path: "<eval>".to_string(),
                files: loaded.files.clone(),
                loaded,
                metadata: None,
            }));
        };
        let source = crate::Source::File(file.to_string());
        let (path, bytes, _) = crate::read_source(&source, opts, false)?;
        let loaded = manifest::load_for_file(&path, &bytes);
        let metadata = manifest::find_package_root(&path)
            .is_none()
            .then(|| manifest::inline_metadata(&bytes).map(|(_, text)| text.to_string()))
            .flatten();
        let mut files = vec![(path.clone(), bytes)];
        files.extend(loaded.files.iter().cloned());
        Ok(Some(Project {
            path,
            loaded,
            files,
            metadata,
        }))
    }

    /// The rows of the project, and its prebuilt extensions.
    fn rows(&mut self, opts: &Options) -> Result<(Vec<Row>, Vec<Prebuilt>), Vec<Diagnostic>> {
        let Some(m) = &self.loaded.manifest else {
            // A script without inline metadata depends on nothing
            return Ok((Vec::new(), Vec::new()));
        };
        let options = crate::deps_options(opts);
        let (prefix, prepared) = match &self.metadata {
            Some(text) => (
                String::new(),
                deps::prepare_script(&self.path, m, text, &mut self.files, 0, &options),
            ),
            None => {
                let levels = manifest::find_package_root(&self.path).map_or(0, |r| r.levels);
                let from = if self.path == "<eval>" {
                    ""
                } else {
                    &self.path
                };
                let prefix = root_prefix(from, levels);
                let ws = self.loaded.workspace.as_ref();
                let prepared = deps::prepare_for(&prefix, m, ws, &mut self.files, 0, &options);
                (prefix, prepared)
            }
        };
        let prepared = prepared.map_err(|f| f.diagnostics)?;
        Ok((rows(&prefix, m, &prepared), prepared.prebuilt))
    }
}

/// The toolchain of `--include-toolchain`: that of the runtime `target` (a target of `puy build`;
/// `None`: this computer's). `custom`: the project has extension crates, with which Cargo builds
/// the runtime on this computer.
#[cfg(not(target_os = "wasi"))]
fn toolchain(
    target: Option<&str>,
    custom: bool,
    opts: &Options,
) -> Result<Toolchain, Box<Diagnostic>> {
    let target = crate::build::runtime_target(crate::build::check_target(target)?);
    let offline = opts.offline || crate::config::offline_by_environment();
    let notices = crate::notices::of(target, offline)?;
    let files = notices.files.into_iter().map(|(f, b)| (f, Some(b)));
    Ok(Toolchain {
        row: Row::new(
            &format!("puy ({target})"),
            Some(puy_core::VERSION.to_string()),
            None,
            (Some(PUY_LICENSE.to_string()), None),
            files.collect(),
        ),
        may_differ: notices.may_differ || custom,
        target: target.to_string(),
    })
}

/// [`licenses`] refuses the option on WASI.
#[cfg(target_os = "wasi")]
fn toolchain(
    _target: Option<&str>,
    _custom: bool,
    _opts: &Options,
) -> Result<Toolchain, Box<Diagnostic>> {
    unreachable!("`--include-toolchain` is refused on WASI")
}

/// What the command writes.
struct Found {
    rows: Vec<Row>,
    toolchain: Option<Toolchain>,
    /// The extensions of the project, whose notices puy does not know, in name order
    extensions: Vec<String>,
}

fn find(
    project: &mut Option<Project>,
    args: &LicensesArgs,
    opts: &Options,
) -> Result<Found, Vec<Diagnostic>> {
    let (rows, prebuilt) = match project {
        Some(p) => p.rows(opts)?,
        None => (Vec::new(), Vec::new()),
    };
    let crates: Vec<String> = project
        .as_ref()
        .and_then(|p| manifest::project_extensions(&p.path))
        .map(|(_, crates)| crates.into_iter().map(|c| c.name).collect())
        .unwrap_or_default();
    let toolchain = args
        .include_toolchain
        .then(|| toolchain(args.target.as_deref(), !crates.is_empty(), opts).map_err(|d| vec![*d]))
        .transpose()?;
    let mut extensions = crates;
    extensions.extend(prebuilt.into_iter().map(|p| p.declared.name));
    extensions.sort_unstable();
    Ok(Found {
        rows,
        toolchain,
        extensions,
    })
}

/// The lines on stderr that say what the output does not hold.
fn notes(found: &Found, with_text: bool) -> Vec<String> {
    let mut notes = Vec::new();
    if with_text && found.toolchain.is_none() {
        notes.push(
            "the outputs of `puy build` also hold Puy and third-party software, whose notices are \
             not included; add `--include-toolchain`"
                .to_string(),
        );
    }
    if let Some(t) = found.toolchain.as_ref().filter(|t| t.may_differ) {
        notes.push(format!(
            "the notices of `puy ({})` are those of the release; a runtime built with Cargo may \
             hold other versions of the software",
            t.target
        ));
    }
    if !found.extensions.is_empty() {
        let names: Vec<String> = found.extensions.iter().map(|n| format!("`{n}`")).collect();
        notes.push(format!(
            "the notices of the extensions are not included; add them yourself: {}",
            names.join(", ")
        ));
    }
    notes
}

/// Writes `text` to stdout. A reader that stops early (`| head`) is no error; a document that
/// could not be written whole is one (exit code 1), as it is to be distributed.
fn write_out(text: &str) -> u8 {
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            eprintln!(
                "error: cannot write to the standard output: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            );
            1
        }
        _ => 0,
    }
}

/// `puy licenses` (`docs/spec/packages.md` 11.3).
pub fn licenses(args: &LicensesArgs, opts: &Options) -> u8 {
    // Nothing is built there (`docs/spec/build.md` 2.5; `docs/spec/diagnostics.md` 10.1)
    if cfg!(target_os = "wasi") && args.include_toolchain {
        eprintln!("error: `licenses --include-toolchain` is not available on this target");
        return 2;
    }
    let mut project = match Project::read(args.file.as_deref(), opts) {
        Ok(p) => p,
        Err(code) => return code,
    };
    // Outside a package there is still the toolchain
    if project.is_none() && !args.include_toolchain {
        eprintln!(
            "{}",
            crate::args::usage_text(Some("licenses"), "no package (`puy.toml`) was found")
        );
        return 2;
    }
    let mut diags = project
        .as_mut()
        .map(|p| std::mem::take(&mut p.loaded.diagnostics))
        .unwrap_or_default();
    let mut found = None;
    if !diags.iter().any(Diagnostic::is_error) {
        match find(&mut project, args, opts) {
            Ok(f) => found = Some(f),
            Err(errors) => diags.extend(errors),
        }
    }
    let mut sources = SourceMap::new();
    for (shown, b) in project.iter().flat_map(|p| &p.files) {
        sources.add(SourceFile::new(shown.clone(), b.clone()));
    }
    match opts.format {
        Format::Json => {
            let (packages, toolchain, extensions) = match &found {
                Some(f) => (
                    json(&f.rows, args.with_text),
                    f.toolchain
                        .as_ref()
                        .map_or("null".to_string(), |t| t.json(args.with_text)),
                    f.extensions.iter().map(|n| json_string(n)).collect(),
                ),
                None => ("[]".to_string(), "null".to_string(), Vec::new()),
            };
            println!(
                "{{\"schema\":\"puy.licenses/1\",\"ok\":{},\"list_version\":{},\"packages\":{packages},\"toolchain\":{toolchain},\"not_included\":[{}],\"diagnostics\":{}}}",
                found.is_some(),
                json_string(license::LIST_VERSION),
                extensions.join(","),
                diagnostics_json(&diags, &sources)
            );
        }
        Format::Text => {
            // The errors of the toolchain have no position, and notes that say what to do
            let (placed, standalone): (Vec<_>, Vec<_>) = diags
                .into_iter()
                .partition(|d| d.code != Some(Code::E(2515)));
            output::emit_diagnostics(&placed, &sources, opts, false, None);
            for d in &standalone {
                output::emit_standalone_with_notes(d, opts);
            }
            if let Some(mut f) = found {
                for note in notes(&f, args.with_text) {
                    eprintln!("note: {note}");
                }
                f.rows.extend(f.toolchain.map(|t| t.row));
                let out = if args.with_text {
                    with_text(&f.rows)
                } else {
                    list(&f.rows)
                };
                return write_out(&out);
            }
            return 1;
        }
    }
    u8::from(found.is_none())
}
