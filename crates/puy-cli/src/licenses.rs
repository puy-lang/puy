//! `puy licenses` (`docs/spec/packages.md` 11.3): the licenses of the package and of every
//! package it depends on, directly or not, as a list or with the texts of their license files.

use crate::args::{Format, Options};
use crate::deps::{self, Prepared};
use crate::license::{self, Kind};
use crate::manifest::{self, Manifest};
use crate::output;
use crate::pkg::Package;
use puy_core::diagnostics::Diagnostic;
use puy_core::diagnostics::json::{diagnostics_json, json_string};
use puy_core::driver::normalize_path;
use puy_core::source::{SourceFile, SourceMap};
use std::collections::BTreeMap;

/// The license of one package.
struct Row {
    name: String,
    version: Option<String>,
    /// The source as the lock file writes it (`None` for the package itself)
    source: Option<String>,
    /// `license` as written, else `LicenseRef-…` for `license-file` alone
    license: Option<String>,
    license_file: Option<String>,
    /// The license files: the `LICENSE*` at the root and `license-file`, in name order, with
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
fn is_license_file(rel: &str, license_file: Option<&str>) -> bool {
    (!rel.contains('/') && rel.starts_with("LICENSE"))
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
fn rows(package: &Package, m: &Manifest, prepared: &Prepared) -> Vec<Row> {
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
                files_on_disk(&package.prefix, p.license_file.as_deref()),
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
                let t: Vec<String> = r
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
                o.push_str(&format!(",\"texts\":[{}]", t.join(",")));
            }
            o.push('}');
            o
        })
        .collect();
    format!("[{}]", packages.join(","))
}

/// `puy licenses [--with-text]` (`docs/spec/packages.md` 11.3).
pub fn licenses(with_texts: bool, opts: &Options) -> u8 {
    let mut package = match Package::find("licenses") {
        Ok(p) => p,
        Err(code) => return code,
    };
    let mut diags = std::mem::take(&mut package.loaded.diagnostics);
    let mut files = package.loaded.files.clone();
    let mut found = None;
    if !diags.iter().any(Diagnostic::is_error) {
        let m = package
            .loaded
            .manifest
            .as_ref()
            .expect("a manifest without errors");
        let ws = package.loaded.workspace.as_ref();
        match deps::prepare_for(
            &package.prefix,
            m,
            ws,
            &mut files,
            0,
            &crate::deps_options(opts),
        ) {
            Ok(prepared) => found = Some(rows(&package, m, &prepared)),
            Err(f) => diags.extend(f.diagnostics),
        }
    }
    let mut sources = SourceMap::new();
    for (shown, b) in &files {
        sources.add(SourceFile::new(shown.clone(), b.clone()));
    }
    match opts.format {
        Format::Json => println!(
            "{{\"schema\":\"puy.licenses/1\",\"ok\":{},\"list_version\":{},\"packages\":{},\"diagnostics\":{}}}",
            found.is_some(),
            json_string(license::LIST_VERSION),
            found
                .as_deref()
                .map_or("[]".to_string(), |r| json(r, with_texts)),
            diagnostics_json(&diags, &sources)
        ),
        Format::Text => {
            output::emit_diagnostics(&diags, &sources, opts, false, None);
            if let Some(r) = &found {
                print!("{}", if with_texts { with_text(r) } else { list(r) });
            }
        }
    }
    if found.is_some() { 0 } else { 1 }
}
