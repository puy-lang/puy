//! `puy publish` (`docs/spec/packages.md` 9.7): checks the package, makes its archive and adds it
//! to a local repository (`index.json` and `packages/<name>/<version>.tar.gz`), or marks a
//! published version as yanked.

use crate::archive::{self, Archive};
use crate::args::{Format, Options, PublishArgs};
use crate::deps;
use crate::edit::{self, EditError};
use crate::json::Json;
use crate::manifest::{DependencySource, Manifest, SourceLocation, Version, Workspace};
use crate::output;
use crate::pkg::Package;
use puy_core::diagnostics::json::{diagnostics_json, json_string};
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::driver::{TestSource, normalize_path};
use puy_core::source::{FileId, SourceFile, SourceMap, Span, TextRange};
use puy_toml::Value;

/// What `puy publish` did, for its report.
#[derive(Default)]
struct Done {
    name: String,
    version: String,
    /// The archive's path in the repository and its SHA-256 (not for `--yank`)
    archive: Option<(String, String)>,
    files: Vec<String>,
    /// `--yank` / `--unyank`
    yanked: Option<bool>,
    /// The repository as shown
    repository: String,
}

/// Why it stopped: the diagnostics and the files they point into.
struct Stopped {
    diagnostics: Vec<Diagnostic>,
    sources: SourceMap,
}

impl Stopped {
    fn in_manifest(package: &Package, diagnostics: Vec<Diagnostic>) -> Stopped {
        let mut sources = SourceMap::new();
        sources.add(SourceFile::new(
            package.shown.clone(),
            package.bytes.clone(),
        ));
        Stopped {
            diagnostics,
            sources,
        }
    }
}

fn e2512(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Code::E(2512), Severity::Error, message, Stage::Driver)
}

fn e2513(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Code::E(2513), Severity::Error, message, Stage::Driver)
}

/// `puy publish` (`docs/spec/packages.md` 9.7).
pub fn publish(args: &PublishArgs, opts: &Options) -> u8 {
    let package = match Package::find("publish") {
        Ok(p) => p,
        Err(code) => return code,
    };
    // The warnings of `puy.toml` (W0038) are shown, and do not stop it
    let loaded = &package.loaded;
    if opts.format == Format::Text
        && !loaded.diagnostics.is_empty()
        && !loaded.diagnostics.iter().any(Diagnostic::is_error)
    {
        let mut sources = SourceMap::new();
        for (shown, b) in &loaded.files {
            sources.add(SourceFile::new(shown.clone(), b.clone()));
        }
        output::emit_diagnostics(&loaded.diagnostics, &sources, opts, false, None);
    }
    let result = run(&package, args, opts);
    let ok = result.is_ok();
    match opts.format {
        Format::Json => {
            let (done, diags) = match &result {
                Ok(d) => (Some(d), diagnostics_json(&[], &SourceMap::new())),
                Err(s) => (None, diagnostics_json(&s.diagnostics, &s.sources)),
            };
            let s = |v: Option<&str>| v.map_or("null".to_string(), json_string);
            let files: Vec<String> = done
                .map(|d| d.files.iter().map(|f| json_string(f)).collect())
                .unwrap_or_default();
            println!(
                "{{\"schema\":\"puy.publish/1\",\"ok\":{ok},\"name\":{},\"version\":{},\"archive\":{},\"sha256\":{},\"files\":[{}],\"yanked\":{},\"dry_run\":{},\"diagnostics\":{diags}}}",
                s(done.map(|d| d.name.as_str())),
                s(done.map(|d| d.version.as_str())),
                s(done.and_then(|d| d.archive.as_ref().map(|a| a.0.as_str()))),
                s(done.and_then(|d| d.archive.as_ref().map(|a| a.1.as_str()))),
                files.join(","),
                done.and_then(|d| d.yanked)
                    .map_or("null".to_string(), |y| y.to_string()),
                args.dry_run,
            );
        }
        Format::Text => match &result {
            Err(s) => output::emit_diagnostics(&s.diagnostics, &s.sources, opts, false, None),
            Ok(d) => match d.yanked {
                Some(on) => eprintln!(
                    "{} `{}` {} in `{}`",
                    if on { "yanked" } else { "unyanked" },
                    d.name,
                    d.version,
                    d.repository
                ),
                None if args.dry_run => {
                    for f in &d.files {
                        println!("{f}");
                    }
                    eprintln!(
                        "would publish `{}` {} to `{}` ({} file{})",
                        d.name,
                        d.version,
                        d.repository,
                        d.files.len(),
                        if d.files.len() == 1 { "" } else { "s" }
                    );
                }
                None => eprintln!(
                    "published `{}` {} to `{}` ({} file{})",
                    d.name,
                    d.version,
                    d.repository,
                    d.files.len(),
                    if d.files.len() == 1 { "" } else { "s" }
                ),
            },
        },
    }
    if ok { 0 } else { 1 }
}

/// The span of the key at `path` (a key of the root table, then of the table under it) in
/// `puy.toml` (the start of the file without it).
fn key_span(package: &Package, path: &[&str]) -> Span {
    let range = std::str::from_utf8(&package.bytes)
        .ok()
        .and_then(|s| puy_toml::parse(s).ok())
        .and_then(|root| {
            let mut table = &root;
            for (i, key) in path.iter().enumerate() {
                if i + 1 == path.len() {
                    return table.key_range(key);
                }
                match &table.get(key)?.value {
                    puy_toml::Value::Table(t) => table = t,
                    _ => return None,
                }
            }
            None
        })
        .unwrap_or(0..0);
    Span::new(
        FileId(0),
        TextRange::new((range.start as u32).into(), (range.end as u32).into()),
    )
}

/// The directory of the repository from the working directory: a named source
/// (`docs/spec/packages.md` 6.1), else the path as given. `Err` with the URL of a source that
/// is an HTTP index.
fn repository_dir(package: &Package, manifest: &Manifest, to: &str) -> Result<String, String> {
    let named = manifest
        .sources
        .iter()
        .chain(&crate::config::user().sources)
        .any(|s| s.name == to);
    if !named {
        return Ok(normalize_path(to));
    }
    // The paths of `[workspace.sources]` are from the root of the workspace
    // (`docs/spec/packages.md` 8.2)
    let base = package
        .loaded
        .workspace
        .as_ref()
        .map_or(&package.prefix, |ws| &ws.root);
    match deps::named_source(manifest, to) {
        SourceLocation::Path(p) => Ok(deps::join(base, &p)),
        SourceLocation::Url(url) => Err(url),
    }
}

/// Whether two paths from the working directory name the same directory.
fn same_dir(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => normalize_path(a) == normalize_path(b),
    }
}

fn run(package: &Package, args: &PublishArgs, opts: &Options) -> Result<Done, Stopped> {
    if package.loaded.diagnostics.iter().any(Diagnostic::is_error) {
        let mut sources = SourceMap::new();
        for (shown, b) in &package.loaded.files {
            sources.add(SourceFile::new(shown.clone(), b.clone()));
        }
        return Err(Stopped {
            diagnostics: package.loaded.diagnostics.clone(),
            sources,
        });
    }
    let manifest = package
        .loaded
        .manifest
        .as_ref()
        .expect("a manifest without errors");
    // The root of a workspace is no package (`docs/spec/packages.md` 8.3)
    let Some(p) = manifest.package.as_ref() else {
        return Err(Stopped::in_manifest(
            package,
            vec![
                e2513("`puy publish` publishes a package, and this is the root of a workspace")
                    .with_note("run `puy publish` in the folder of the member to publish"),
            ],
        ));
    };
    // A member has what it takes from its workspace written in the `puy.toml` of the archive,
    // with or without `workspace = true`: `[workspace.warnings]` and the names of
    // `[workspace.sources]` apply to every member (`docs/spec/packages.md` 8.3)
    let workspace = package.loaded.workspace.as_ref();
    let members = match workspace {
        Some(ws) => member_dependencies(package, ws)?,
        None => Vec::new(),
    };
    let repo = repository_dir(package, manifest, &args.to).map_err(|url| {
        Stopped::in_manifest(
            package,
            vec![
                e2513(format!(
                    "`puy publish` writes to a local repository, and the source `{}` is the HTTP index `{url}`",
                    args.to
                ))
                .with_note("publish to a directory and put it on the host of the index"),
            ],
        )
    })?;
    let index_path = format!("{}index.json", deps::as_prefix(&repo));
    let Some(version) = p.version.clone() else {
        return Err(Stopped::in_manifest(
            package,
            vec![
                e2513("`puy publish` needs `version` in `[package]`")
                    .with_primary(key_span(package, &["package"]), "")
                    .with_note("add `version = \"0.1.0\"` (a SemVer version) to `[package]`"),
            ],
        ));
    };
    let mut done = Done {
        name: p.name.clone(),
        version: version.to_string(),
        repository: repo.clone(),
        ..Done::default()
    };
    let (index_bytes, mut index) = read_index(&index_path, args.yank.is_some())?;
    if let Some((v, on)) = &args.yank {
        let Some(entry) = find_entry(&mut index, &p.name, v) else {
            return Err(Stopped::in_manifest(
                package,
                vec![e2512(format!("`{}` {v} is not in `{index_path}`", p.name))],
            ));
        };
        set_member(entry, "yanked", Json::Bool(*on));
        write_index(&index_path, &index)?;
        done.version = v.clone();
        done.yanked = Some(*on);
        return Ok(done);
    }
    check_license(package, p)?;
    // A package for others is Pascal only; native extensions are the application's
    // (`docs/spec/build.md` 6.1)
    if !manifest.extensions.is_empty() || !manifest.prebuilt.is_empty() {
        return Err(Stopped::in_manifest(
            package,
            vec![
                e2513("`puy publish` cannot publish a package with `[extensions]`")
                    .with_primary(key_span(package, &["extensions"]), "")
                    .with_note(
                        "a published package is Pascal only: the native extension crates belong \
                         in the `puy.toml` of the application that uses it",
                    ),
            ],
        ));
    }
    let index_packages = index_bytes
        .as_deref()
        .and_then(|b| deps::parse_index(b).ok())
        .unwrap_or_default();
    let in_index = |name: &str, v: &Version| {
        index_packages
            .get(name)
            .is_some_and(|list| list.iter().any(|e| e.version == *v))
    };
    // The dependencies come from the repository the package goes to
    let mut diags = Vec::new();
    for d in &manifest.dependencies {
        // A member it depends on by name is the version of that member now, which is published
        // there first
        if let Some(m) = members.iter().find(|m| m.name == d.name) {
            match &m.version {
                None => diags.push(
                    e2513(format!(
                        "`puy publish` needs `version` in `[package]` of the member `{}`, which `{}` depends on",
                        m.dir, p.name
                    ))
                    .with_primary(d.span, "")
                    .with_note("a dependency on a member is published as its version (`^<version>`)"),
                ),
                Some(v) if !in_index(&d.name, v) => diags.push(
                    e2512(format!("`{}` {v} is not in `{index_path}`", d.name))
                        .with_primary(d.span, "")
                        .with_note(format!(
                            "a dependency on a member is published as its version (`{}`); publish the member `{}` first",
                            caret_version(v),
                            m.dir
                        )),
                ),
                Some(_) => {}
            }
            continue;
        }
        let from = match &d.source {
            DependencySource::Path(_) | DependencySource::Git { .. } => {
                let kind = if matches!(d.source, DependencySource::Path(_)) {
                    "path"
                } else {
                    "Git"
                };
                diags.push(
                    e2513(format!(
                        "`puy publish` cannot publish a package with the {kind} dependency `{}`",
                        d.name
                    ))
                    .with_primary(d.span, "")
                    .with_note("a published package takes its dependencies from the repository it is in; publish the dependency there and name it by its version range"),
                );
                continue;
            }
            DependencySource::Named(s) => s.clone(),
            DependencySource::Default => deps::default_source(manifest),
        };
        let same = repository_dir(package, manifest, &from).is_ok_and(|dir| same_dir(&dir, &repo));
        if !same {
            diags.push(
                e2513(format!(
                    "the dependency `{}` comes from the source `{from}`, not from `{}`",
                    d.name, args.to
                ))
                .with_primary(d.span, "")
                .with_note(
                    "a published package takes its dependencies from the repository it is in",
                ),
            );
        }
    }
    if !diags.is_empty() {
        return Err(Stopped::in_manifest(package, diags));
    }
    // Two versions that differ only in their build information are the same version
    if in_index(&p.name, &version) {
        return Err(Stopped::in_manifest(
            package,
            vec![
                e2512(format!(
                    "`{}` {version} is already in `{index_path}`",
                    p.name
                ))
                .with_primary(key_span(package, &["package", "version"]), "")
                .with_note("a published version is never replaced; raise `version`"),
            ],
        ));
    }
    check_units(package, manifest, opts)?;
    let mut files = collect(package, manifest)?;
    check_translations(package, manifest, &files)?;
    if let Some(ws) = workspace {
        let text = rewritten_manifest(package, ws, &members)?;
        let entry = files
            .iter_mut()
            .find(|(rel, _)| rel == "puy.toml")
            .expect("`puy.toml` is always in the archive");
        entry.1 = text.into_bytes();
    }
    let archive = Archive {
        files: files.iter().cloned().collect(),
    };
    let bytes = archive.write().map_err(|why| {
        Stopped::in_manifest(
            package,
            vec![e2512(format!("cannot make the archive: {why}"))],
        )
    })?;
    let sha256 = archive::sha256_hex(&bytes);
    let rel = format!("packages/{}/{version}.tar.gz", p.name);
    done.files = files.into_iter().map(|(f, _)| f).collect();
    done.archive = Some((rel.clone(), sha256.clone()));
    if args.dry_run {
        return Ok(done);
    }
    let path = format!("{}{rel}", deps::as_prefix(&repo));
    let written = std::path::Path::new(&path)
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| deps::write_atomically(std::path::Path::new(&path), &bytes));
    if let Err(e) = written {
        return Err(Stopped::in_manifest(package, vec![cannot_write(&path, &e)]));
    }
    let mut entry = vec![
        ("version".to_string(), Json::String(version.to_string())),
        ("archive".to_string(), Json::String(rel)),
        ("sha256".to_string(), Json::String(sha256)),
    ];
    if let Some(t) = &manifest.toolchain {
        entry.push(("toolchain".to_string(), Json::String(t.to_string())));
    }
    entry.push((
        "edition".to_string(),
        Json::String(manifest.edition.clone()),
    ));
    let deps_json = manifest
        .dependencies
        .iter()
        .map(|d| {
            let range = match members.iter().find(|m| m.name == d.name) {
                Some(m) => caret_version(m.version.as_ref().expect("checked above")),
                None => d
                    .version
                    .as_ref()
                    .map_or("*", |(text, _)| text.as_str())
                    .to_string(),
            };
            (d.name.clone(), Json::String(range))
        })
        .collect();
    entry.push(("dependencies".to_string(), Json::Object(deps_json)));
    entry.push(("yanked".to_string(), Json::Bool(false)));
    entry.push(("published".to_string(), Json::String(published_time())));
    add_entry(&mut index, &p.name, Json::Object(entry));
    write_index(&index_path, &index)?;
    Ok(done)
}

/// A member of the workspace that the package depends on by its name (`workspace = true`).
struct MemberDependency {
    name: String,
    /// Its folder from the root
    dir: String,
    /// Its version now (`None` when its `puy.toml` has none)
    version: Option<Version>,
}

/// The members the package depends on by name, as written in its `[dependencies]`. Stops when
/// the `puy.toml` of one cannot be read or has errors.
fn member_dependencies(
    package: &Package,
    ws: &Workspace,
) -> Result<Vec<MemberDependency>, Stopped> {
    let doc = std::str::from_utf8(&package.bytes)
        .ok()
        .and_then(|s| puy_toml::parse(s).ok());
    let Some(deps) = doc.as_ref().and_then(|d| table(d, "dependencies")) else {
        return Ok(Vec::new());
    };
    let own = ws.member.map(|i| ws.members[i].dir.as_str());
    let mut out = Vec::new();
    for (name, item) in deps.iter() {
        let Value::Table(inner) = &item.value else {
            continue;
        };
        if inner.get("workspace").is_none() {
            continue;
        }
        let Some(m) = ws
            .members
            .iter()
            .find(|m| m.name.as_deref() == Some(name) && Some(m.dir.as_str()) != own)
        else {
            continue;
        };
        let path = format!("{}{}/puy.toml", ws.root, m.dir);
        let bytes = std::fs::read(&path).map_err(|e| {
            Stopped::in_manifest(
                package,
                vec![e2512(format!(
                    "cannot read `{path}`: {}",
                    puy_host::HostError::from_io(&e).fixed_text()
                ))],
            )
        })?;
        let (diagnostics, manifest) =
            crate::manifest::check_member(FileId(0), &bytes, &ws.context(&m.dir));
        if diagnostics.iter().any(Diagnostic::is_error) {
            let mut sources = SourceMap::new();
            sources.add(SourceFile::new(path, bytes));
            return Err(Stopped {
                diagnostics,
                sources,
            });
        }
        let version = manifest.and_then(|manifest| manifest.package?.version);
        out.push(MemberDependency {
            name: name.to_string(),
            dir: m.dir.clone(),
            version,
        });
    }
    Ok(out)
}

/// `^<version>` of a version (its build information left out, which a range does not take).
fn caret_version(v: &Version) -> String {
    let release = Version {
        build: Vec::new(),
        ..v.clone()
    };
    format!("^{release}")
}

/// The `puy.toml` of the archive of a member that takes values from its workspace
/// (`docs/spec/packages.md` 8.3).
fn rewritten_manifest(
    package: &Package,
    ws: &Workspace,
    members: &[MemberDependency],
) -> Result<String, Stopped> {
    let root_path = format!("{}puy.toml", ws.root);
    let root = std::fs::read(&root_path)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| {
            Stopped::in_manifest(package, vec![e2512(format!("cannot read `{root_path}`"))])
        })?;
    let src = std::str::from_utf8(&package.bytes).expect("a manifest without errors is UTF-8");
    let ranges: Vec<(String, String)> = members
        .iter()
        .filter_map(|m| Some((m.name.clone(), caret_version(m.version.as_ref()?))))
        .collect();
    let sources: Vec<String> = ws.table.sources.iter().map(|s| s.name.clone()).collect();
    archive_manifest(src, &root, &ranges, &sources).map_err(|e| {
        let span = Span::new(
            FileId(0),
            TextRange::new((e.range.start as u32).into(), (e.range.end as u32).into()),
        );
        Stopped::in_manifest(
            package,
            vec![
                e2513(format!("`puy publish` cannot rewrite `puy.toml`: {}", e.message))
                    .with_primary(span, "")
                    .with_note("`puy publish` writes the values taken from the workspace in the `puy.toml` of the archive; write each key there as `key = value` on a line of its own"),
            ],
        )
    })
}

/// The table `key` of `t`, if it is one.
fn table<'a>(t: &'a puy_toml::Table, key: &str) -> Option<&'a puy_toml::Table> {
    match t.get(key).map(|i| &i.value) {
        Some(Value::Table(t)) => Some(t),
        _ => None,
    }
}

/// The text `src` of the `puy.toml` of a member with the values it takes from its workspace
/// (`root`: the text of the `puy.toml` of the root) written in (`docs/spec/packages.md` 8.3):
/// the keys of `[package]` from `[workspace.package]`, a dependency on a member as the range of
/// `members` (its name and `^<version>`), and one on a row of `[workspace.dependencies]` as the
/// range of the row. A dependency that names a source of `[workspace.sources]` (`sources`) is
/// written as its range only, and the keys of `[workspace.warnings]` that `[warnings]` does not
/// have are added to it. The rest of the text stays as written.
fn archive_manifest(
    src: &str,
    root: &str,
    members: &[(String, String)],
    sources: &[String],
) -> Result<String, EditError> {
    let doc = puy_toml::parse(src).map_err(|e| EditError {
        range: e.offset..e.offset,
        message: e.message,
    })?;
    let root_doc = puy_toml::parse(root).map_err(|e| EditError {
        range: 0..0,
        message: e.message,
    })?;
    let ws = table(&root_doc, "workspace");
    let in_ws = |name: &str, key: &str| ws.and_then(|w| table(w, name)).and_then(|t| t.get(key));
    let takes = |item: &puy_toml::Item| matches!(&item.value, Value::Table(t) if t.get("workspace").is_some());
    // The range of a dependency written as a range or a table (`*` when it has none)
    let range_of = |item: &puy_toml::Item| {
        let range = match &item.value {
            Value::String(s) => Some(s.as_str()),
            Value::Table(t) => match t.get("version").map(|i| &i.value) {
                Some(Value::String(s)) => Some(s.as_str()),
                _ => None,
            },
            _ => None,
        };
        json_string(range.unwrap_or("*"))
    };
    // The edits (where, table, key, value), applied from the end of the text so that the
    // place of an error is one of `src`
    let mut edits: Vec<(usize, &str, String, String)> = Vec::new();
    let key_at = |t: &puy_toml::Table, k: &str| t.key_range(k).map_or(0, |r| r.start);
    if let Some(p) = table(&doc, "package") {
        for (key, item) in p.iter() {
            if takes(item)
                && let Some(value) = in_ws("package", key)
            {
                let value = edit::value_text(root, value.offset).to_string();
                edits.push((key_at(p, key), "package", key.to_string(), value));
            }
        }
    }
    if let Some(d) = table(&doc, "dependencies") {
        for (name, item) in d.iter() {
            let value = if takes(item) {
                match members.iter().find(|(n, _)| n == name) {
                    Some((_, range)) => json_string(range),
                    None => match in_ws("dependencies", name) {
                        Some(row) => range_of(row),
                        None => continue,
                    },
                }
            } else {
                let named = match &item.value {
                    Value::Table(t) => match t.get("source").map(|i| &i.value) {
                        Some(Value::String(s)) => sources.contains(s),
                        _ => false,
                    },
                    _ => false,
                };
                if !named {
                    continue;
                }
                range_of(item)
            };
            edits.push((key_at(d, name), "dependencies", name.to_string(), value));
        }
    }
    let own_warnings = table(&doc, "warnings");
    let warnings_at = doc.key_range("warnings").map_or(src.len(), |r| r.start);
    let ws_warnings = ws.and_then(|w| table(w, "warnings"));
    for (key, item) in ws_warnings.iter().flat_map(|t| t.iter()) {
        if own_warnings.is_none_or(|w| w.get(key).is_none()) {
            let value = edit::value_text(root, item.offset).to_string();
            edits.push((warnings_at, "warnings", key.to_string(), value));
        }
    }
    // Stable: the keys added to `[warnings]` keep the order of `[workspace.warnings]`
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = src.to_string();
    for (_, table, key, value) in edits {
        out = edit::set_entry(&out, table, &key, &value)?;
    }
    Ok(out)
}

/// A published package says its license (`docs/spec/packages.md` 11.2): `license` or
/// `license-file`, the file a file of the package, and the text of each `LicenseRef-` of the
/// expression in `license-file`.
fn check_license(package: &Package, p: &crate::manifest::Package) -> Result<(), Stopped> {
    if p.license.is_none() && p.license_file.is_none() {
        return Err(Stopped::in_manifest(
            package,
            vec![
                e2513("`puy publish` needs `license` or `license-file` in `[package]`")
                    .with_primary(key_span(package, &["package"]), "")
                    .with_note("add `license = \"MIT\"` or another SPDX license expression to `[package]`; a license that is not on the SPDX License List is written `LicenseRef-<name>`, with its text in the file of `license-file`"),
            ],
        ));
    }
    if let Some(file) = &p.license_file {
        let rel = normalize_path(file);
        let inside = !rel.is_empty()
            && !rel.starts_with('/')
            && rel.as_bytes().get(1) != Some(&b':')
            && rel != ".."
            && !rel.starts_with("../");
        let path = format!("{}{rel}", package.prefix);
        if !inside || !std::fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            return Err(Stopped::in_manifest(
                package,
                vec![
                    e2513(format!(
                        "`license-file` `{file}` is not a file of the package"
                    ))
                    .with_primary(key_span(package, &["package", "license-file"]), "")
                    .with_note("`license-file` is a path from the directory of `puy.toml`"),
                ],
            ));
        }
    }
    let refs = p.license.as_deref().map_or_else(Vec::new, |text| {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
            .filter(|w| w.starts_with("LicenseRef-"))
            .map(str::to_string)
            .collect()
    });
    if let Some(first) = refs.first()
        && p.license_file.is_none()
    {
        return Err(Stopped::in_manifest(
            package,
            vec![
                e2513(format!(
                    "`{first}` needs the text of the license in `license-file`"
                ))
                .with_primary(key_span(package, &["package", "license"]), "")
                .with_note("add `license-file = \"…\"` with the path of the file that has the text of the license"),
            ],
        ));
    }
    Ok(())
}

fn cannot_write(path: &str, e: &std::io::Error) -> Diagnostic {
    e2512(format!(
        "cannot write `{path}`: {}",
        puy_host::HostError::from_io(e).fixed_text()
    ))
}

/// Reads `index.json` of the repository: a new one when there is none (an error for `--yank`).
fn read_index(path: &str, must_exist: bool) -> Result<(Option<Vec<u8>>, Json), Stopped> {
    let stop = |d: Diagnostic| Stopped {
        diagnostics: vec![d],
        sources: SourceMap::new(),
    };
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !must_exist => {
            let index = Json::Object(vec![
                ("schema".to_string(), Json::Number("1".to_string())),
                ("packages".to_string(), Json::Object(Vec::new())),
            ]);
            return Ok((None, index));
        }
        Err(e) => {
            return Err(stop(e2512(format!(
                "cannot read `{path}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            ))));
        }
    };
    if let Err(why) = deps::parse_index(&bytes) {
        return Err(stop(e2512(format!("invalid `{path}`: {why}"))));
    }
    let text = std::str::from_utf8(&bytes).expect("a valid index is UTF-8");
    let index = crate::json::parse(text).expect("a valid index is JSON");
    Ok((Some(bytes), index))
}

fn write_text(index: &Json) -> Vec<u8> {
    index.pretty().into_bytes()
}

/// Writes `index.json` through a temporary file and a rename.
fn write_index(path: &str, index: &Json) -> Result<(), Stopped> {
    let p = std::path::Path::new(path);
    p.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| deps::write_atomically(p, &write_text(index)))
        .map_err(|e| Stopped {
            diagnostics: vec![cannot_write(path, &e)],
            sources: SourceMap::new(),
        })
}

/// The versions of `name` in the index (an array made when there is none, in name order).
fn versions<'a>(index: &'a mut Json, name: &str) -> &'a mut Vec<Json> {
    let packages = index
        .members_mut()
        .and_then(|m| m.iter_mut().find(|(k, _)| k == "packages"))
        .map(|(_, v)| v)
        .and_then(Json::members_mut)
        .expect("a valid index has `packages`");
    let at = match packages.iter().position(|(k, _)| k == name) {
        Some(at) => at,
        None => {
            let at = packages
                .iter()
                .position(|(k, _)| k.as_str() > name)
                .unwrap_or(packages.len());
            packages.insert(at, (name.to_string(), Json::Array(Vec::new())));
            at
        }
    };
    match &mut packages[at].1 {
        Json::Array(list) => list,
        _ => unreachable!("a valid index has arrays of versions"),
    }
}

fn add_entry(index: &mut Json, name: &str, entry: Json) {
    versions(index, name).push(entry);
}

fn find_entry<'a>(index: &'a mut Json, name: &str, version: &str) -> Option<&'a mut Json> {
    versions(index, name)
        .iter_mut()
        .find(|e| e.get("version").and_then(Json::as_str) == Some(version))
}

/// Sets the member `key` of an object, in place when it is there.
fn set_member(object: &mut Json, key: &str, value: Json) {
    let members = object.members_mut().expect("an entry is an object");
    match members.iter_mut().find(|(k, _)| k == key) {
        Some((_, v)) => *v = value,
        None => members.push((key.to_string(), value)),
    }
}

/// The time of publishing in RFC 3339 (UTC, to the second): `SOURCE_DATE_EPOCH` when it is set,
/// for reproducible repositories, else now.
fn published_time() -> String {
    let secs = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        });
    rfc3339(secs)
}

/// Seconds since 1970-01-01T00:00:00Z as `YYYY-MM-DDTHH:MM:SSZ` (the proleptic Gregorian
/// calendar).
fn rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Days to a civil date, counting eras of 400 years from 0000-03-01
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Compiles the units under `src/` (the tests left out) with the dependencies of the package;
/// their errors stop the publishing (`docs/spec/packages.md` 9.7).
fn check_units(package: &Package, manifest: &Manifest, opts: &Options) -> Result<(), Stopped> {
    let src = format!("{}src", package.prefix);
    let mut units = Vec::new();
    for rel in walk(&src).unwrap_or_default() {
        if puy_core::driver::unit_name_of(&rel).is_none() {
            continue;
        }
        let path = format!("{src}/{rel}");
        let bytes = std::fs::read(&path).map_err(|e| Stopped {
            diagnostics: vec![Diagnostic::new(
                Code::F(2),
                Severity::Error,
                format!(
                    "cannot read `{path}`: {}",
                    puy_host::HostError::from_io(&e).fixed_text()
                ),
                Stage::Driver,
            )],
            sources: SourceMap::new(),
        })?;
        units.push(TestSource {
            path,
            rel: Some(format!("src/{rel}")),
            bytes,
        });
    }
    if units.is_empty() {
        return Ok(());
    }
    let mut root = crate::manifest::find_package_root("<eval>").expect("the package was found");
    root.unit_prefix = package.loaded.unit_prefix();
    let mut files = package.loaded.files.clone();
    let deps_opts = crate::deps_options(opts);
    let ws = package.loaded.workspace.as_ref();
    let prepared = deps::prepare_for(&package.prefix, manifest, ws, &mut files, 0, &deps_opts)
        .map_err(|f| {
            let mut sources = SourceMap::new();
            for (shown, b) in &files {
                sources.add(SourceFile::new(shown.clone(), b.clone()));
            }
            Stopped {
                diagnostics: f.diagnostics,
                sources,
            }
        })?;
    root.packages = prepared.packages;
    root.dependencies = prepared.dependencies;
    let mut provider = prepared.provider;
    let mut co =
        crate::compile_options_for_package(Some(root), manifest.warnings.clone(), &[], opts);
    co.build.test = false;
    let out =
        puy_core::driver::compile_tests(units, Some(package.prefix.clone()), &mut provider, &co)
            .expect("the files under `src/` named as units are units");
    if out.diagnostics.iter().any(Diagnostic::is_error) {
        return Err(Stopped {
            diagnostics: out.diagnostics,
            sources: out.sources,
        });
    }
    // The warnings are shown, and do not stop it
    if opts.format == Format::Text && !out.diagnostics.is_empty() {
        output::emit_diagnostics(&out.diagnostics, &out.sources, opts, false, None);
    }
    Ok(())
}

/// The files under `dir` (paths from it with `/`, in name order), not following symbolic links
/// and leaving out `.git`. `None` when `dir` cannot be read.
fn walk(dir: &str) -> Option<Vec<String>> {
    fn go(base: &std::path::Path, rel: &str, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(base.join(rel)) else {
            return;
        };
        let mut names: Vec<(String, std::fs::FileType)> = entries
            .filter_map(Result::ok)
            .filter_map(|e| Some((e.file_name().into_string().ok()?, e.file_type().ok()?)))
            .collect();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, ty) in names {
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if ty.is_dir() {
                if name != ".git" {
                    go(base, &path, out);
                }
            } else if ty.is_file() {
                out.push(path);
            }
        }
    }
    let base = std::path::Path::new(if dir.is_empty() { "." } else { dir });
    base.is_dir().then(|| {
        let mut out = Vec::new();
        go(base, "", &mut out);
        out
    })
}

/// The symbolic links under `dir`, as `walk` leaves them out.
fn links(dir: &str) -> Vec<String> {
    fn go(base: &std::path::Path, rel: &str, links: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(base.join(rel)) else {
            return;
        };
        for e in entries.filter_map(Result::ok) {
            let (Ok(name), Ok(ty)) = (e.file_name().into_string(), e.file_type()) else {
                continue;
            };
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if ty.is_symlink() {
                links.push(path);
            } else if ty.is_dir() && name != ".git" {
                go(base, &path, links);
            }
        }
    }
    let mut out = Vec::new();
    go(
        std::path::Path::new(if dir.is_empty() { "." } else { dir }),
        "",
        &mut out,
    );
    out.sort();
    out
}

/// Whether the file `rel` (from the root) goes into the archive (`docs/spec/packages.md` 9.7).
fn selected(rel: &str, manifest: &Manifest) -> bool {
    if rel == "puy.toml" {
        return true;
    }
    let p = manifest.package.as_ref().expect("`[package]` is required");
    let top = !rel.contains('/');
    let by_default = rel.starts_with("src/")
        || (top && (rel.starts_with("README") || rel.starts_with("LICENSE")))
        || p.license_file
            .as_deref()
            .is_some_and(|f| normalize_path(f) == rel);
    let included = by_default || p.include.iter().any(|g| crate::glob::names(g, rel));
    let first = rel.split('/').next().unwrap_or("");
    let file = rel.rsplit('/').next().unwrap_or(rel);
    let is_test = file
        .len()
        .checked_sub("_test.pas".len())
        .and_then(|at| file.get(at..))
        .is_some_and(|s| s.eq_ignore_ascii_case("_test.pas"));
    // The files the package carries (`resources`; `docs/spec/packages.md` 10.1) go in wherever
    // they are, unless `exclude` leaves them out
    let resource =
        crate::resources::declared(&manifest.resources, rel) || translation(rel, manifest);
    let excluded = (matches!(first, "dist" | "bin" | "tests") && !top || is_test) && !resource
        || p.exclude.iter().any(|g| crate::glob::names(g, rel));
    (included || resource) && !excluded
}

/// Whether the file `rel` is a translation of `[translations]` (`docs/spec/packages.md` 10.4).
fn translation(rel: &str, manifest: &Manifest) -> bool {
    manifest
        .translations
        .as_deref()
        .is_some_and(|d| crate::resources::matches(&crate::resources::translations_pattern(d), rel))
}

/// A published package carries no translation that `puy i18n check` finds errors in
/// (`docs/spec/packages.md` 10.4).
fn check_translations(
    package: &Package,
    manifest: &Manifest,
    files: &[(String, Vec<u8>)],
) -> Result<(), Stopped> {
    let mut diags = Vec::new();
    for (rel, _) in files.iter().filter(|(rel, _)| translation(rel, manifest)) {
        let path = format!("{}{rel}", package.prefix);
        for (line, column, message) in crate::i18n::check::translation_errors(&path) {
            let place = if line == 0 {
                rel.clone()
            } else {
                format!("{rel}:{line}:{column}")
            };
            diags.push(
                e2512(format!(
                    "cannot publish the translation `{place}`: {message}"
                ))
                .with_primary(key_span(package, &["translations"]), "")
                .with_note("check the translations with `puy i18n check`"),
            );
        }
    }
    if diags.is_empty() {
        Ok(())
    } else {
        Err(Stopped::in_manifest(package, diags))
    }
}

/// The files of the archive with their bytes, in name order.
fn collect(package: &Package, manifest: &Manifest) -> Result<Vec<(String, Vec<u8>)>, Stopped> {
    let root = package.prefix.trim_end_matches('/');
    if let Some(link) = links(root).into_iter().find(|l| selected(l, manifest)) {
        return Err(Stopped::in_manifest(
            package,
            vec![e2512(format!(
                "cannot publish `{link}`: it is a symbolic link (an archive holds regular files only)"
            ))],
        ));
    }
    let mut out = Vec::new();
    for rel in walk(root).unwrap_or_default() {
        if !selected(&rel, manifest) {
            continue;
        }
        let path = format!("{}{rel}", package.prefix);
        let bytes = std::fs::read(&path).map_err(|e| {
            Stopped::in_manifest(
                package,
                vec![e2512(format!(
                    "cannot read `{path}`: {}",
                    puy_host::HostError::from_io(&e).fixed_text()
                ))],
            )
        })?;
        out.push((rel, bytes));
    }
    let total: usize = out.iter().map(|(_, b)| b.len()).sum();
    if total > archive::MAX_BYTES || out.len() > archive::MAX_FILES {
        return Err(Stopped::in_manifest(
            package,
            vec![e2512(format!(
                "the archive would hold {} files of {total} bytes, over the limits ({} files, {} bytes); leave files out with `exclude`",
                out.len(),
                archive::MAX_FILES,
                archive::MAX_BYTES
            ))],
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{archive_manifest, rfc3339};

    const ROOT: &str = "[workspace]\nmembers = [\"core\", \"cli\"]\n\n[workspace.package]\nversion = \"0.3.0\"\nedition = \"2027\"\nlicense = \"MIT\" # the license\nauthors = [\n  \"A\", # first\n  \"B\",\n]\n\n[workspace.dependencies]\n\"@acme/json\" = { version = \"^2.1\", source = \"team\" }\n\"@acme/text\" = \"^1.0\"\n\n[workspace.sources]\nteam = { path = \"../repo\" }\n\n[workspace.warnings]\nignored-directive = \"off\"\nunused-parameter = \"error\"\n";

    // The values taken from the workspace are written in their places; comments, blank lines
    // and the order of the keys stay.
    #[test]
    fn workspace_values_written_in_place() {
        let src = "[package]\nname = \"@acme/cli\" # the name\nversion.workspace = true\nedition = { workspace = true }\nlicense = { workspace = true }\nauthors.workspace = true\n\n# dependencies\n[dependencies]\n\"@acme/core\" = { workspace = true }\n\"@acme/json\".workspace = true\n\"@acme/text\" = { workspace = true }\n\"@acme/log\" = { version = \"^3\", source = \"team\" }\n\"@acme/zip\" = { version = \"^1\", source = \"other\" }\n";
        let members = [("@acme/core".to_string(), "^0.3.0".to_string())];
        let out = archive_manifest(src, ROOT, &members, &["team".to_string()]).expect("editable");
        assert_eq!(
            out,
            "[package]\nname = \"@acme/cli\" # the name\nversion = \"0.3.0\"\nedition = \"2027\"\nlicense = \"MIT\"\nauthors = [\n  \"A\", # first\n  \"B\",\n]\n\n# dependencies\n[dependencies]\n\"@acme/core\" = \"^0.3.0\"\n\"@acme/json\" = \"^2.1\"\n\"@acme/text\" = \"^1.0\"\n\"@acme/log\" = \"^3\"\n\"@acme/zip\" = { version = \"^1\", source = \"other\" }\n\n[warnings]\nignored-directive = \"off\"\nunused-parameter = \"error\"\n"
        );
    }

    // The keys of `[workspace.warnings]` go after those of the member's `[warnings]`, whose
    // values win.
    #[test]
    fn workspace_warnings_added_to_the_members() {
        let src = "[package]\nname = \"a\"\nversion = \"1.0.0\"\nedition = \"2027\"\n\n[warnings]\nunused-parameter = \"on\"\n\n[dependencies]\nb = { workspace = true }\n";
        let out = archive_manifest(src, ROOT, &[("b".to_string(), "^2.0.0".to_string())], &[])
            .expect("editable");
        assert_eq!(
            out,
            "[package]\nname = \"a\"\nversion = \"1.0.0\"\nedition = \"2027\"\n\n[warnings]\nunused-parameter = \"on\"\nignored-directive = \"off\"\n\n[dependencies]\nb = \"^2.0.0\"\n"
        );
    }

    // A value that is not written on a line of its own is refused at its key in the member's
    // text, even after the edits below it.
    #[test]
    fn unrewritable_forms_refused_at_their_key() {
        for (src, at) in [
            (
                "package = { name = \"a\", version = { workspace = true }, edition = \"2027\" }\n",
                0,
            ),
            (
                "[package]\nname = \"a\"\nedition = \"2027\"\n[package.version]\nworkspace = true\n[dependencies]\nb = { workspace = true }\n",
                47,
            ),
        ] {
            let e = archive_manifest(src, ROOT, &[("b".to_string(), "^1.0.0".to_string())], &[])
                .expect_err("not editable");
            assert_eq!(e.range.start, at, "{src:?}: {}", e.message);
        }
    }

    // Times are written in UTC to the second.
    #[test]
    fn times() {
        for (secs, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_796_731_200, "2026-12-08T12:00:00Z"),
        ] {
            assert_eq!(rfc3339(secs), text, "{secs}");
        }
    }
}
