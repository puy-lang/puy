//! The files a program carries (`resources`; `docs/spec/build.md` chapter 5): which files the
//! patterns name, the warning of a pattern that names none (W0039), and the disk `Puy.Resources`
//! reads for `puy run` and `puy test`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::directives::WarnState;
use puy_host::{HostError, ResourceInfo, Resources};

use crate::manifest::ResourceGlob;

/// The places at the root of a package that no file comes from: the sources of the units, the
/// built programs, and the manifest and its lock file (`docs/spec/build.md` 5.1).
fn forbidden_place(first: &str, only: bool) -> Option<&'static str> {
    match first {
        "src" => Some("the files under `src/` are the sources of the units"),
        "dist" => Some("the files under `dist/` are the built programs"),
        "puy.toml" | "puy.lock" if only => Some("`puy.toml` and `puy.lock` are not resources"),
        _ => None,
    }
}

/// Why `pattern` (a pattern of `puy.toml`: `crate::glob::problem`) cannot be a pattern of
/// `resources`: the fixed parts it starts with (before a part with `*` or `?`) name a place no
/// file comes from. A wider pattern (`**`) leaves those places out without an error.
pub fn forbidden(pattern: &str) -> Option<&'static str> {
    let parts: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
    let fixed = parts.iter().take_while(|p| !is_wild(p)).count();
    if fixed == 0 {
        return None;
    }
    forbidden_place(parts[0], fixed == parts.len() && parts.len() == 1)
}

/// Whether a part of a pattern has a wildcard.
fn is_wild(part: &str) -> bool {
    part.contains(['*', '?'])
}

/// Whether the file `rel` (from the root) can be one of the files: not in a place no file comes
/// from.
fn allowed(rel: &str) -> bool {
    let mut parts = rel.split('/');
    let first = parts.next().unwrap_or("");
    forbidden_place(first, parts.next().is_none()).is_none()
}

/// Whether `pattern` names the file `rel` (`docs/spec/build.md` 5.1): it matches the path, or a
/// directory the file is under, and the wildcards do not match names that start with `.`.
pub fn matches(pattern: &str, rel: &str) -> bool {
    crate::glob::names_with(pattern, rel, false)
}

/// Whether the file `rel` (from the root of a package) is one that the patterns `globs` of
/// `resources` name.
pub fn declared(globs: &[ResourceGlob], rel: &str) -> bool {
    allowed(rel) && globs.iter().any(|g| matches(&g.pattern, rel))
}

/// The files under `root` that `patterns` name, in name order (from the root, with `/`): a
/// regular file (or a link to one) that is inside the root once its links are resolved, and not
/// in a place no file comes from. Each pattern is walked from the directory its fixed parts
/// name (the names that start with `.` only when it writes one), and also gives whether it named
/// some file.
fn walk(root: &Path, patterns: &[String]) -> (BTreeSet<String>, Vec<bool>) {
    let real_root = std::fs::canonicalize(root).ok();
    let mut out = BTreeSet::new();
    let mut found = Vec::with_capacity(patterns.len());
    for pattern in patterns {
        let parts: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
        let fixed = parts.iter().take_while(|p| !is_wild(p)).count();
        let start = parts[..fixed].join("/");
        // The names that start with `.` are walked only for a pattern that writes one
        let hidden = parts[fixed..].iter().any(|p| p.starts_with('.'));
        let mut any = false;
        let mut seen = BTreeSet::new();
        visit(
            root,
            real_root.as_deref(),
            &start,
            hidden,
            &mut seen,
            &mut |rel| {
                if allowed(rel) && matches(pattern, rel) {
                    any = true;
                    out.insert(rel.to_string());
                }
            },
        );
        found.push(any);
    }
    (out, found)
}

/// Calls `f` with each regular file under the directory `rel` of `root` (or `rel` itself, when
/// it is a file) that stays inside the root once its links are resolved. A directory is visited
/// once (`seen`: their real paths), so that a link cannot make a loop.
fn visit(
    root: &Path,
    real_root: Option<&Path>,
    rel: &str,
    hidden: bool,
    seen: &mut BTreeSet<PathBuf>,
    f: &mut dyn FnMut(&str),
) {
    let path = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let Ok(real) = std::fs::canonicalize(&path) else {
        return;
    };
    if real_root.is_none_or(|r| !real.starts_with(r)) {
        return;
    }
    let Ok(meta) = std::fs::metadata(&real) else {
        return;
    };
    if meta.is_file() {
        if !rel.is_empty() {
            f(rel);
        }
        return;
    }
    if !meta.is_dir() || !seen.insert(real) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&path) else {
        return;
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    for name in names {
        let child = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        // The places no file comes from are not walked
        if (rel.is_empty() && !allowed(&format!("{child}/x"))) || (!hidden && name.starts_with('.'))
        {
            continue;
        }
        visit(root, real_root, &child, hidden, seen, f);
    }
}

/// The folder at the root of the program's package whose files replace those of its dependency
/// packages (`docs/spec/packages.md` 10.3).
pub const OVERRIDES: &str = "overrides";

/// Where the files of a program are: the root of its package (or the directory of a script), the
/// patterns that name them, the name of the package, and the dependency packages with theirs.
#[derive(Debug, Clone)]
pub struct Plan {
    /// The root, absolute.
    pub root: PathBuf,
    pub globs: Vec<ResourceGlob>,
    /// The patterns of `resources-gzip` (`docs/spec/build.md` 5.5): which of the files a build
    /// keeps as gzip (a build only: `puy` for WASI does not build).
    #[cfg_attr(target_os = "wasi", allow(dead_code))]
    pub gzip: Vec<String>,
    /// The name of the package (empty for a script or a package without a name).
    pub package: String,
    /// The patterns are in inline metadata (else in `puy.toml`).
    pub inline: bool,
    /// The dependency packages by their numbers from 1 (`PackageRoot::packages`), with their
    /// files (`docs/spec/packages.md` 10.1).
    pub dependencies: Vec<Dependency>,
    /// The folder of `[translations]` of the program's package (`docs/spec/packages.md` 10.4).
    pub translations: Option<String>,
    /// For a member of a workspace: the root of the workspace, whose `overrides/` replaces the
    /// files its member's does not, and every package of the workspace, against which its
    /// `overrides/` is checked (`docs/spec/packages.md` 10.3).
    pub workspace: Option<(PathBuf, Vec<Dependency>)>,
}

/// The pattern of the translations of a package that writes `[translations]` with the folder
/// `dir` (`docs/spec/packages.md` 10.4): its files with the extension `.po` directly in the
/// folder are among its files without being written in `resources`.
pub fn translations_pattern(dir: &str) -> String {
    format!("{dir}/*.po")
}

/// The patterns `patterns` with that of the translations in `dir`, if any.
fn with_translations(mut patterns: Vec<String>, dir: Option<&str>) -> Vec<String> {
    if let Some(dir) = dir {
        patterns.push(translations_pattern(dir));
    }
    patterns
}

/// A dependency package and its files (`docs/spec/packages.md` 10.1).
#[derive(Debug, Clone)]
pub struct Dependency {
    /// Its name (`@acme/tz`).
    pub name: String,
    /// The folder of its `[translations]` (`docs/spec/packages.md` 10.4).
    pub translations: Option<String>,
    /// The patterns of `resources-gzip` of its `[package]` (`docs/spec/build.md` 5.5).
    #[cfg_attr(target_os = "wasi", allow(dead_code))]
    pub gzip: Vec<String>,
    files: Store,
}

/// A file to embed and how to keep it (`docs/spec/build.md` 5.5): the list a build makes of the
/// files before it puts them in section 7, so that a step between the two can change it.
#[cfg(not(target_os = "wasi"))]
#[derive(Debug, Clone)]
pub struct Planned {
    /// The number of its package (0: the program's).
    pub package: u32,
    pub name: String,
    pub bytes: Vec<u8>,
    /// Whether to keep it as gzip (if the gzip bytes are small enough).
    pub gzip: bool,
}

/// Whether a build keeps the file `name` of a package as gzip: the patterns `gzip` of the
/// package name it, and it is not one of its translations (`translations`), which the runtime
/// reads as they are when the program starts.
#[cfg(not(target_os = "wasi"))]
fn wants_gzip(gzip: &[String], translations: Option<&str>, name: &str) -> bool {
    gzip.iter().any(|g| matches(g, name))
        && !translations.is_some_and(|dir| matches(&translations_pattern(dir), name))
}

/// Where the files of a package are.
#[derive(Debug, Clone)]
enum Store {
    /// On the disk: the program's package, a path dependency.
    Disk(DiskFiles),
    /// In an archive of the cache: the files its patterns name, by name.
    Archive(std::sync::Arc<BTreeMap<String, Vec<u8>>>),
}

/// The files of a package on the disk: those under its root that its patterns name.
#[derive(Debug, Clone)]
struct DiskFiles {
    /// The root, absolute.
    root: PathBuf,
    patterns: Vec<String>,
    /// Where the patterns are written, for the message of a file they do not name.
    place: String,
}

/// The dependency packages `packages` with their files: a path dependency's on the disk under its
/// root, a fetched one's in its archive in `provider` (`docs/spec/packages.md` 10.1). Each names
/// its files with `resources` of `[package]` in its own `puy.toml`.
fn dependencies_of(
    packages: &[puy_core::driver::DependencyPackage],
    provider: &crate::deps::PackageProvider,
) -> Vec<Dependency> {
    packages
        .iter()
        .map(|p| {
            let name = p.prefix.package.clone();
            let translations;
            let gzip;
            let files = match provider.files_of(&p.root) {
                Some(archive) => {
                    let manifest = archive.files.get("puy.toml");
                    translations =
                        manifest.and_then(|b| crate::manifest::dependency_translations(b));
                    gzip = manifest
                        .map(|b| crate::manifest::dependency_resources_gzip(b))
                        .unwrap_or_default();
                    let patterns = with_translations(
                        manifest
                            .map(|b| crate::manifest::dependency_resources(b))
                            .unwrap_or_default(),
                        translations.as_deref(),
                    );
                    Store::Archive(std::sync::Arc::new(
                        archive
                            .files
                            .iter()
                            .filter(|(n, _)| allowed(n) && patterns.iter().any(|g| matches(g, n)))
                            .map(|(n, b)| (n.clone(), b.clone()))
                            .collect(),
                    ))
                }
                None => {
                    let root =
                        std::fs::canonicalize(&p.root).unwrap_or_else(|_| PathBuf::from(&p.root));
                    let manifest = std::fs::read(root.join("puy.toml")).ok();
                    translations = manifest
                        .as_deref()
                        .and_then(crate::manifest::dependency_translations);
                    gzip = manifest
                        .as_deref()
                        .map(crate::manifest::dependency_resources_gzip)
                        .unwrap_or_default();
                    let patterns = with_translations(
                        manifest
                            .map(|b| crate::manifest::dependency_resources(&b))
                            .unwrap_or_default(),
                        translations.as_deref(),
                    );
                    Store::Disk(DiskFiles {
                        root,
                        patterns,
                        place: format!("the `puy.toml` of `{name}`"),
                    })
                }
            };
            Dependency {
                name,
                translations,
                gzip,
                files,
            }
        })
        .collect()
}

impl Plan {
    /// The plan of the root `prefix` (empty, or ending with `/`) whose manifest is `m`: the
    /// patterns of `resources` of the program `program` (`Manifest::resources_of`). `None` when
    /// the root cannot be found.
    pub fn new(
        prefix: &str,
        m: &crate::manifest::Manifest,
        program: Option<&str>,
        inline: bool,
    ) -> Option<Plan> {
        let dir = if prefix.is_empty() { "." } else { prefix };
        Some(Plan {
            root: std::fs::canonicalize(dir).ok()?,
            globs: m.resources_of(program),
            gzip: m
                .resources_gzip_of(program)
                .into_iter()
                .map(|g| g.pattern)
                .collect(),
            package: m
                .package
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            inline,
            dependencies: Vec::new(),
            translations: if inline { None } else { m.translations.clone() },
            workspace: None,
        })
    }

    /// The plan with the dependency packages `packages` (numbered from 1): the files of a path
    /// dependency are on the disk under its root, those of a fetched one in its archive in
    /// `provider` (`docs/spec/packages.md` 10.1). Each names its files with `resources` of
    /// `[package]` in its own `puy.toml`.
    pub fn with_dependencies(
        mut self,
        packages: &[puy_core::driver::DependencyPackage],
        provider: &crate::deps::PackageProvider,
    ) -> Plan {
        self.dependencies = dependencies_of(packages, provider);
        self
    }

    /// The plan of a member of the workspace whose root is `root` (from the working directory)
    /// and whose packages are `all` (`docs/spec/packages.md` 10.3).
    pub fn with_workspace(
        mut self,
        root: &str,
        all: &[puy_core::driver::DependencyPackage],
        provider: &crate::deps::PackageProvider,
    ) -> Plan {
        let dir = if root.is_empty() { "." } else { root };
        if let Ok(root) = std::fs::canonicalize(dir) {
            self.workspace = Some((root, dependencies_of(all, provider)));
        }
        self
    }

    /// The patterns as text.
    fn patterns(&self) -> Vec<String> {
        self.globs.iter().map(|g| g.pattern.clone()).collect()
    }

    /// The files of the program's own package on the disk.
    fn own(&self) -> DiskFiles {
        DiskFiles {
            root: self.root.clone(),
            patterns: with_translations(self.patterns(), self.translations.as_deref()),
            place: if self.inline {
                "the inline metadata".to_string()
            } else {
                "`puy.toml`".to_string()
            },
        }
    }

    /// The file of `overrides/` that replaces the file `name` of `dep`
    /// (`docs/spec/packages.md` 10.3): only a package (not a script) replaces files, and only
    /// those `dep` has.
    fn replacement(&self, dep: &Dependency, name: &str) -> Option<PathBuf> {
        if self.inline || name.is_empty() || !dep.files.has(name) {
            return None;
        }
        let rel = format!("{OVERRIDES}/{}/{name}", dep.name);
        // The member's own, then the workspace root's
        self.own().file(&rel).or_else(|| {
            let (root, _) = self.workspace.as_ref()?;
            let ws = DiskFiles {
                root: root.clone(),
                patterns: Vec::new(),
                place: String::new(),
            };
            ws.file(&rel)
        })
    }

    /// The files to embed (`docs/spec/build.md` 5.4) with the numbers of their packages and
    /// whether to keep them as gzip (5.5): the program's own (0), then each dependency's, the
    /// files of `overrides/` in place of those they replace (kept as the dependency's patterns
    /// say for the name). The error is the name of a file that cannot be read (a dependency's
    /// after its package's name) and why.
    #[cfg(not(target_os = "wasi"))]
    pub fn contents(&self) -> Result<Vec<Planned>, (String, HostError)> {
        let mut out = Vec::new();
        let own = self.own();
        for name in own.all() {
            let bytes = std::fs::read(self.root.join(&name))
                .map_err(|e| (name.clone(), HostError::from_io(&e)))?;
            out.push(Planned {
                package: 0,
                gzip: wants_gzip(&self.gzip, self.translations.as_deref(), &name),
                name,
                bytes,
            });
        }
        for (k, dep) in self.dependencies.iter().enumerate() {
            let number = k as u32 + 1;
            // The names come from walking the directories once: they are read without checking
            // each again (which reads a directory for each part of each name)
            let replaced = self.replacements(&self.root, dep);
            let ws_replaced = match &self.workspace {
                Some((root, _)) => self.replacements(root, dep),
                None => BTreeSet::new(),
            };
            for name in dep.files.names() {
                let shown = || format!("{}/{name}", dep.name);
                let read = |path: PathBuf| {
                    std::fs::read(path).map_err(|e| (shown(), HostError::from_io(&e)))
                };
                let rel = format!("{OVERRIDES}/{}/{name}", dep.name);
                let bytes = if replaced.contains(&name) {
                    read(self.root.join(rel))?
                } else if let (true, Some((root, _))) =
                    (ws_replaced.contains(&name), &self.workspace)
                {
                    read(root.join(rel))?
                } else {
                    match &dep.files {
                        Store::Disk(d) => read(d.root.join(&name))?,
                        Store::Archive(a) => a[&name].clone(),
                    }
                };
                out.push(Planned {
                    package: number,
                    gzip: wants_gzip(&dep.gzip, dep.translations.as_deref(), &name),
                    name,
                    bytes,
                });
            }
        }
        Ok(out)
    }

    /// The names of the files under `overrides/<name of dep>/` (each regular, inside the root and
    /// spelled as on the disk, as walking finds them), whether or not they replace a file of
    /// `dep`. None for a script.
    #[cfg(not(target_os = "wasi"))]
    fn replacements(&self, root: &Path, dep: &Dependency) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        if self.inline {
            return out;
        }
        let base = format!("{OVERRIDES}/{}", dep.name);
        let real_root = std::fs::canonicalize(root).ok();
        visit(
            root,
            real_root.as_deref(),
            &base,
            true,
            &mut BTreeSet::new(),
            &mut |rel| {
                if let Some(name) = rel.strip_prefix(&base).and_then(|r| r.strip_prefix('/')) {
                    out.insert(name.to_string());
                }
            },
        );
        out
    }

    /// W0039 for each pattern that names no file, unless `[warnings]` turns it off (`state`).
    pub fn unmatched(&self, state: Option<WarnState>) -> Vec<Diagnostic> {
        if state == Some(WarnState::Off) {
            return Vec::new();
        }
        let (_, found) = walk(&self.root, &self.patterns());
        self.globs
            .iter()
            .zip(found)
            .filter(|(_, found)| !found)
            .map(|(g, _)| {
                let mut d = Diagnostic::new(
                    Code::W(39),
                    severity(state),
                    format!("the pattern `{}` of `resources` names no file", g.pattern),
                    Stage::Driver,
                )
                .with_primary(g.span, "");
                if !self.inline && state != Some(WarnState::Error) {
                    d = d.with_note(
                        "disable with `unmatched-resource-glob = \"off\"` in `[warnings]`",
                    );
                }
                d
            })
            .collect()
    }

    /// W0037 for each file of `overrides/` that replaces no file of a dependency package, and
    /// each folder there that is not a dependency package (`docs/spec/packages.md` 10.3), unless
    /// `[warnings]` turns it off (`state`). A name that starts with `.` (`.DS_Store`, `.gitkeep`)
    /// is left alone when it replaces nothing.
    pub fn unmatched_overrides(&self, state: Option<WarnState>) -> Vec<Diagnostic> {
        if self.inline || state == Some(WarnState::Off) {
            return Vec::new();
        }
        let mut out = unmatched_in(&self.root, &self.dependencies, state, "");
        // The workspace root's: against every package of the workspace, since it replaces the
        // files of any member's dependency (`docs/spec/packages.md` 10.3)
        if let Some((root, all)) = &self.workspace {
            out.extend(unmatched_in(root, all, state, " of the workspace"));
        }
        if state != Some(WarnState::Error) {
            for d in &mut out {
                d.notes.push(
                    "disable with `unmatched-resource-override = \"off\"` in `[warnings]`"
                        .to_string(),
                );
            }
        }
        out
    }

    /// The translations of the program's package (`docs/spec/packages.md` 10.4), from its root and
    /// in name order: the files of the pattern of `[translations]`, found as the package's files
    /// are (so the same files as the package carries).
    pub fn translation_files(&self) -> Vec<String> {
        match &self.translations {
            Some(dir) => walk(&self.root, &[translations_pattern(dir)])
                .0
                .into_iter()
                .collect(),
            None => Vec::new(),
        }
    }

    /// The folders of the translations by package number (`Resources::translations`).
    pub fn translation_dirs(&self) -> Vec<(u32, String)> {
        let own = self.translations.iter().map(|d| (0, d.clone()));
        let deps = self
            .dependencies
            .iter()
            .enumerate()
            .filter_map(|(k, d)| d.translations.as_ref().map(|t| (k as u32 + 1, t.clone())));
        own.chain(deps).collect()
    }

    /// The files on the disk as `Puy.Resources` reads them for `puy run` and `puy test`.
    pub fn disk(&self) -> DiskResources {
        DiskResources {
            own: Store::Disk(self.own()),
            plan: self.clone(),
        }
    }
}

/// W0037 for the files of `overrides/` under `root` that replace no file of `dependencies`, and
/// its folders that are none of them (`whose`: after the path in the message).
fn unmatched_in(
    root: &Path,
    dependencies: &[Dependency],
    state: Option<WarnState>,
    whose: &str,
) -> Vec<Diagnostic> {
    let real_root = std::fs::canonicalize(root).ok();
    let mut files = BTreeSet::new();
    visit(
        root,
        real_root.as_deref(),
        OVERRIDES,
        true,
        &mut BTreeSet::new(),
        &mut |rel| {
            files.insert(rel.to_string());
        },
    );
    let hidden = |rel: &str| rel.split('/').any(|p| p.starts_with('.'));
    let mut folders = BTreeSet::new();
    let mut out = Vec::new();
    for path in &files {
        let rel = path
            .strip_prefix(OVERRIDES)
            .and_then(|r| r.strip_prefix('/'))
            .unwrap_or(path);
        let dep = dependencies.iter().find_map(|d| {
            rel.strip_prefix(d.name.as_str())
                .and_then(|r| r.strip_prefix('/'))
                .map(|r| (d, r))
        });
        match dep {
            Some((d, name)) => {
                if d.files.has(name) || hidden(name) {
                    continue;
                }
                out.push(
                    Diagnostic::new(
                        Code::W(37),
                        severity(state),
                        format!("`{path}`{whose} replaces no file of `{}`", d.name),
                        Stage::Driver,
                    )
                    .with_note(format!(
                        "only the files that `resources` of `{}` names can be replaced",
                        d.name
                    )),
                );
            }
            None => {
                if hidden(rel) {
                    continue;
                }
                let parts = if rel.starts_with('@') { 2 } else { 1 };
                let folder: Vec<&str> = rel.splitn(parts + 1, '/').take(parts).collect();
                let folder = format!("{OVERRIDES}/{}", folder.join("/"));
                if !folders.insert(folder.clone()) {
                    continue;
                }
                out.push(
                        Diagnostic::new(
                            Code::W(37),
                            severity(state),
                            format!("`{folder}`{whose} names no dependency package"),
                            Stage::Driver,
                        )
                        .with_note(
                            "the folders of `overrides/` are named after the dependency packages, as `overrides/@owner/name/`",
                        ),
                    );
            }
        }
    }
    out
}

/// The severity of a warning of `resources` in the state `[warnings]` gives it.
fn severity(state: Option<WarnState>) -> Severity {
    if state == Some(WarnState::Error) {
        Severity::Error
    } else {
        Severity::Warning
    }
}

impl DiskFiles {
    /// Whether the file `name` is one the patterns name (it may not exist).
    fn declared(&self, name: &str) -> bool {
        allowed(name) && self.patterns.iter().any(|g| matches(g, name))
    }

    /// Whether each part of the name `name` (`""`: the root) is spelled as its directory holds
    /// it: the names match in case on every file system (`docs/spec/build.md` 5.1).
    fn spelled(&self, name: &str) -> bool {
        let mut dir = self.root.clone();
        for part in name.split('/').filter(|p| !p.is_empty()) {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                return false;
            };
            if !entries
                .filter_map(Result::ok)
                .any(|e| e.file_name().to_str() == Some(part))
            {
                return false;
            }
            dir.push(part);
        }
        true
    }

    /// The path of the file `name` when it is a regular file inside the root (links resolved),
    /// spelled as on the disk.
    fn file(&self, name: &str) -> Option<PathBuf> {
        if !self.spelled(name) {
            return None;
        }
        let real_root = std::fs::canonicalize(&self.root).ok()?;
        let real = std::fs::canonicalize(self.root.join(name)).ok()?;
        (real.starts_with(&real_root) && real.is_file()).then_some(real)
    }

    /// All the files the patterns name, in name order.
    #[cfg(not(target_os = "wasi"))]
    fn all(&self) -> Vec<String> {
        walk(&self.root, &self.patterns).0.into_iter().collect()
    }

    /// The files the patterns name under the directory `dir` (`""`: the root), in name order:
    /// only that directory is walked (the names that start with `.` only when a pattern writes
    /// one).
    fn files_under(&self, dir: &str) -> Vec<String> {
        if !self.spelled(dir) {
            return Vec::new();
        }
        let real_root = std::fs::canonicalize(&self.root).ok();
        let hidden = self
            .patterns
            .iter()
            .any(|g| g.split('/').any(|p| p.starts_with('.')));
        let mut out = BTreeSet::new();
        let mut seen = BTreeSet::new();
        visit(
            &self.root,
            real_root.as_deref(),
            dir,
            hidden,
            &mut seen,
            &mut |rel| {
                if rel != dir && self.declared(rel) {
                    out.insert(rel.to_string());
                }
            },
        );
        out.into_iter().collect()
    }
}

/// What the file on the disk at `path` is.
fn disk_info(path: &Path) -> Result<ResourceInfo, HostError> {
    let meta = std::fs::metadata(path).map_err(|e| HostError::from_io(&e))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_nanos()).ok());
    Ok(ResourceInfo {
        directory: false,
        size: meta.len(),
        modified,
        digest: None,
        gzip: None,
    })
}

/// A directory of the files of a package.
const DIRECTORY: ResourceInfo = ResourceInfo {
    directory: true,
    size: 0,
    modified: None,
    digest: None,
    gzip: None,
};

impl Store {
    /// All its files, in name order.
    #[cfg(not(target_os = "wasi"))]
    fn names(&self) -> Vec<String> {
        match self {
            Store::Disk(d) => d.all(),
            Store::Archive(a) => a.keys().cloned().collect(),
        }
    }

    /// Whether `name` is one of its files.
    fn has(&self, name: &str) -> bool {
        match self {
            Store::Disk(d) => d.declared(name) && d.file(name).is_some(),
            Store::Archive(a) => a.contains_key(name),
        }
    }

    fn info(&self, name: &str) -> Result<Option<ResourceInfo>, HostError> {
        if !name.is_empty() {
            match self {
                Store::Disk(d) => {
                    if d.declared(name)
                        && let Some(path) = d.file(name)
                    {
                        return disk_info(&path).map(Some);
                    }
                }
                Store::Archive(a) => {
                    if let Some(bytes) = a.get(name) {
                        return Ok(Some(ResourceInfo {
                            directory: false,
                            size: bytes.len() as u64,
                            modified: None,
                            digest: None,
                            gzip: None,
                        }));
                    }
                }
            }
        }
        let directory = name.is_empty() || !self.list(name).is_empty();
        Ok(directory.then_some(DIRECTORY))
    }

    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, HostError> {
        if name.is_empty() {
            return Ok(None);
        }
        match self {
            Store::Disk(d) => {
                if !d.declared(name) {
                    return Ok(None);
                }
                let Some(path) = d.file(name) else {
                    return Ok(None);
                };
                std::fs::read(path)
                    .map(Some)
                    .map_err(|e| HostError::from_io(&e))
            }
            Store::Archive(a) => Ok(a.get(name).cloned()),
        }
    }

    fn list(&self, dir: &str) -> Vec<String> {
        match self {
            Store::Disk(d) => d.files_under(dir),
            Store::Archive(a) => a
                .keys()
                .filter(|n| puy_host::resource_is_under(n, dir))
                .cloned()
                .collect(),
        }
    }

    /// What to say of a file that was not found: one on the disk that the patterns do not name.
    fn missing_note(&self, name: &str) -> Option<String> {
        let Store::Disk(d) = self else {
            return None;
        };
        if name.is_empty() || d.declared(name) || d.file(name).is_none() {
            return None;
        }
        Some(format!(
            "the file is on the disk, but no pattern of `resources` in {} names it",
            d.place
        ))
    }
}

/// The files of the program and its dependency packages as `puy run` and `puy test` read them
/// (`docs/spec/build.md` 5.3, `docs/spec/packages.md` 10.2): the program's and a path
/// dependency's on the disk, a fetched dependency's in its archive, read when they are asked
/// for; a file of `overrides/` in place of the dependency's file it replaces.
#[derive(Debug)]
pub struct DiskResources {
    plan: Plan,
    /// The files of the program's own package.
    own: Store,
}

impl DiskResources {
    /// The files of `package`, and the dependency package it is (none for the program's).
    fn store(&self, package: u32) -> Option<(&Store, Option<&Dependency>)> {
        if package == 0 {
            return Some((&self.own, None));
        }
        let dep = self.plan.dependencies.get(package as usize - 1)?;
        Some((&dep.files, Some(dep)))
    }

    /// The file of `overrides/` that replaces the file `name` of `package`.
    fn replacement(&self, dep: Option<&Dependency>, name: &str) -> Option<PathBuf> {
        self.plan.replacement(dep?, name)
    }
}

impl Resources for DiskResources {
    fn package(&self, name: &str) -> Option<u32> {
        if !self.plan.package.is_empty() && self.plan.package == name {
            return Some(0);
        }
        self.plan
            .dependencies
            .iter()
            .position(|d| d.name == name)
            .map(|k| k as u32 + 1)
    }

    fn info(&self, package: u32, name: &str) -> Result<Option<ResourceInfo>, HostError> {
        let Some((store, dep)) = self.store(package) else {
            return Ok(None);
        };
        match self.replacement(dep, name) {
            Some(path) => disk_info(&path).map(Some),
            None => store.info(name),
        }
    }

    fn read(&self, package: u32, name: &str) -> Result<Option<Vec<u8>>, HostError> {
        let Some((store, dep)) = self.store(package) else {
            return Ok(None);
        };
        match self.replacement(dep, name) {
            Some(path) => std::fs::read(path)
                .map(Some)
                .map_err(|e| HostError::from_io(&e)),
            None => store.read(name),
        }
    }

    fn list(&self, package: u32, dir: &str) -> Result<Vec<String>, HostError> {
        Ok(self
            .store(package)
            .map(|(store, _)| store.list(dir))
            .unwrap_or_default())
    }

    fn missing_note(&self, package: u32, name: &str) -> Option<String> {
        self.store(package)?.0.missing_note(name)
    }

    fn translations(&self) -> Vec<puy_host::PackageTranslations> {
        self.plan
            .translation_dirs()
            .into_iter()
            .map(|(package, dir)| puy_host::PackageTranslations {
                package,
                name: if package == 0 {
                    self.plan.package.clone()
                } else {
                    self.plan.dependencies[package as usize - 1].name.clone()
                },
                dir,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{allowed, forbidden, matches};

    // `*`, `?` and `**` match the parts of a path; a directory names the files under it; the
    // wildcards do not match names that start with `.`.
    #[test]
    fn patterns() {
        for (pattern, rel, matched) in [
            ("templates/**", "templates/a/b.html", true),
            ("templates", "templates/a/b.html", true),
            ("templates/", "templates/a.html", true),
            ("static/*.css", "static/site.css", true),
            ("static/*.css", "static/x/site.css", false),
            ("data/zones.bin", "data/zones.bin", true),
            ("**", "a.txt", true),
            ("**/*.md", "README.md", true),
            ("**/*.md", "docs/a/b.md", true),
            ("**", ".env", false),
            ("**", "a/.git/config", false),
            ("*", ".env", false),
            ("templates", "templates/.cache/x", false),
            (".well-known/*", ".well-known/security.txt", true),
            ("?.txt", "a.txt", true),
            ("?.txt", "ab.txt", false),
        ] {
            assert_eq!(matches(pattern, rel), matched, "{pattern} {rel}");
        }
    }

    // A pattern whose fixed parts name `src/`, `dist/`, `puy.toml` or `puy.lock` is an error; a
    // wider one leaves those files out.
    #[test]
    fn places_no_file_comes_from() {
        for (pattern, wrong) in [
            ("src/**", true),
            ("src", true),
            ("dist/app", true),
            ("puy.toml", true),
            ("puy.lock", true),
            ("srcs/**", false),
            ("**", false),
            ("*.toml", false),
            ("docs/puy.toml", false),
        ] {
            assert_eq!(forbidden(pattern).is_some(), wrong, "{pattern}");
        }
        for (rel, ok) in [
            ("src/A.pas", false),
            ("dist/app", false),
            ("puy.toml", false),
            ("docs/puy.toml", true),
            ("srcs/a", true),
        ] {
            assert_eq!(allowed(rel), ok, "{rel}");
        }
    }
}
