//! `puy add` and `puy remove` (`docs/spec/packages.md` 9.5): `puy.toml` is rewritten as text
//! (`edit`), the dependencies are resolved again with the text that would be written, and only
//! when that succeeds are `puy.toml` and then `puy.lock` written.

use crate::args::{AddArgs, AddSource, Format, Options};
use crate::deps::{self, Prepared};
use crate::edit::{self, EditError};
use crate::manifest;
use crate::output;
use puy_core::diagnostics::json::json_string;
use puy_core::diagnostics::{self, Code, Diagnostic, Severity, Stage};
use puy_core::source::{FileId, SourceFile, SourceMap, Span, TextRange, normalize_path};
use std::collections::BTreeSet;

/// The package around the working directory: the path to write its `puy.toml` at, the path it
/// is shown with, and its bytes. `None` (after the usage error) when there is none.
pub(crate) struct Package {
    /// From the working directory to the root (`""` or ending with `/`)
    pub prefix: String,
    pub shown: String,
    pub bytes: Vec<u8>,
    pub loaded: manifest::Loaded,
}

impl Package {
    /// Finds the package around the working directory; the usage error of `command` when there
    /// is none.
    pub(crate) fn find(command: &str) -> Result<Package, u8> {
        Self::find_member(command, None)
    }

    /// [`Package::find`], or in a workspace the member `member` (its folder from the root) when
    /// it is given: at the root of a workspace, `member` is needed (`docs/spec/packages.md` 8.3).
    fn find_member(command: &str, member: Option<&str>) -> Result<Package, u8> {
        let usage = |message: &str| {
            eprintln!("{}", crate::args::usage_text(Some(command), message));
            Err(2)
        };
        let (Some(loaded), Some(root)) = (
            manifest::load_package(),
            manifest::find_package_root("<eval>"),
        ) else {
            return usage("no package (`puy.toml`) was found");
        };
        let mut prefix = puy_core::driver::root_prefix("", root.levels);
        let mut loaded = loaded;
        match (loaded.workspace.clone(), member) {
            (None, Some(_)) => return usage("`--member` needs a workspace"),
            (None, None) => {}
            (Some(ws), _) => {
                let members = || {
                    ws.members
                        .iter()
                        .map(|m| format!("`{}`", m.dir))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let i = match member {
                    Some(dir) => match ws.member_at(&normalize_path(dir)) {
                        Some(i) => i,
                        None => {
                            return usage(&format!(
                                "the workspace has no member `{dir}`; its members are {}",
                                members()
                            ));
                        }
                    },
                    None => match ws.member {
                        Some(i) => i,
                        None => {
                            return usage(&format!(
                                "at the root of a workspace, name the member to change with `--member` ({})",
                                members()
                            ));
                        }
                    },
                };
                if ws.member != Some(i) {
                    prefix = ws.member_root(i);
                    let Some(l) = manifest::load_package_at(&prefix) else {
                        return usage(&format!("cannot read `{prefix}puy.toml`"));
                    };
                    loaded = l;
                }
            }
        }
        let (shown, bytes) = loaded.files[0].clone();
        Ok(Package {
            prefix,
            shown,
            bytes,
            loaded,
        })
    }

    pub(crate) fn path(&self) -> String {
        format!("{}puy.toml", self.prefix)
    }

    /// How the messages name its `puy.toml`: with its path in a workspace, where there are more.
    fn file(&self) -> String {
        if self.loaded.workspace.is_some() {
            self.shown.clone()
        } else {
            "puy.toml".to_string()
        }
    }

    /// The member's folder in its workspace, when the package is a member of one.
    fn member_dir(&self) -> Option<(&manifest::Workspace, String)> {
        let ws = self.loaded.workspace.as_ref()?;
        Some((ws, ws.members[ws.member?].dir.clone()))
    }
}

/// What failed: the diagnostics, the files they point into (the text of `puy.toml` that would
/// be written first) and the derivation of a conflict.
struct Failed {
    diagnostics: Vec<Diagnostic>,
    files: Vec<(String, Vec<u8>)>,
    conflict: Option<String>,
}

/// Checks the text `text` of `puy.toml` and resolves its dependencies (the lock file is left to
/// the caller).
fn resolve(
    package: &Package,
    text: &str,
    upgrade: deps::Upgrade,
    fetch: bool,
    opts: &Options,
) -> Result<Prepared, Failed> {
    let mut files = vec![(package.shown.clone(), text.as_bytes().to_vec())];
    let member = package.member_dir();
    // A member is checked with its workspace, whose `puy.toml` is the next file
    let (diagnostics, m) = match &member {
        Some((ws, dir)) => {
            files.push(package.loaded.files[1].clone());
            manifest::check_member(FileId(0), text.as_bytes(), &ws.context(dir))
        }
        None => manifest::check_manifest(FileId(0), text.as_bytes()),
    };
    if diagnostics.iter().any(Diagnostic::is_error) {
        return Err(Failed {
            diagnostics,
            files,
            conflict: None,
        });
    }
    let m = m.expect("a manifest without errors was read");
    let deps_opts = deps::Options {
        locked: false,
        upgrade,
        always_write: true,
        fetch,
        dependency_warnings: false,
        report: fetch && opts.format == Format::Text,
        defer_lock: true,
        refresh: true,
        offline: opts.offline || crate::config::offline_by_environment(),
        member_text: member
            .as_ref()
            .map(|(_, dir)| (dir.clone(), text.as_bytes().to_vec())),
    };
    // A workspace resolves into the `puy.lock` of its root (`docs/spec/packages.md` 8.3)
    let ws = member.map(|(ws, _)| ws);
    deps::prepare_for(&package.prefix, &m, ws, &mut files, 0, &deps_opts).map_err(|f| Failed {
        diagnostics: f.diagnostics,
        files,
        conflict: f.conflict,
    })
}

/// An E2513 for a form of `puy.toml` the command cannot rewrite by lines.
fn edit_error(e: EditError, command: &str) -> Diagnostic {
    let range = TextRange::new((e.range.start as u32).into(), (e.range.end as u32).into());
    Diagnostic::new(
        Code::E(2513),
        Severity::Error,
        format!("`puy {command}` cannot rewrite `puy.toml`: {}", e.message),
        Stage::Driver,
    )
    .with_primary(Span::new(FileId(0), range), "")
    .with_note("write each dependency as `name = …` on a line of its own under `[dependencies]`, or edit `puy.toml` by hand")
}

/// Reports the result and gives the exit code: the diagnostics, then the message of what was
/// done (text), or the JSON of `docs/spec/packages.md` 9.4.
fn finish(
    command: &str,
    result: Result<(Prepared, String), Failed>,
    package: &Package,
    opts: &Options,
) -> u8 {
    let (prepared, done, failed) = match result {
        Ok((p, done)) => (Some(p), Some(done), None),
        Err(f) => (None, None, Some(f)),
    };
    let (diags, files, conflict) = match &failed {
        Some(f) => (
            f.diagnostics.as_slice(),
            f.files.clone(),
            f.conflict.clone(),
        ),
        None => (
            &[][..],
            vec![(package.shown.clone(), package.bytes.clone())],
            None,
        ),
    };
    let mut sources = SourceMap::new();
    for (shown, b) in files {
        sources.add(SourceFile::new(shown, b));
    }
    match opts.format {
        Format::Json => println!(
            "{}",
            deps::result_json(
                command,
                prepared.as_ref(),
                conflict.as_deref(),
                &diagnostics::json::diagnostics_json(diags, &sources),
            )
        ),
        Format::Text => {
            output::emit_diagnostics(diags, &sources, opts, false, None);
            if let (Some(p), Some(done)) = (&prepared, &done) {
                eprintln!("{done}");
                let n = p.locked.len();
                eprintln!(
                    "resolved {n} package{} in `{}`",
                    if n == 1 { "" } else { "s" },
                    deps::LOCK_FILE
                );
            }
        }
    }
    if prepared.is_some() { 0 } else { 1 }
}

/// Writes `puy.toml`, then the lock file when it changed.
fn write(package: &Package, text: &str, prepared: &Prepared) -> Result<(), Failed> {
    let fail = |d: Diagnostic| Failed {
        diagnostics: vec![d],
        files: vec![(package.shown.clone(), text.as_bytes().to_vec())],
        conflict: None,
    };
    let path = package.path();
    deps::write_atomically(std::path::Path::new(&path), text.as_bytes()).map_err(|e| {
        fail(Diagnostic::new(
            Code::F(2),
            Severity::Error,
            format!(
                "cannot write `{path}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            ),
            Stage::Driver,
        ))
    })?;
    if let Some((lock, lock_text)) = &prepared.lock {
        deps::write_lock(lock, lock_text).map_err(|d| fail(*d))?;
    }
    Ok(())
}

/// The value of the dependency as TOML text.
fn value_text(range: Option<&str>, source: &AddSource) -> String {
    let mut fields = Vec::new();
    if let Some(r) = range {
        fields.push(("version", r));
    }
    match source {
        AddSource::Default => {
            return json_string(range.expect("a dependency of the default source has a range"));
        }
        AddSource::Path(p) => fields.push(("path", p)),
        AddSource::Named(s) => fields.push(("source", s)),
        AddSource::Git { url, reference } => {
            fields.push(("git", url));
            if let Some((option, value)) = reference {
                fields.push((option.trim_start_matches('-'), value));
            }
        }
    }
    let inner: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{k} = {}", json_string(v)))
        .collect();
    format!("{{ {} }}", inner.join(", "))
}

/// `puy add` (`docs/spec/packages.md` 9.5).
pub fn add(args: &AddArgs, opts: &Options) -> u8 {
    let package = match Package::find_member("add", args.member.as_deref()) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let result = add_to(&package, args, opts);
    finish("add", result, &package, opts)
}

fn add_to(package: &Package, args: &AddArgs, opts: &Options) -> Result<(Prepared, String), Failed> {
    let original = check_original(package)?;
    let had = original.dependencies.iter().any(|d| d.name == args.name);
    let src = std::str::from_utf8(&package.bytes).expect("a manifest without errors is UTF-8");
    let edited = |range: Option<&str>| {
        edit::set_dependency(src, &args.name, &value_text(range, &args.source)).map_err(|e| {
            Failed {
                diagnostics: vec![edit_error(e, "add")],
                files: vec![(package.shown.clone(), package.bytes.clone())],
                conflict: None,
            }
        })
    };
    // A member of the workspace, or a row of `[workspace.dependencies]`, named alone is taken
    // from the workspace (`docs/spec/packages.md` 8.3)
    if args.range.is_none()
        && args.source == AddSource::Default
        && let Some((ws, _)) = package.member_dir()
        && (ws
            .members
            .iter()
            .any(|m| m.name.as_deref() == Some(&args.name))
            || ws.table.dependencies.iter().any(|d| d.name == args.name))
    {
        let value = "{ workspace = true }";
        let text = edit::set_dependency(src, &args.name, value).map_err(|e| Failed {
            diagnostics: vec![edit_error(e, "add")],
            files: vec![(package.shown.clone(), package.bytes.clone())],
            conflict: None,
        })?;
        let prepared = resolve(package, &text, deps::Upgrade::None, true, opts)?;
        write(package, &text, &prepared)?;
        let line = format!("{} = {value}", edit::key_text(&args.name));
        let verb = if had { "updated" } else { "added" };
        return Ok((prepared, format!("{verb} `{line}` in `{}`", package.file())));
    }
    // Without a range, the newest version of the range `*` decides it: `^MAJOR.MINOR`
    // (`^0.MINOR.PATCH` for `0.x`), as Cargo writes it
    let range = match (&args.range, &args.source) {
        (Some(r), _) => Some(r.clone()),
        (None, AddSource::Path(_) | AddSource::Git { .. }) => None,
        (None, _) => {
            let probe = edited(Some("*"))?;
            let upgrade = deps::Upgrade::Only(BTreeSet::from([args.name.clone()]));
            let p = resolve(package, &probe, upgrade, false, opts)?;
            let v = &p
                .locked
                .iter()
                .find(|l| l.name == args.name)
                .expect("the dependency is resolved")
                .version;
            Some(deps::caret(v))
        }
    };
    let text = edited(range.as_deref())?;
    let prepared = resolve(package, &text, deps::Upgrade::None, true, opts)?;
    write(package, &text, &prepared)?;
    let line = format!(
        "{} = {}",
        edit::key_text(&args.name),
        value_text(range.as_deref(), &args.source)
    );
    let verb = if had { "updated" } else { "added" };
    Ok((prepared, format!("{verb} `{line}` in `{}`", package.file())))
}

/// The manifest of the package as it is, or its errors (nothing is rewritten in a `puy.toml`
/// with errors).
fn check_original(package: &Package) -> Result<&manifest::Manifest, Failed> {
    if package.loaded.diagnostics.iter().any(Diagnostic::is_error) {
        return Err(Failed {
            diagnostics: package.loaded.diagnostics.clone(),
            files: package.loaded.files.clone(),
            conflict: None,
        });
    }
    Ok(package
        .loaded
        .manifest
        .as_ref()
        .expect("a manifest without errors"))
}

/// `puy remove` (`docs/spec/packages.md` 9.5).
pub fn remove(name: &str, member: Option<&str>, opts: &Options) -> u8 {
    let package = match Package::find_member("remove", member) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if let Some(m) = &package.loaded.manifest
        && !m.dependencies.iter().any(|d| d.name == name)
    {
        eprintln!(
            "{}",
            crate::args::usage_text(
                Some("remove"),
                &format!("`{name}` is not in `[dependencies]` of `{}`", package.shown)
            )
        );
        return 2;
    }
    let result = remove_from(&package, name, opts);
    finish("remove", result, &package, opts)
}

fn remove_from(
    package: &Package,
    name: &str,
    opts: &Options,
) -> Result<(Prepared, String), Failed> {
    check_original(package)?;
    let src = std::str::from_utf8(&package.bytes).expect("a manifest without errors is UTF-8");
    let text = match edit::remove_dependency(src, name) {
        Ok(text) => text.expect("`remove` checked that it is a dependency"),
        Err(e) => {
            return Err(Failed {
                diagnostics: vec![edit_error(e, "remove")],
                files: vec![(package.shown.clone(), package.bytes.clone())],
                conflict: None,
            });
        }
    };
    let prepared = resolve(package, &text, deps::Upgrade::None, false, opts)?;
    write(package, &text, &prepared)?;
    Ok((
        prepared,
        format!("removed `{name}` from `{}`", package.file()),
    ))
}
