//! Dependency packages (`docs/spec/packages.md` 6, 7, 9): the sources (path dependencies, local
//! repositories, HTTP indexes and Git repositories), the resolution of the dependencies of a
//! package with PubGrub (`resolve`), the lock file `puy.lock`, the cache of archives, and what
//! the compiler is given to find the units of the dependencies (`docs/design/packages.md` 3.4,
//! 6, 7).
//!
//! Failures are E2512 (the dependencies cannot be resolved or fetched) and E2510 (the prefixes of
//! two packages overlap).

use crate::archive::{self, Archive};
use crate::http::{self, IndexMode};
use crate::json::{self, Json};
use crate::manifest::{
    self, Dependency, DependencySource, GitRef, Manifest, SourceLocation, Version,
};
use crate::resolve::{self, Candidate, DependencyProvider, PackageVersion};
use crate::semver::VersionSet;
use puy_core::diagnostics::json::json_string;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::directives::WarnState;
use puy_core::driver::{DependencyPackage, UnitPrefix, normalize_path};
use puy_core::source::{FileId, SourceProvider, Span};
use std::collections::{BTreeMap, BTreeSet};

pub use crate::resolve::Upgrade;

/// The name of the lock file next to `puy.toml`.
pub const LOCK_FILE: &str = "puy.lock";

/// How the dependencies are prepared.
#[derive(Debug, Default, Clone)]
pub struct Options {
    /// `--locked`: the lock file must not change (`docs/spec/packages.md` 7.2)
    pub locked: bool,
    /// `puy lock --upgrade`: which packages ignore the versions of the lock file
    pub upgrade: Upgrade,
    /// Write the lock file even when the package has no dependencies (`puy sync` / `puy lock`)
    pub always_write: bool,
    /// Fetch the archives into the cache (not for `puy lock`)
    pub fetch: bool,
    /// `--dependency-warnings` (`docs/spec/packages.md` 6.5)
    pub dependency_warnings: bool,
    /// Say what is fetched on the standard error (not with `--format json`)
    pub report: bool,
    /// Record anew what the other commands leave as the lock file says (`puy lock`): the version
    /// of puy (`docs/spec/packages.md` 7.2), and the SHA-256 of the packages of the prebuilt
    /// extensions (7.4)
    pub record: bool,
    /// Leave the lock file to the caller: `Prepared::lock` has the text to write when it
    /// changes (`puy add` / `remove` write `puy.toml` first; `docs/spec/packages.md` 9.5)
    pub defer_lock: bool,
    /// Ask the HTTP indexes for `index.json` again even when it is in the cache (`puy sync` /
    /// `lock` / `add` / `remove`; `docs/spec/packages.md` 6.6)
    pub refresh: bool,
    /// `--offline` / `PUY_OFFLINE`: never the network (`docs/spec/packages.md` 6.8)
    pub offline: bool,
    /// The text of the `puy.toml` of a member of the workspace (its folder from the root) read
    /// in place of the file (`puy add` / `remove` resolve what they would write)
    pub member_text: Option<(String, Vec<u8>)>,
}

/// A package of the resolution, as the lock file writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub version: Version,
    /// `path+<path>`, `local+<path>`, the URL of an HTTP index or `git+<URL>` (with the
    /// reference; `docs/spec/packages.md` 7.1)
    pub source: String,
    pub sha256: Option<String>,
    /// The commit of a Git dependency
    pub commit: Option<String>,
    pub dependencies: Vec<String>,
}

/// The package of a prebuilt extension, as the lock file writes it (`docs/spec/packages.md` 7.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedExtension {
    pub name: String,
    pub version: Version,
    /// `path+<path>`
    pub source: String,
    pub sha256: String,
}

/// The dependencies, ready for the compiler.
#[derive(Default)]
pub struct Prepared {
    pub packages: Vec<DependencyPackage>,
    /// The packages the root depends on directly
    pub dependencies: Vec<usize>,
    /// Reads the units of the archives from memory, the rest from the files
    pub provider: PackageProvider,
    pub locked: Vec<LockedPackage>,
    /// The prebuilt extensions of the root (`docs/spec/build.md` 6.9)
    pub prebuilt: Vec<crate::prebuilt::Prebuilt>,
    /// Those of them the lock file records: not the unpacked folders
    pub locked_extensions: Vec<LockedExtension>,
    /// The packages fetched into the cache now
    pub fetched: Vec<String>,
    /// The packages of the lock file before (empty without one)
    pub previous: Vec<LockedPackage>,
    /// With `Options::defer_lock`: the path and the text of the lock file, when it changes
    pub lock: Option<(String, String)>,
    /// What went wrong without stopping (an HTTP index read from the cache because it could
    /// not be fetched; `docs/spec/packages.md` 6.6)
    pub warnings: Vec<String>,
    /// In a workspace ([`prepare_for`]): every package of the workspace, its members among them
    /// (`packages` is what the member sees)
    pub all: Vec<DependencyPackage>,
}

/// Why the dependencies could not be prepared: the diagnostics (E2512, E2510, the errors of a
/// path dependency's `puy.toml`), and the derivation of a resolution that has no solution as
/// JSON (`docs/spec/packages.md` 5.4).
#[derive(Default)]
pub struct Failure {
    pub diagnostics: Vec<Diagnostic>,
    pub conflict: Option<String>,
}

impl Failure {
    fn one(d: Diagnostic) -> Failure {
        Failure {
            diagnostics: vec![d],
            conflict: None,
        }
    }
}

/// An E2512 with `message`, at `span` when there is one.
fn e2512(message: impl Into<String>, span: Option<Span>) -> Diagnostic {
    let d = Diagnostic::new(Code::E(2512), Severity::Error, message, Stage::Driver);
    match span {
        Some(s) => d.with_primary(s, ""),
        None => d,
    }
}

/// Joins a path to a directory (both with `/` or `\`), folded as text (`a/../b` is `b`). An
/// absolute `path` stands alone.
pub(crate) fn join(dir: &str, path: &str) -> String {
    if is_absolute(path) || dir.is_empty() {
        normalize_path(path)
    } else {
        normalize_path(&format!("{dir}/{path}"))
    }
}

/// Whether package metadata treats the path as independent of the containing directory.
pub(crate) fn is_absolute(path: &str) -> bool {
    path.starts_with(['/', '\\']) || path.as_bytes().get(1) == Some(&b':')
}

/// The directory `path` as a prefix of the paths under it (`""` or ending with `/`).
pub(crate) fn as_prefix(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!("{path}/")
    }
}

/// Where a package comes from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum SourceId {
    /// A path dependency: its directory from the root of the project
    Path(String),
    /// A local repository: its directory from the root of the project
    Local(String),
    /// An HTTP index: its URL, ending with `/`
    Http(String),
    /// A Git repository and what is used of it
    Git { url: String, reference: GitRef },
}

impl SourceId {
    /// As the lock file writes it (`docs/spec/packages.md` 7.1).
    fn locked(&self) -> String {
        match self {
            SourceId::Path(p) => format!("path+{p}"),
            SourceId::Local(p) => format!("local+{p}"),
            SourceId::Http(url) => url.clone(),
            SourceId::Git { url, reference } => {
                let query = match reference {
                    GitRef::Head => String::new(),
                    GitRef::Tag(t) => format!("?tag={t}"),
                    GitRef::Branch(b) => format!("?branch={b}"),
                    GitRef::Rev(r) => format!("?rev={r}"),
                };
                format!("git+{url}{query}")
            }
        }
    }

    /// Whether its packages are listed in an `index.json`.
    fn has_index(&self) -> bool {
        matches!(self, SourceId::Local(_) | SourceId::Http(_))
    }
}

/// The source of the named source `location`.
fn source_at(location: SourceLocation) -> SourceId {
    match location {
        SourceLocation::Path(p) => SourceId::Local(p),
        SourceLocation::Url(u) => SourceId::Http(u),
    }
}

/// A version of a package in `index.json`.
#[derive(Debug, Clone)]
pub(crate) struct IndexEntry {
    pub(crate) version: Version,
    archive: String,
    sha256: String,
    toolchain: Option<Version>,
    dependencies: Vec<(String, VersionSet)>,
    yanked: bool,
}

/// The commit of a Git dependency and what its `puy.toml` says.
struct GitPackage {
    commit: String,
    /// The bare repository of the cache
    db: std::path::PathBuf,
    package: PathPackage,
}

/// What a path dependency's `puy.toml` says.
struct PathPackage {
    /// The name in its `[package]`
    name: String,
    /// Where its `puy.toml` is shown
    shown: String,
    version: Version,
    dependencies: Vec<Dependency>,
    toolchain: Option<Version>,
    warnings: Vec<(puy_core::diagnostics::Code, WarnState)>,
}

/// An error of the provider: an E2512, or the errors of a path dependency's `puy.toml`.
type ProviderError = Vec<Diagnostic>;

/// The packages the resolver asks about, from the sources (`docs/spec/packages.md` 6).
struct Provider<'a> {
    /// The root of the project from the working directory (`""` or ending with `/`)
    root: &'a str,
    manifest: &'a Manifest,
    /// What is resolved, for the notes of the diagnostics
    root_info: &'a Root<'a>,
    /// The version of puy in the lock file of the project (not in the cache, where it is only a
    /// record)
    locked_toolchain: Option<Version>,
    /// The version of this puy is written into the lock file ([`Options::record`] without
    /// `--locked`)
    record: bool,
    /// The workspace resolved: its members' `puy.toml` take values from it
    workspace: Option<&'a manifest::Workspace>,
    /// See [`Options::member_text`]
    member_text: Option<&'a (String, Vec<u8>)>,
    /// The source each package comes from, set by the first package that depends on it
    assigned: BTreeMap<String, SourceId>,
    indexes: BTreeMap<String, BTreeMap<String, Vec<IndexEntry>>>,
    paths: BTreeMap<String, PathPackage>,
    /// The `puy.toml` of the path dependencies, for the diagnostics (numbered from `next_file`)
    files: &'a mut Vec<(String, Vec<u8>)>,
    first_file: u32,
    /// The direct dependencies of each version asked about
    names: BTreeMap<(String, String), Vec<String>>,
    /// The places of the dependencies of the root, for the diagnostics
    spans: BTreeMap<String, Span>,
    /// How the HTTP indexes are read
    mode: IndexMode,
    /// An HTTP index was read from the cache without asking for it
    stale: bool,
    gits: BTreeMap<SourceId, GitPackage>,
    /// The packages of the lock file (Git dependencies stay at their commits)
    lock: BTreeMap<String, LockedPackage>,
    upgrade: Upgrade,
    warnings: Vec<String>,
    /// Where `PUY_SOURCE_<NAME>` puts the named sources that it replaces (filled while the
    /// sources of the dependencies are found)
    read_from: std::cell::RefCell<BTreeMap<SourceId, SourceLocation>>,
}

impl Provider<'_> {
    /// The version of puy the lock file keeps (`docs/spec/packages.md` 7.2): `None` when this one
    /// is written, for `puy lock`, in a new lock file, and in place of a version older than the
    /// lowest one of the project.
    fn kept_toolchain(&mut self) -> Result<Option<Version>, ProviderError> {
        let Some(line) = self.locked_toolchain.clone().filter(|_| !self.record) else {
            return Ok(None);
        };
        let lowest = match self.workspace {
            Some(ws) => {
                let mut lowest = ws.table.package.toolchain.clone();
                for m in &ws.members {
                    if let Some(name) = &m.name {
                        let member = self.path_package(name, &join("", &m.dir))?;
                        lowest = lowest.max(member.toolchain.clone());
                    }
                }
                lowest
            }
            // A script names the version it needs, not the lowest one
            None if self.root_info.script => None,
            None => self.manifest.toolchain.clone(),
        };
        Ok(lowest.is_none_or(|l| line >= l).then_some(line))
    }

    /// The notes for a dependency that needs puy `version` or newer: how to get it. (There is no
    /// `+<version>` on WASI.)
    fn toolchain_notes(&self, version: &Version) -> Vec<String> {
        if cfg!(target_os = "wasi") {
            return Vec::new();
        }
        let root = self.root_info;
        // What the script itself names (a workspace has none here)
        let metadata = self.manifest.toolchain.as_ref().filter(|_| root.script);
        // An older puy was named on the spot: that of the lock file will do, where it counts
        if (!self.record || metadata.is_none())
            && let Some(line) = self.locked_toolchain.as_ref().filter(|l| *l >= version)
        {
            return manifest::use_toolchain(line);
        }
        let mut version = version;
        let mut notes = Vec::new();
        match metadata {
            // The metadata was raised already, and the lock file not yet
            Some(own) if own >= version => version = own,
            Some(_) => {
                notes.push(format!(
                    "write `toolchain = \"{version}\"` in the inline metadata"
                ));
                if root.lock_in_cache {
                    return notes;
                }
            }
            // The standard input and the text of `-e` have no lock file
            None if root.lock_in_cache && root.name.starts_with('<') => {
                return manifest::use_toolchain(version);
            }
            None => {}
        }
        let again = if self.record {
            ""
        } else {
            "; run the command again after it"
        };
        notes.push(format!(
            "`puy +{version} {}` writes puy `{version}` into `{}`{again}",
            root.lock_command, root.lock_name
        ));
        notes
    }

    /// Forgets the sources of the packages but those the root depends on.
    fn assign_root(&mut self) -> Result<(), ProviderError> {
        self.assigned.clear();
        self.names.clear();
        for d in &self.manifest.dependencies {
            let source = self.source_of("", d);
            self.assign(&d.name, source)?;
        }
        Ok(())
    }

    /// The source of a dependency written in the `puy.toml` in the directory `dir` (from the
    /// root of the project).
    fn source_of(&self, dir: &str, d: &Dependency) -> SourceId {
        match &d.source {
            DependencySource::Path(p) => SourceId::Path(join(dir, p)),
            DependencySource::Named(s) => self.named(s),
            DependencySource::Default => self.named(&default_source(self.manifest)),
            DependencySource::Git { url, reference } => SourceId::Git {
                url: url.clone(),
                reference: reference.clone(),
            },
        }
    }

    /// The source named `name`, where `puy.toml` or `config.toml` puts it (the lock file writes
    /// that); where `PUY_SOURCE_<NAME>` puts it is where it is read from
    /// (`docs/spec/packages.md` 6.1, 7.1).
    fn named(&self, name: &str) -> SourceId {
        let source = source_at(written_source(self.manifest, name));
        if let Some(l) = crate::config::source_override(name) {
            self.read_from.borrow_mut().insert(source.clone(), l);
        }
        source
    }

    /// Where the repository or HTTP index `source` is read from.
    fn location(&self, source: &SourceId) -> SourceLocation {
        if let Some(l) = self.read_from.borrow().get(source) {
            return l.clone();
        }
        match source {
            SourceId::Http(url) => SourceLocation::Url(url.clone()),
            SourceId::Local(dir) => SourceLocation::Path(dir.clone()),
            _ => unreachable!("only repositories are read from a location"),
        }
    }

    /// The directory of the cache, for the HTTP indexes and Git.
    fn cache(&self, what: &str) -> Result<std::path::PathBuf, ProviderError> {
        crate::config::puy_home()
            .map(|h| h.join("cache"))
            .ok_or_else(|| {
                vec![
                    e2512(format!("cannot fetch {what}: no home directory"), None)
                        .with_note("set `PUY_HOME` to the directory for the cache of puy"),
                ]
            })
    }

    /// Records where `name` comes from: the same package from two sources is an error
    /// (`docs/spec/packages.md` 5.1).
    fn assign(&mut self, name: &str, source: SourceId) -> Result<(), ProviderError> {
        match self.assigned.get(name) {
            Some(s) if *s != source => Err(vec![
                e2512(
                    format!(
                        "package `{name}` comes from two sources: `{}` and `{}`",
                        s.locked(),
                        source.locked()
                    ),
                    self.spans.get(name).copied(),
                )
                .with_note("a package has one source in a project"),
            ]),
            Some(_) => Ok(()),
            None => {
                self.assigned.insert(name.to_string(), source);
                Ok(())
            }
        }
    }

    /// Reads the `index.json` of the repository or HTTP index `source`, once.
    fn index(
        &mut self,
        source: &SourceId,
    ) -> Result<&BTreeMap<String, Vec<IndexEntry>>, ProviderError> {
        let key = source.locked();
        if !self.indexes.contains_key(&key) {
            let (path, bytes) = match self.location(source) {
                SourceLocation::Url(url) => {
                    let cache = self.cache(&format!("`{url}index.json`"))?;
                    let index = http::index(&cache, &url, self.mode)
                        .map_err(|why| vec![e2512(why, None)])?;
                    self.stale |= !index.checked;
                    self.warnings.extend(index.warning);
                    (format!("{url}index.json"), index.bytes)
                }
                SourceLocation::Path(dir) => {
                    let path = join(self.root, &format!("{}index.json", as_prefix(&dir)));
                    let bytes = std::fs::read(&path).map_err(|e| {
                        vec![e2512(
                            format!(
                                "cannot read `{path}`: {}",
                                puy_host::HostError::from_io(&e).fixed_text()
                            ),
                            None,
                        )]
                    })?;
                    (path, bytes)
                }
            };
            let index = parse_index(&bytes)
                .map_err(|why| vec![e2512(format!("invalid `{path}`: {why}"), None)])?;
            self.indexes.insert(key.clone(), index);
        }
        Ok(&self.indexes[&key])
    }

    /// Fetches what the Git dependency `name` names (at the commit of the lock file when it has
    /// one for the same source), once, and reads its `puy.toml` (`docs/spec/packages.md` 6.7).
    fn git_package(
        &mut self,
        name: &str,
        source: &SourceId,
    ) -> Result<&PathPackage, ProviderError> {
        let SourceId::Git { url, reference } = source else {
            unreachable!("a Git source")
        };
        if !self.gits.contains_key(source) {
            let span = self.spans.get(name).copied();
            let fail = |why: String| {
                vec![e2512(
                    format!("cannot fetch the Git dependency `{name}` from `{url}`: {why}"),
                    span,
                )]
            };
            let cache = self.cache(&format!("the Git dependency `{name}`"))?;
            let db = crate::git::db(&cache, url).map_err(fail)?;
            let locked = self
                .lock
                .get(name)
                .filter(|l| l.source == source.locked() && !self.upgrade.includes(name))
                .and_then(|l| l.commit.clone())
                .filter(|c| crate::git::has_commit(&db, c));
            let commit = match locked {
                Some(c) => c,
                None if self.mode == IndexMode::Offline => {
                    return Err(fail(
                        "it is not in the cache, and the network is not used (`--offline`)"
                            .to_string(),
                    ));
                }
                None => crate::git::fetch(&db, url, reference).map_err(fail)?,
            };
            let short = &commit[..commit.len().min(12)];
            let shown = format!("{url}#{short}/puy.toml");
            let Some(bytes) = crate::git::file_at(&db, &commit, "puy.toml").map_err(fail)? else {
                return Err(vec![
                    e2512(
                        format!("the Git dependency `{name}` has no `puy.toml` at the root of `{url}` ({short})"),
                        span,
                    )
                    .with_note("a package from Git is the root of its repository"),
                ]);
            };
            let package = self.read_package(shown, bytes, None)?;
            self.gits.insert(
                source.clone(),
                GitPackage {
                    commit,
                    db,
                    package,
                },
            );
        }
        let p = &self.gits[source].package;
        if p.name != name {
            return Err(vec![e2512(
                format!("the package in `{url}` is `{}`, not `{name}`", p.name),
                self.spans.get(name).copied(),
            )]);
        }
        Ok(p)
    }

    /// Checks the `puy.toml` of a path or Git dependency (`shown`, `bytes`): its errors are
    /// reported with the file.
    fn read_package(
        &mut self,
        shown: String,
        bytes: Vec<u8>,
        member: Option<&str>,
    ) -> Result<PathPackage, ProviderError> {
        let file = FileId(self.first_file + self.files.len() as u32);
        let (diags, m) = match (member, self.workspace) {
            (Some(dir), Some(ws)) => manifest::check_member(file, &bytes, &ws.context(dir)),
            _ => manifest::check_dependency(file, &bytes, &|v| self.toolchain_notes(v)),
        };
        self.files.push((shown.clone(), bytes));
        if diags.iter().any(Diagnostic::is_error) {
            return Err(diags);
        }
        let m = m.expect("a manifest without errors was read");
        let package = m.package.as_ref().expect("`[package]` is required");
        Ok(PathPackage {
            name: package.name.clone(),
            shown,
            version: package
                .version
                .clone()
                .unwrap_or_else(|| Version::parse("0.0.0").expect("a version")),
            dependencies: m.dependencies.clone(),
            toolchain: m.toolchain.clone(),
            warnings: m.warnings.clone(),
        })
    }

    /// Reads the `puy.toml` of the path dependency `name` in `dir`, once.
    fn path_package(&mut self, name: &str, dir: &str) -> Result<&PathPackage, ProviderError> {
        if !self.paths.contains_key(dir) {
            let shown = join(self.root, &format!("{}puy.toml", as_prefix(dir)));
            let span = self.spans.get(name).copied();
            // A member of the workspace takes values from it (`docs/spec/packages.md` 8.2)
            let member = self
                .workspace
                .and_then(|w| w.member_at(dir))
                .map(|_| dir.to_string());
            let replaced = self
                .member_text
                .filter(|(d, _)| member.as_deref() == Some(d.as_str()))
                .map(|(_, b)| b.clone());
            let bytes = match replaced {
                Some(b) => Ok(b),
                None => std::fs::read(&shown),
            }
            .map_err(|e| {
                vec![
                    e2512(
                        format!(
                            "cannot read `{shown}` of the path dependency `{name}`: {}",
                            puy_host::HostError::from_io(&e).fixed_text()
                        ),
                        span,
                    )
                    .with_note("a path dependency is a directory with `puy.toml`"),
                ]
            })?;
            let package = self.read_package(shown, bytes, member.as_deref())?;
            self.paths.insert(dir.to_string(), package);
        }
        // The name is checked at every lookup: two dependencies may point to one directory
        let p = &self.paths[dir];
        if p.name != name {
            return Err(vec![e2512(
                format!("the package in `{}` is `{}`, not `{name}`", p.shown, p.name),
                self.spans.get(name).copied(),
            )]);
        }
        Ok(p)
    }
}

impl DependencyProvider for Provider<'_> {
    type Error = ProviderError;

    fn versions(&mut self, package: &str) -> Result<Vec<Candidate>, ProviderError> {
        let Some(source) = self.assigned.get(package).cloned() else {
            return Ok(Vec::new());
        };
        Ok(match source {
            SourceId::Path(dir) => vec![Candidate {
                version: self.path_package(package, &dir)?.version.clone(),
                yanked: false,
            }],
            SourceId::Git { .. } => vec![Candidate {
                version: self.git_package(package, &source)?.version.clone(),
                yanked: false,
            }],
            SourceId::Local(_) | SourceId::Http(_) => self
                .index(&source)?
                .get(package)
                .map(|list| {
                    list.iter()
                        .map(|e| Candidate {
                            version: e.version.clone(),
                            yanked: e.yanked,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    fn dependencies(
        &mut self,
        package: &str,
        version: &Version,
    ) -> Result<PackageVersion, ProviderError> {
        let source = self.assigned[package].clone();
        let mut out = PackageVersion::default();
        match source {
            SourceId::Path(dir) => {
                let p = self.path_package(package, &dir)?;
                let deps = p.dependencies.clone();
                out.toolchain = p.toolchain.clone();
                for d in &deps {
                    let s = self.source_of(&dir, d);
                    self.assign(&d.name, s)?;
                    let set = d
                        .version
                        .as_ref()
                        .map_or_else(VersionSet::full, |(_, set)| set.clone());
                    out.dependencies.push((d.name.clone(), set));
                }
            }
            SourceId::Git { .. } => {
                let p = self.git_package(package, &source)?;
                let deps = p.dependencies.clone();
                out.toolchain = p.toolchain.clone();
                for d in &deps {
                    // A path in a repository is a package in it, which Git dependencies are not
                    if matches!(d.source, DependencySource::Path(_)) {
                        return Err(vec![
                            e2512(
                                format!(
                                    "the Git dependency `{package}` has the path dependency `{}`",
                                    d.name
                                ),
                                self.spans.get(package).copied(),
                            )
                            .with_note("a package from Git takes its dependencies from the sources and from Git"),
                        ]);
                    }
                    let s = self.source_of("", d);
                    self.assign(&d.name, s)?;
                    let set = d
                        .version
                        .as_ref()
                        .map_or_else(VersionSet::full, |(_, set)| set.clone());
                    out.dependencies.push((d.name.clone(), set));
                }
            }
            SourceId::Local(_) | SourceId::Http(_) => {
                let entry = self.index(&source)?[package]
                    .iter()
                    .find(|e| e.version == *version)
                    .expect("a listed version")
                    .clone();
                out.toolchain = entry.toolchain;
                // The dependencies of a package of a repository come from the same repository
                for (name, set) in entry.dependencies {
                    self.assign(&name, source.clone())?;
                    out.dependencies.push((name, set));
                }
            }
        }
        self.names.insert(
            (package.to_string(), version.to_string()),
            out.dependencies.iter().map(|(n, _)| n.clone()).collect(),
        );
        Ok(out)
    }
}

/// Reads `index.json` (`docs/spec/packages.md` 6.3).
pub(crate) fn parse_index(bytes: &[u8]) -> Result<BTreeMap<String, Vec<IndexEntry>>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "it is not valid UTF-8".to_string())?;
    let root = json::parse(text).map_err(|(at, why)| format!("{why} at byte {at}"))?;
    match root.get("schema") {
        Some(Json::Number(n)) if n == "1" => {}
        Some(v) => return Err(format!("unknown `schema` {}", shown(v))),
        None => return Err("missing `schema`".to_string()),
    }
    let Some(Json::Object(packages)) = root.get("packages") else {
        return Err("`packages` must be an object".to_string());
    };
    let mut out = BTreeMap::new();
    for (name, list) in packages {
        let Json::Array(list) = list else {
            return Err(format!("`packages.{name}` must be an array"));
        };
        let mut entries: Vec<IndexEntry> = Vec::new();
        for (i, e) in list.iter().enumerate() {
            let at = format!("`packages.{name}[{i}]`");
            let field = |key: &str| -> Result<&str, String> {
                e.get(key)
                    .and_then(Json::as_str)
                    .ok_or_else(|| format!("{at} needs `{key}` as a string"))
            };
            let version = Version::parse(field("version")?)
                .ok_or_else(|| format!("invalid `version` in {at}"))?;
            let archive = field("archive")?.to_string();
            if !archive
                .split('/')
                .all(|p| !p.is_empty() && p != "." && p != "..")
                || archive.contains(['\\', ':'])
            {
                return Err(format!(
                    "`archive` in {at} must be a path inside the repository"
                ));
            }
            let sha256 = field("sha256")?.to_string();
            if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid `sha256` in {at}"));
            }
            let toolchain = match e.get("toolchain") {
                None | Some(Json::Null) => None,
                Some(v) => Some(
                    v.as_str()
                        .and_then(Version::parse)
                        .ok_or_else(|| format!("invalid `toolchain` in {at}"))?,
                ),
            };
            let mut dependencies = Vec::new();
            match e.get("dependencies") {
                None => {}
                Some(Json::Object(deps)) => {
                    for (dep, range) in deps {
                        let set = range
                            .as_str()
                            .and_then(|r| crate::semver::parse_range(r).ok())
                            .ok_or_else(|| {
                                format!("invalid range of `{dep}` in the dependencies of {at}")
                            })?;
                        dependencies.push((dep.clone(), set));
                    }
                }
                Some(_) => return Err(format!("`dependencies` in {at} must be an object")),
            }
            let yanked = match e.get("yanked") {
                None => false,
                Some(Json::Bool(b)) => *b,
                Some(_) => return Err(format!("`yanked` in {at} must be a boolean")),
            };
            if entries.iter().any(|x| x.version == version) {
                return Err(format!("{at} repeats the version {version}"));
            }
            entries.push(IndexEntry {
                version,
                archive,
                sha256: sha256.to_ascii_lowercase(),
                toolchain,
                dependencies,
                yanked,
            });
        }
        out.insert(name.clone(), entries);
    }
    Ok(out)
}

fn shown(v: &Json) -> String {
    match v {
        Json::Number(n) => n.clone(),
        Json::String(s) => json_string(s),
        other => other.kind().to_string(),
    }
}

/// A lock file as read.
struct Lock {
    bytes: Vec<u8>,
    /// The version of puy it names, if it is one
    toolchain: Option<Version>,
    packages: Vec<LockedPackage>,
    extensions: Vec<LockedExtension>,
}

/// Reads the lock file (`docs/spec/packages.md` 7.1): `None` when there is none.
fn read_lock(path: &str, name: &str) -> Result<Option<Lock>, Box<Diagnostic>> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Box::new(e2512(
                format!(
                    "cannot read `{path}`: {}",
                    puy_host::HostError::from_io(&e).fixed_text()
                ),
                None,
            )));
        }
    };
    let invalid = |why: &str| {
        Box::new(
            e2512(format!("invalid `{path}`: {why}"), None).with_note(format!(
                "`{name}` is written by `puy`; remove it to resolve again"
            )),
        )
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid("it is not valid UTF-8"))?;
    let root = puy_toml::parse(text).map_err(|e| invalid(&e.message))?;
    use puy_toml::Value;
    match root.get("version").map(|i| &i.value) {
        Some(Value::Integer(1)) => {}
        _ => return Err(invalid("unknown `version`")),
    }
    let tables = |key: &str| -> Result<Vec<&puy_toml::Table>, Box<Diagnostic>> {
        let wrong = || invalid(&format!("`{key}` must be an array of tables"));
        match root.get(key).map(|i| &i.value) {
            None => Ok(Vec::new()),
            Some(Value::Array(list)) => list
                .items()
                .iter()
                .map(|item| match &item.value {
                    Value::Table(t) => Ok(t),
                    _ => Err(wrong()),
                })
                .collect(),
            Some(_) => Err(wrong()),
        }
    };
    let string = |t: &puy_toml::Table, key: &str| match t.get(key).map(|i| &i.value) {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let mut extensions = Vec::new();
    for t in tables("extension")? {
        let (Some(name), Some(version), Some(source), Some(sha256)) = (
            string(t, "name"),
            string(t, "version"),
            string(t, "source"),
            string(t, "sha256"),
        ) else {
            return Err(invalid(
                "an extension needs `name`, `version`, `source` and `sha256`",
            ));
        };
        extensions.push(LockedExtension {
            name,
            version: Version::parse(&version).ok_or_else(|| invalid("invalid `version`"))?,
            source,
            sha256,
        });
    }
    let mut out = Vec::new();
    for t in tables("package")? {
        let s = |key: &str| string(t, key);
        let (Some(name), Some(version), Some(source)) = (s("name"), s("version"), s("source"))
        else {
            return Err(invalid("a package needs `name`, `version` and `source`"));
        };
        let version = Version::parse(&version).ok_or_else(|| invalid("invalid `version`"))?;
        let dependencies = match t.get("dependencies").map(|i| &i.value) {
            None => Vec::new(),
            Some(Value::Array(a)) => a
                .items()
                .iter()
                .map(|i| match &i.value {
                    Value::String(s) => Ok(s.clone()),
                    _ => Err(invalid("`dependencies` must be strings")),
                })
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(invalid("`dependencies` must be an array")),
        };
        out.push(LockedPackage {
            name,
            version,
            source,
            sha256: s("sha256"),
            commit: s("commit"),
            dependencies,
        });
    }
    Ok(Some(Lock {
        bytes,
        toolchain: toolchain_of(&root).ok().flatten(),
        packages: out,
        extensions,
    }))
}

/// `toolchain` of a table (a lock file, `[package]`, inline metadata): `Err` when it is not a
/// version, `None` when it is not there or is that of the workspace (`toolchain.workspace = true`).
pub fn toolchain_of(table: &puy_toml::Table) -> Result<Option<Version>, ()> {
    use puy_toml::Value;
    match table.get("toolchain").map(|item| &item.value) {
        None | Some(Value::Table(_)) => Ok(None),
        Some(Value::String(text)) => Version::parse(text).map(Some).ok_or(()),
        Some(_) => Err(()),
    }
}

/// The version of puy in the lock file at `path`, whatever else it has: `None` without the file or
/// the version, `Err` when it cannot be read.
pub fn locked_toolchain(path: &str) -> Result<Option<Version>, ()> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| ())?;
    toolchain_of(&puy_toml::parse(text).map_err(|_| ())?)
}

/// The lock file's text: the same resolution always gives the same bytes
/// (`docs/spec/packages.md` 7.1).
fn lock_text(
    toolchain: &Version,
    packages: &[LockedPackage],
    extensions: &[LockedExtension],
) -> String {
    let mut out =
        String::from("# This file is generated by `puy`. Do not edit it by hand.\nversion = 1\n");
    out.push_str(&format!(
        "toolchain = {}\n",
        json_string(&toolchain.to_string())
    ));
    for p in packages {
        out.push_str("\n[[package]]\n");
        out.push_str(&format!("name = {}\n", json_string(&p.name)));
        out.push_str(&format!(
            "version = {}\n",
            json_string(&p.version.to_string())
        ));
        out.push_str(&format!("source = {}\n", json_string(&p.source)));
        if let Some(sha) = &p.sha256 {
            out.push_str(&format!("sha256 = {}\n", json_string(sha)));
        }
        if let Some(commit) = &p.commit {
            out.push_str(&format!("commit = {}\n", json_string(commit)));
        }
        if !p.dependencies.is_empty() {
            let names: Vec<String> = p.dependencies.iter().map(|n| json_string(n)).collect();
            out.push_str(&format!("dependencies = [{}]\n", names.join(", ")));
        }
    }
    for e in extensions {
        out.push_str("\n[[extension]]\n");
        for (key, value) in [
            ("name", &e.name),
            ("version", &e.version.to_string()),
            ("source", &e.source),
            ("sha256", &e.sha256),
        ] {
            out.push_str(&format!("{key} = {}\n", json_string(value)));
        }
    }
    out
}

/// The lock file's text without the line of the toolchain: `--locked` accepts a lock file
/// written by another puy when it resolves the same.
fn without_toolchain(text: &str) -> String {
    text.lines()
        .filter(|l| !l.starts_with("toolchain = "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where the named source `name` is read from (`docs/spec/packages.md` 6.1):
/// `PUY_SOURCE_<NAME>`, else where [`written_source`] puts it.
pub(crate) fn named_source(manifest: &Manifest, name: &str) -> SourceLocation {
    crate::config::source_override(name).unwrap_or_else(|| written_source(manifest, name))
}

/// Where `puy.toml` or `config.toml` puts the named source `name`: the root's `[sources]` (its
/// paths from the root of the project), else `config.toml`. A name none of them has gives the
/// empty directory (`puy.toml` was checked for that).
fn written_source(manifest: &Manifest, name: &str) -> SourceLocation {
    let user = crate::config::user();
    match manifest.sources.iter().find(|s| s.name == name) {
        Some(s) => match &s.location {
            SourceLocation::Path(p) => SourceLocation::Path(join("", p)),
            url => url.clone(),
        },
        None => user
            .sources
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.location.clone())
            .unwrap_or(SourceLocation::Path(String::new())),
    }
}

/// The name of the default source: `sources.default` of `puy.toml`, else of `config.toml`.
pub(crate) fn default_source(manifest: &Manifest) -> String {
    manifest
        .default_source
        .clone()
        .or_else(|| crate::config::user().default_source.clone())
        .unwrap_or_default()
}

/// Writes `bytes` to `path` through a temporary file and a rename, so that a reader never sees
/// half a file (`docs/spec/packages.md` 6.4).
pub(crate) fn write_atomically(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", crate::temporary::process_number()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// What the dependencies are resolved for: a package, or a script with inline metadata
/// (`docs/spec/packages.md` 1.5).
struct Root<'a> {
    /// The directory of `puy.toml` or of the script, from the working directory (`""` or ending
    /// with `/`): the paths of the path dependencies start there
    dir: &'a str,
    manifest: &'a Manifest,
    /// The name of the root in the resolution: the package name, or the script's file name
    /// (which no package name can be: it has a `.`)
    name: String,
    version: Version,
    /// A script: its own units have no prefix
    script: bool,
    /// The lock file read and written (`None`: none, without a home for the cache)
    lock_path: Option<String>,
    /// The lock file is the script's in the cache: one that cannot be read is resolved again
    lock_in_cache: bool,
    /// The name of the lock file in the diagnostics (`puy.lock`, `greet.pas.lock`)
    lock_name: String,
    /// The command that writes the lock file, after `puy` (`lock`, `lock greet.pas`)
    lock_command: String,
    /// The workspace, when the root is one (`docs/spec/packages.md` 8.3)
    workspace: Option<&'a manifest::Workspace>,
}

/// The name of the root of a workspace in the resolution: no package name has `<`.
const WORKSPACE_ROOT: &str = "<workspace>";

/// Resolves the dependencies of the package whose root is `root` (from the working directory,
/// `""` or ending with `/`) and whose `puy.toml` says `manifest`, writes the lock file when it
/// changes, fetches the archives into the cache and makes them ready for the compiler
/// (`docs/spec/packages.md` 9). `files` are the files the diagnostics point into besides the
/// compiled one, numbered from `first_file`: the `puy.toml` of the path dependencies are added.
/// A package with dependencies or prebuilt extensions then cleans the cache when it is time
/// (`docs/spec/packages.md` 6.9).
pub fn prepare(
    root: &str,
    manifest: &Manifest,
    files: &mut Vec<(String, Vec<u8>)>,
    first_file: u32,
    opts: &Options,
) -> Result<Prepared, Failure> {
    let package = manifest
        .package
        .as_ref()
        .expect("a package has `[package]`");
    let root = Root {
        dir: root,
        manifest,
        name: package.name.clone(),
        version: package
            .version
            .clone()
            .unwrap_or_else(|| Version::parse("0.0.0").expect("a version")),
        script: false,
        lock_path: Some(format!("{root}{LOCK_FILE}")),
        lock_in_cache: false,
        lock_name: LOCK_FILE.to_string(),
        lock_command: "lock".to_string(),
        workspace: None,
    };
    let prepared = prepare_dependencies(&root, files, first_file, opts);
    if !manifest.dependencies.is_empty() || !manifest.prebuilt.is_empty() {
        crate::cache::clean_automatically();
    }
    prepared
}

/// [`prepare`] for the package at `prefix` whose `puy.toml` says `manifest`, or, in a workspace,
/// [`prepare_workspace`] with what the package (or a file of the root, when `manifest` has no
/// `[package]`) sees (`docs/spec/packages.md` 8.3).
pub fn prepare_for(
    prefix: &str,
    manifest: &Manifest,
    workspace: Option<&manifest::Workspace>,
    files: &mut Vec<(String, Vec<u8>)>,
    first_file: u32,
    opts: &Options,
) -> Result<Prepared, Failure> {
    let Some(ws) = workspace else {
        return prepare(prefix, manifest, files, first_file, opts);
    };
    let mut prepared = prepare_workspace(ws, files, first_file, opts)?;
    let member = manifest.package.as_ref().map(|p| p.name.as_str());
    prepared.all = prepared.packages.clone();
    (prepared.packages, prepared.dependencies) = prepared.view(member);
    Ok(prepared)
}

/// [`prepare`] for a workspace (`docs/spec/packages.md` 8.3): its members (as path dependencies of
/// a root that has no units) and their dependencies are resolved together into the one
/// `puy.lock` of the root. [`Prepared::view`] gives what a member, or a file of the root, sees.
/// `files` are numbered from `first_file` as in [`prepare`]; `ws.file` among them is the root's
/// `puy.toml`.
pub fn prepare_workspace(
    ws: &manifest::Workspace,
    files: &mut Vec<(String, Vec<u8>)>,
    first_file: u32,
    opts: &Options,
) -> Result<Prepared, Failure> {
    let manifest = workspace_manifest(ws);
    let root = Root {
        dir: &ws.root,
        manifest: &manifest,
        name: WORKSPACE_ROOT.to_string(),
        version: Version::parse("0.0.0").expect("a version"),
        script: true,
        lock_path: Some(format!("{}{LOCK_FILE}", ws.root)),
        lock_in_cache: false,
        lock_name: LOCK_FILE.to_string(),
        lock_command: "lock".to_string(),
        workspace: Some(ws),
    };
    let prepared = prepare_dependencies(&root, files, first_file, opts);
    if !ws.table.dependencies.is_empty() || !ws.table.prebuilt.is_empty() || ws.members.len() > 1 {
        crate::cache::clean_automatically();
    }
    prepared
}

/// The root of a workspace as a manifest: it depends on each member by its path, and has the
/// sources of the workspace.
fn workspace_manifest(ws: &manifest::Workspace) -> Manifest {
    Manifest {
        dependencies: ws
            .members
            .iter()
            .filter_map(|m| {
                Some(Dependency {
                    name: m.name.clone()?,
                    version: None,
                    source: DependencySource::Path(m.dir.clone()),
                    span: m.span,
                })
            })
            .collect(),
        sources: ws.table.sources.clone(),
        default_source: ws.table.default_source.clone(),
        prebuilt: ws.table.prebuilt.clone(),
        ..Manifest::default()
    }
}

impl Prepared {
    /// The line that says what is in the lock file `lock` (`docs/spec/packages.md` 9.2).
    pub fn resolved(&self, lock: &str) -> String {
        let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let mut resolved = count(self.locked.len(), "package");
        if !self.locked_extensions.is_empty() {
            let extensions = count(self.locked_extensions.len(), "extension");
            resolved.push_str(&format!(" and {extensions}"));
        }
        format!("resolved {resolved} in `{lock}`")
    }

    /// What the package `member` of a prepared workspace sees, or a file of the root (`None`):
    /// the packages it reaches (without itself) and those it depends on directly. A member
    /// depends on what its `puy.toml` names; a file of the root on every member and every
    /// package of the workspace (`docs/spec/packages.md` 8.3).
    pub fn view(&self, member: Option<&str>) -> (Vec<DependencyPackage>, Vec<usize>) {
        let Some(name) = member else {
            return (self.packages.clone(), (0..self.packages.len()).collect());
        };
        // Without the archives fetched there are no packages to see
        let Some(own) = self
            .locked
            .iter()
            .position(|p| p.name == name)
            .filter(|&i| i < self.packages.len())
        else {
            return (Vec::new(), Vec::new());
        };
        let mut reached = vec![false; self.packages.len()];
        let mut queue: Vec<usize> = self.packages[own].dependencies.clone();
        while let Some(i) = queue.pop() {
            if i == own || reached[i] {
                continue;
            }
            reached[i] = true;
            queue.extend(self.packages[i].dependencies.iter().copied());
        }
        let mut new_index = vec![usize::MAX; self.packages.len()];
        let mut packages = Vec::new();
        for (i, p) in self.packages.iter().enumerate() {
            if reached[i] {
                new_index[i] = packages.len();
                packages.push(p.clone());
            }
        }
        for p in &mut packages {
            p.dependencies = p
                .dependencies
                .iter()
                .filter(|&&d| reached[d])
                .map(|&d| new_index[d])
                .collect();
        }
        let direct = self.packages[own]
            .dependencies
            .iter()
            .filter(|&&d| reached[d])
            .map(|&d| new_index[d])
            .collect();
        (packages, direct)
    }
}

/// The lock file of the script `path` next to it (`foo.pas.lock`; `docs/spec/packages.md` 7.3).
pub fn script_lock_path(path: &str) -> String {
    format!("{path}.lock")
}

/// The lock file of a script in the cache: by the SHA-256 of the text of its inline metadata
/// (`metadata`), so that editing the rest of the script does not resolve again
/// (`docs/spec/packages.md` 7.3). `None` without a home for the cache.
fn script_cache_lock(metadata: &str) -> Option<std::path::PathBuf> {
    let name = format!("{}.lock", archive::sha256_hex(metadata.as_bytes()));
    crate::cache::dir().map(|c| c.join("scripts").join(name))
}

/// [`prepare`] for the script `path` (from the working directory) whose inline metadata says
/// `manifest` (its TOML text is `metadata`): the path dependencies are found from the directory
/// of the script, and the lock file is `foo.pas.lock` next to it when there is one (always with
/// `--locked` and for `puy lock`), else the one in the cache (`docs/spec/packages.md` 1.5, 7.3).
pub fn prepare_script(
    path: &str,
    manifest: &Manifest,
    metadata: &str,
    files: &mut Vec<(String, Vec<u8>)>,
    first_file: u32,
    opts: &Options,
) -> Result<Prepared, Failure> {
    let dir = match path.rfind(['/', '\\']) {
        Some(i) => &path[..=i],
        None => "",
    };
    let file = &path[dir.len()..];
    let beside = script_lock_path(path);
    let use_beside = opts.locked || opts.always_write || std::path::Path::new(&beside).is_file();
    // A script without dependencies leaves the cache alone
    let cached = (!use_beside && !manifest.dependencies.is_empty())
        .then(|| script_cache_lock(metadata))
        .flatten();
    if let Some(c) = &cached
        && let Some(parent) = c.parent()
    {
        // Without the directory there is no lock file in the cache, and none is written
        let _ = std::fs::create_dir_all(parent);
        crate::cache::touch(c);
    }
    let lock_path = if use_beside {
        Some(beside)
    } else {
        cached.map(|c| c.to_string_lossy().into_owned())
    };
    let root = Root {
        dir,
        manifest,
        name: file.to_string(),
        version: Version::parse("0.0.0").expect("a version"),
        script: true,
        lock_path,
        lock_in_cache: !use_beside,
        lock_name: format!("{file}.lock"),
        lock_command: format!("lock {path}"),
        workspace: None,
    };
    let prepared = prepare_dependencies(&root, files, first_file, opts);
    if !manifest.dependencies.is_empty() {
        crate::cache::clean_automatically();
    }
    prepared
}

/// `prepare` without the cleaning of the cache.
fn prepare_dependencies(
    root_info: &Root<'_>,
    files: &mut Vec<(String, Vec<u8>)>,
    first_file: u32,
    opts: &Options,
) -> Result<Prepared, Failure> {
    let (root, manifest) = (root_info.dir, root_info.manifest);
    let lock = match &root_info.lock_path {
        None => None,
        Some(path) => match read_lock(path, &root_info.lock_name) {
            Ok(lock) => lock,
            // The cache is only a record: what cannot be read there is resolved again
            Err(_) if root_info.lock_in_cache => None,
            Err(d) => return Err(Failure::one(*d)),
        },
    };
    let prebuilt =
        crate::prebuilt::load(root, &manifest.prebuilt).map_err(|diagnostics| Failure {
            diagnostics,
            conflict: None,
        })?;
    let recorded = lock.as_ref().map_or(&[][..], |l| &l.extensions);
    let locked_extensions = lock_extensions(&prebuilt, recorded, root_info, opts)?;
    if manifest.dependencies.is_empty()
        && locked_extensions.is_empty()
        && lock.is_none()
        && !opts.always_write
    {
        return Ok(Prepared {
            prebuilt,
            ..Prepared::default()
        });
    }
    let mut provider = Provider {
        root,
        manifest,
        root_info,
        locked_toolchain: lock
            .as_ref()
            .filter(|_| !root_info.lock_in_cache)
            .and_then(|l| l.toolchain.clone()),
        record: opts.record && !opts.locked,
        workspace: root_info.workspace,
        member_text: opts.member_text.as_ref(),
        assigned: BTreeMap::new(),
        indexes: BTreeMap::new(),
        paths: BTreeMap::new(),
        files,
        first_file,
        names: BTreeMap::new(),
        spans: manifest
            .dependencies
            .iter()
            .map(|d| (d.name.clone(), d.span))
            .collect(),
        mode: if opts.offline {
            IndexMode::Offline
        } else if opts.refresh {
            IndexMode::Refresh
        } else {
            IndexMode::Cached
        },
        stale: false,
        gits: BTreeMap::new(),
        lock: lock
            .as_ref()
            .map(|l| {
                let packages = l.packages.iter();
                packages.map(|p| (p.name.clone(), p.clone())).collect()
            })
            .unwrap_or_default(),
        upgrade: opts.upgrade.clone(),
        warnings: Vec::new(),
        read_from: Default::default(),
    };
    let old = lock
        .as_ref()
        .map(|l| String::from_utf8_lossy(&l.bytes).into_owned());
    let same_as_lock = |text: &str| {
        old.as_deref()
            .is_some_and(|o| without_toolchain(o) == without_toolchain(text))
    };
    // The dependencies are chosen for the puy the lock file keeps, so that it can use them
    // (`docs/spec/packages.md` 5.3)
    let kept = provider.kept_toolchain().map_err(|diagnostics| Failure {
        diagnostics,
        conflict: None,
    })?;
    let toolchain = kept.unwrap_or_else(Version::current);
    // The HTTP indexes in the cache first: asked for again only when they do not give the lock
    // file (`docs/spec/packages.md` 6.6)
    let mut solved = solve(&mut provider, root_info, lock.as_ref(), &toolchain);
    if provider.stale
        && provider.mode == IndexMode::Cached
        && !matches!(&solved, Ok(l)
            if same_as_lock(&lock_text(&toolchain, l, &locked_extensions)))
    {
        provider.mode = IndexMode::Refresh;
        provider.stale = false;
        provider.indexes.clear();
        solved = solve(&mut provider, root_info, lock.as_ref(), &toolchain);
    }
    let locked = solved?;
    check_prefixes(root_info, &locked).map_err(|d| Failure::one(*d))?;
    // The lock file (`docs/spec/packages.md` 7.2)
    let text = lock_text(&toolchain, &locked, &locked_extensions);
    let same = same_as_lock(&text);
    if opts.locked && !same {
        let name = &root_info.lock_name;
        let why = if old.is_none() {
            format!("there is no `{name}`")
        } else {
            format!("`{name}` needs to be updated")
        };
        return Err(Failure::one(
            e2512(format!("{why}, but `--locked` was given"), None).with_note(format!(
                "run `puy {}` and commit the lock file",
                root_info.lock_command
            )),
        ));
    }
    let mut prepared = Prepared {
        locked: locked.clone(),
        prebuilt,
        locked_extensions,
        previous: lock.map(|l| l.packages).unwrap_or_default(),
        warnings: std::mem::take(&mut provider.warnings),
        ..Prepared::default()
    };
    if opts.report {
        for w in &prepared.warnings {
            eprintln!("warning: {w}");
        }
    }
    if let Some(lock_path) = &root_info.lock_path
        && !opts.locked
        && old.as_deref() != Some(text.as_str())
    {
        if opts.defer_lock {
            prepared.lock = Some((lock_path.clone(), text));
        } else if root_info.lock_in_cache {
            // The cache is only a record: a lock file not written there is resolved again
            let _ = write_lock(lock_path, &text);
        } else {
            write_lock(lock_path, &text).map_err(|d| Failure::one(*d))?;
        }
    }
    if !opts.fetch {
        return Ok(prepared);
    }
    // The archives, fetched into the cache (`docs/spec/packages.md` 6.4) and read from there
    let routes = routes(&root_info.name, manifest, &locked);
    let fail = |p: &LockedPackage, d: Box<Diagnostic>| {
        let mut d = *d;
        if let Some(span) = brought_by(&routes, manifest, &p.name) {
            d = d.with_primary(span, "");
        }
        Failure::one(d.with_note(format!("the source is `{}`", p.source)))
    };
    let mut downloads = download(&provider, &locked, opts.offline).map_err(|(p, d)| fail(p, d))?;
    let index_of: BTreeMap<&str, usize> = locked
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.as_str(), i))
        .collect();
    for p in &locked {
        let source = &provider.assigned[&p.name];
        if let SourceId::Path(dir) = source {
            let pp = &provider.paths[dir];
            prepared.packages.push(DependencyPackage {
                prefix: UnitPrefix {
                    package: p.name.clone(),
                    prefix: manifest::unit_prefix(&p.name),
                },
                root: as_prefix(&join(root, dir)),
                module_root: format!("{}/", p.name),
                dependencies: p
                    .dependencies
                    .iter()
                    .filter_map(|n| index_of.get(n.as_str()).copied())
                    .collect(),
                warnings: pp.warnings.clone(),
                show_warnings: true,
                editable: true,
            });
            continue;
        }
        let what = format!("`{}` {}", p.name, p.version);
        let (archive, fetched) = match source {
            SourceId::Git { url, .. } => {
                let g = &provider.gits[source];
                let cache = crate::config::puy_home()
                    .expect("the cache was found for the Git dependency")
                    .join("cache");
                crate::git::archive(&cache, url, &g.db, &g.commit).map_err(|why| {
                    fail(
                        p,
                        Box::new(e2512(format!("cannot fetch {what}: {why}"), None)),
                    )
                })?
            }
            _ => {
                let entry = provider.indexes[&source.locked()][&p.name]
                    .iter()
                    .find(|e| e.version == p.version)
                    .expect("a resolved version")
                    .clone();
                let from = match provider.location(source) {
                    SourceLocation::Path(dir) => {
                        Origin::File(join(root, &format!("{}{}", as_prefix(&dir), entry.archive)))
                    }
                    SourceLocation::Url(_) => match downloads.remove(&entry.sha256) {
                        Some(got) => Origin::Downloaded(got),
                        None => Origin::Cached,
                    },
                };
                fetch(&p.name, &entry, from).map_err(|d| fail(p, d))?
            }
        };
        if !archive.files.contains_key("puy.toml") {
            return Err(fail(
                p,
                Box::new(e2512(
                    format!("the archive of {what} has no `puy.toml`"),
                    None,
                )),
            ));
        }
        if fetched {
            prepared.fetched.push(format!("{} {}", p.name, p.version));
        }
        let virtual_root = format!("{}@{}/", p.name, p.version);
        // Its warnings are shown only when asked for, and never as errors
        let warnings = if opts.dependency_warnings {
            archive
                .files
                .get("puy.toml")
                .map(|b| manifest::dependency_warnings(b))
                .unwrap_or_default()
                .into_iter()
                .map(|(c, w)| {
                    (
                        c,
                        if w == WarnState::Error {
                            WarnState::On
                        } else {
                            w
                        },
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        prepared
            .provider
            .archives
            .push((virtual_root.clone(), archive));
        prepared.packages.push(DependencyPackage {
            prefix: UnitPrefix {
                package: p.name.clone(),
                prefix: manifest::unit_prefix(&p.name),
            },
            root: virtual_root.clone(),
            module_root: virtual_root,
            dependencies: p
                .dependencies
                .iter()
                .filter_map(|n| index_of.get(n.as_str()).copied())
                .collect(),
            warnings,
            show_warnings: opts.dependency_warnings,
            editable: false,
        });
    }
    prepared.dependencies = manifest
        .dependencies
        .iter()
        .filter_map(|d| index_of.get(d.name.as_str()).copied())
        .collect();
    if opts.report {
        for f in &prepared.fetched {
            eprintln!("fetched {f}");
        }
    }
    Ok(prepared)
}

/// What the lock file records of the prebuilt extensions, in name order: those whose package is a
/// file. A package other than the `recorded` one of the same path is E2517, unless it is to be
/// recorded anew (`docs/spec/packages.md` 7.4).
fn lock_extensions(
    prebuilt: &[crate::prebuilt::Prebuilt],
    recorded: &[LockedExtension],
    root_info: &Root<'_>,
    opts: &Options,
) -> Result<Vec<LockedExtension>, Failure> {
    let mut out = Vec::new();
    let mut diagnostics = Vec::new();
    for p in prebuilt {
        let Some(sha256) = &p.sha256 else { continue };
        let source = format!("path+{}", join("", &p.declared.path));
        let before = recorded
            .iter()
            .find(|r| r.name == p.declared.name && r.source == source);
        if let Some(before) = before.filter(|b| b.sha256 != *sha256)
            && (opts.locked || !opts.record)
        {
            let (name, shown) = (&root_info.lock_name, &p.shown);
            diagnostics.push(
                crate::prebuilt::e2517(format!(
                    "the extension `{shown}` is not the one recorded in `{name}`"
                ))
                .with_primary(p.declared.span, "")
                .with_note(format!("the SHA-256 in `{name}` is `{}`", before.sha256))
                .with_note(format!("the SHA-256 of `{shown}` is `{sha256}`"))
                .with_note(format!(
                    "run `puy {}` to record it if you changed it",
                    root_info.lock_command
                )),
            );
            continue;
        }
        out.push(LockedExtension {
            name: p.declared.name.clone(),
            version: p.package.version.clone(),
            source,
            sha256: sha256.clone(),
        });
    }
    if !diagnostics.is_empty() {
        return Err(Failure {
            diagnostics,
            conflict: None,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Writes the lock file `path` (`docs/spec/packages.md` 7.2).
pub fn write_lock(path: &str, text: &str) -> Result<(), Box<Diagnostic>> {
    write_atomically(std::path::Path::new(path), text.as_bytes()).map_err(|e| {
        Box::new(e2512(
            format!(
                "cannot write `{path}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            ),
            None,
        ))
    })
}

/// What changed between two resolutions: each package added (`None` before), removed (`None`
/// after) or at another version, in name order.
pub fn changes(
    before: &[LockedPackage],
    after: &[LockedPackage],
) -> Vec<(String, Option<Version>, Option<Version>)> {
    let mut names: BTreeSet<&str> = before.iter().map(|p| p.name.as_str()).collect();
    names.extend(after.iter().map(|p| p.name.as_str()));
    let version = |list: &[LockedPackage], n: &str| {
        list.iter().find(|p| p.name == n).map(|p| p.version.clone())
    };
    names
        .into_iter()
        .filter_map(|n| {
            let (b, a) = (version(before, n), version(after, n));
            // Two versions that differ only in their build information are not the same
            let same = match (&b, &a) {
                (Some(x), Some(y)) => x.to_string() == y.to_string(),
                (None, None) => true,
                _ => false,
            };
            (!same).then(|| (n.to_string(), b, a))
        })
        .collect()
}

/// Resolves the dependencies of the root with what `provider` reads: the packages of the
/// solution in name order, with their sources (`docs/spec/packages.md` 5, 7.1). Those that need a
/// newer puy than `toolchain`, or than this one, are not chosen.
fn solve(
    provider: &mut Provider<'_>,
    root: &Root<'_>,
    lock: Option<&Lock>,
    toolchain: &Version,
) -> Result<Vec<LockedPackage>, Failure> {
    let manifest = provider.manifest;
    provider.assign_root().map_err(|diagnostics| Failure {
        diagnostics,
        conflict: None,
    })?;
    let mut root_deps = Vec::new();
    for d in &manifest.dependencies {
        let set = d
            .version
            .as_ref()
            .map_or_else(VersionSet::full, |(_, set)| set.clone());
        root_deps.push((d.name.clone(), set));
    }
    let root_package = resolve::Root {
        name: root.name.clone(),
        version: root.version.clone(),
        dependencies: root_deps,
    };
    let options = resolve::Options {
        locked: lock
            .map(|l| {
                l.packages
                    .iter()
                    .map(|p| (p.name.clone(), p.version.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        upgrade: provider.upgrade.clone(),
        toolchain: toolchain.clone().min(Version::current()),
    };
    let solution = match resolve::resolve(provider, &root_package, &options) {
        Ok(s) => s,
        Err(resolve::ResolveError::Provider(diagnostics)) => {
            return Err(Failure {
                diagnostics,
                conflict: None,
            });
        }
        Err(resolve::ResolveError::NoSolution(why)) => {
            return Err(no_solution(provider, &root_package, &options, &why));
        }
    };
    let mut locked = Vec::new();
    for (name, version) in &solution {
        let source = provider.assigned[name].clone();
        let sha256 = source.has_index().then(|| {
            provider.indexes[&source.locked()][name]
                .iter()
                .find(|e| e.version == *version)
                .map(|e| e.sha256.clone())
                .expect("a resolved version is listed")
        });
        let commit = provider.gits.get(&source).map(|g| g.commit.clone());
        let mut dependencies = provider
            .names
            .get(&(name.clone(), version.to_string()))
            .cloned()
            .unwrap_or_default();
        dependencies.sort();
        locked.push(LockedPackage {
            name: name.clone(),
            version: version.clone(),
            source: source.locked(),
            sha256,
            commit,
            dependencies,
        });
    }
    Ok(locked)
}

/// Where the bytes of an archive come from when it is not in the cache.
enum Origin {
    /// A file of a local repository
    File(String),
    /// Downloaded from an HTTP index into a temporary file of the cache, or why it was not
    Downloaded(Result<std::path::PathBuf, String>),
    /// Nowhere: it was in the cache when the downloads were chosen
    Cached,
}

/// The directory of the archives in the cache (`docs/spec/packages.md` 6.4).
fn archives_dir(what: &str) -> Result<std::path::PathBuf, Box<Diagnostic>> {
    crate::config::puy_home()
        .map(|h| h.join("cache").join("archives"))
        .ok_or_else(|| {
            Box::new(
                e2512(format!("cannot fetch {what}: no home directory"), None)
                    .with_note("set `PUY_HOME` to the directory for the cache of puy"),
            )
        })
}

/// The archives downloaded by SHA-256: the temporary file, or why it could not be downloaded.
type Downloads = BTreeMap<String, Result<std::path::PathBuf, String>>;

/// Downloads at the same time the archives of the HTTP indexes the cache does not have, into
/// temporary files of the cache: by SHA-256, the file or why it could not be downloaded.
fn download<'a>(
    provider: &Provider<'_>,
    locked: &'a [LockedPackage],
    offline: bool,
) -> Result<Downloads, (&'a LockedPackage, Box<Diagnostic>)> {
    let mut requests = Vec::new();
    let mut shas = Vec::new();
    for p in locked {
        let source = &provider.assigned[&p.name];
        if !source.has_index() {
            continue;
        }
        let SourceLocation::Url(url) = provider.location(source) else {
            continue;
        };
        let entry = provider.indexes[&source.locked()][&p.name]
            .iter()
            .find(|e| e.version == p.version)
            .expect("a resolved version");
        let what = format!("`{}` {}", p.name, p.version);
        let dir = archives_dir(&what).map_err(|d| (p, d))?;
        let cached = dir.join(format!("{}.tar.gz", entry.sha256));
        if cached.exists() || shas.contains(&entry.sha256) {
            continue;
        }
        if offline {
            return Err((
                p,
                Box::new(e2512(
                    format!(
                        "cannot fetch {what}: it is not in the cache, and the network is not used (`--offline`)"
                    ),
                    None,
                )),
            ));
        }
        std::fs::create_dir_all(&dir).map_err(|e| {
            (
                p,
                Box::new(e2512(
                    format!(
                        "cannot fetch {what}: `{}`: {}",
                        dir.display(),
                        puy_host::HostError::from_io(&e).fixed_text()
                    ),
                    None,
                )),
            )
        })?;
        requests.push(http::Request {
            url: format!("{url}{}", entry.archive),
            dest: dir.join(format!(
                "{}.tar.gz.tmp{}",
                entry.sha256,
                crate::temporary::process_number()
            )),
            etag: String::new(),
            last_modified: String::new(),
        });
        shas.push(entry.sha256.clone());
    }
    let responses = match http::get(&requests) {
        Ok(r) => r.into_iter().map(Ok).collect(),
        Err(why) => vec![Err(why); requests.len()],
    };
    Ok(shas
        .into_iter()
        .zip(requests)
        .zip(responses)
        .map(|((sha, request), response)| {
            let got = match response {
                Ok(r) if r.status == 200 => Ok(request.dest),
                Ok(r) => {
                    let _ = std::fs::remove_file(&request.dest);
                    Err(format!("`{}`: {}", request.url, r.failure()))
                }
                Err(why) => {
                    let _ = std::fs::remove_file(&request.dest);
                    Err(why)
                }
            };
            (sha, got)
        })
        .collect())
}

/// Puts the archive of `entry` (from `from`) into the cache, unless it is there, and reads it.
/// Whether it was fetched now.
fn fetch(name: &str, entry: &IndexEntry, from: Origin) -> Result<(Archive, bool), Box<Diagnostic>> {
    let what = format!("`{name}` {}", entry.version);
    let cache = archives_dir(&what)?;
    let cached = cache.join(format!("{}.tar.gz", entry.sha256));
    let cannot = |e: &std::io::Error, path: &std::path::Path| {
        e2512(
            format!(
                "cannot fetch {what}: `{}`: {}",
                path.display(),
                puy_host::HostError::from_io(e).fixed_text()
            ),
            None,
        )
    };
    let read = |bytes: &[u8]| {
        Archive::read(bytes)
            .map_err(|why| Box::new(e2512(format!("invalid archive of {what}: {why}"), None)))
    };
    if let Ok(b) = std::fs::read(&cached) {
        crate::cache::touch(&cached);
        if let Origin::Downloaded(Ok(tmp)) = &from {
            let _ = std::fs::remove_file(tmp);
        }
        return Ok((read(&b)?, false));
    }
    let (bytes, shown, tmp) = match from {
        Origin::File(path) => (
            std::fs::read(&path).map_err(|e| cannot(&e, std::path::Path::new(&path)))?,
            path,
            None,
        ),
        Origin::Downloaded(Ok(tmp)) => (
            std::fs::read(&tmp).map_err(|e| cannot(&e, &tmp))?,
            tmp.to_string_lossy().into_owned(),
            Some(tmp),
        ),
        Origin::Downloaded(Err(why)) => {
            return Err(Box::new(e2512(format!("cannot fetch {what}: {why}"), None)));
        }
        Origin::Cached => {
            return Err(Box::new(cannot(
                &std::io::Error::from(std::io::ErrorKind::NotFound),
                &cached,
            )));
        }
    };
    let discard = || {
        if let Some(t) = &tmp {
            let _ = std::fs::remove_file(t);
        }
    };
    let actual = archive::sha256_hex(&bytes);
    if actual != entry.sha256 {
        discard();
        let shown = match &tmp {
            Some(_) => "the archive downloaded".to_string(),
            None => format!("`{shown}`"),
        };
        return Err(Box::new(
            e2512(
                format!("the archive of {what} does not match its SHA-256"),
                None,
            )
            .with_note(format!("`index.json` says `{}`", entry.sha256))
            .with_note(format!("{shown} has `{actual}`")),
        ));
    }
    let archive = read(&bytes).inspect_err(|_| discard())?;
    std::fs::create_dir_all(&cache).map_err(|e| cannot(&e, &cache))?;
    match tmp {
        Some(t) => std::fs::rename(&t, &cached).map_err(|e| {
            let _ = std::fs::remove_file(&t);
            cannot(&e, &cached)
        })?,
        None => write_atomically(&cached, &bytes).map_err(|e| cannot(&e, &cached))?,
    }
    Ok((archive, true))
}

/// The route from the root to each package of the resolution (the first found, breadth first).
fn routes(
    root: &str,
    manifest: &Manifest,
    locked: &[LockedPackage],
) -> BTreeMap<String, Vec<String>> {
    let deps = |name: &str| -> Vec<String> {
        if name == root {
            manifest
                .dependencies
                .iter()
                .map(|d| d.name.clone())
                .collect()
        } else {
            locked
                .iter()
                .find(|p| p.name == name)
                .map(|p| p.dependencies.clone())
                .unwrap_or_default()
        }
    };
    let mut routes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    routes.insert(root.to_string(), vec![root.to_string()]);
    let mut queue = vec![root.to_string()];
    let mut seen = BTreeSet::new();
    while !queue.is_empty() {
        let mut next = Vec::new();
        for n in queue {
            if !seen.insert(n.clone()) {
                continue;
            }
            for d in deps(&n) {
                if !routes.contains_key(&d) {
                    let mut r = routes[&n].clone();
                    r.push(d.clone());
                    routes.insert(d.clone(), r);
                    next.push(d);
                }
            }
        }
        queue = next;
    }
    routes
}

/// The place of the dependency of the root that brings the package `name` into the project.
fn brought_by(
    routes: &BTreeMap<String, Vec<String>>,
    manifest: &Manifest,
    name: &str,
) -> Option<Span> {
    let direct = routes.get(name)?.get(1)?;
    manifest
        .dependencies
        .iter()
        .find(|d| &d.name == direct)
        .map(|d| d.span)
}

/// E2510: the prefixes of two packages of the project overlap (`docs/spec/packages.md` 3.2).
fn check_prefixes(root_info: &Root<'_>, locked: &[LockedPackage]) -> Result<(), Box<Diagnostic>> {
    let (root, manifest) = (root_info.name.as_str(), root_info.manifest);
    // A script has no units of its own, so no prefix
    let names: Vec<&str> = std::iter::once(root)
        .filter(|_| !root_info.script)
        .chain(locked.iter().map(|p| p.name.as_str()))
        .collect();
    let routes = routes(root, manifest, locked);
    for (i, a) in names.iter().enumerate() {
        for b in &names[i + 1..] {
            let (pa, pb) = (manifest::unit_prefix(a), manifest::unit_prefix(b));
            let (la, lb) = (pa.to_ascii_lowercase(), pb.to_ascii_lowercase());
            let overlap = la == lb
                || lb.strip_prefix(&la).is_some_and(|r| r.starts_with('.'))
                || la.strip_prefix(&lb).is_some_and(|r| r.starts_with('.'));
            if !overlap {
                continue;
            }
            // At the dependency of the root that brings the later package
            let mut d = e2510(
                format!("the prefixes of the packages `{a}` (`{pa}`) and `{b}` (`{pb}`) overlap"),
                brought_by(&routes, manifest, b),
            );
            for n in [a, b] {
                if let Some(r) = routes.get(*n).filter(|_| *n != root) {
                    let r: Vec<String> = r.iter().map(|x| format!("`{x}`")).collect();
                    d = d.with_note(format!("`{n}` comes in through {}", r.join(" -> ")));
                }
            }
            return Err(Box::new(d.with_note(
                "the units of a package are found by the prefix of their names, so no prefix may be another or start another",
            )));
        }
    }
    Ok(())
}

fn e2510(message: String, span: Option<Span>) -> Diagnostic {
    let d = Diagnostic::new(Code::E(2510), Severity::Error, message, Stage::Driver);
    match span {
        Some(s) => d.with_primary(s, ""),
        None => d,
    }
}

/// E2512 for dependencies that have no solution: the explanation, and the direct dependencies
/// whose range, relaxed alone, gives a solution (`docs/spec/packages.md` 5.5).
fn no_solution(
    provider: &mut Provider<'_>,
    root: &resolve::Root,
    options: &resolve::Options,
    why: &resolve::NoSolution,
) -> Failure {
    let involved = why.packages();
    let first = provider
        .manifest
        .dependencies
        .iter()
        .find(|d| involved.contains(&d.name));
    let whose = if root.name == WORKSPACE_ROOT {
        "the workspace".to_string()
    } else {
        format!("`{}`", root.name)
    };
    let mut d = e2512(
        format!("cannot resolve the dependencies of {whose}"),
        first.map(|d| d.span),
    );
    // One note per line of the explanation, without the blank lines between its branches and
    // the indentation that aligns the numbered lines
    for line in why
        .text()
        .lines()
        .map(str::trim_start)
        .filter(|l| !l.is_empty())
    {
        d = d.with_note(line.to_string());
    }
    // Relax each direct dependency of the conflict alone and solve again
    for (i, (name, _)) in root.dependencies.iter().enumerate() {
        if !involved.contains(name) {
            continue;
        }
        let mut relaxed = root.dependencies.clone();
        relaxed[i].1 = VersionSet::full();
        let try_root = resolve::Root {
            name: root.name.clone(),
            version: root.version.clone(),
            dependencies: relaxed,
        };
        if let Ok(solution) = resolve::resolve(provider, &try_root, options)
            && let Some(v) = solution.get(name)
        {
            d = d.with_note(format!(
                "`\"{name}\" = \"{}\"` in `[dependencies]` resolves them (with `{name}` {v})",
                caret(v)
            ));
        }
    }
    // (Not for an explanation that is dropped, since the HTTP indexes are asked for again)
    let asked_again = provider.stale && provider.mode == IndexMode::Cached;
    if !asked_again && let Some(v) = sufficient_toolchain(provider, root, options, why) {
        if options.toolchain < Version::current() {
            d = d.with_note(format!(
                "the dependencies are chosen for puy `{}`, the one in `{}`",
                options.toolchain, provider.root_info.lock_name
            ));
        }
        d.notes.extend(provider.toolchain_notes(&v));
    }
    Failure {
        diagnostics: vec![d],
        conflict: Some(why.json()),
    }
}

/// The version of puy that resolves what failed for `why`, when the versions that need a newer puy
/// are the reason: the lowest one they need, or, when more of them are met then, the next one.
fn sufficient_toolchain(
    provider: &mut Provider<'_>,
    root: &resolve::Root,
    options: &resolve::Options,
    why: &resolve::NoSolution,
) -> Option<Version> {
    let mut options = options.clone();
    let mut next = why.lowest_toolchain();
    while let Some(v) = next.filter(|v| *v > options.toolchain) {
        options.toolchain = v.clone();
        // What was tried before may have put the packages elsewhere
        provider.assign_root().ok()?;
        next = match resolve::resolve(provider, root, &options) {
            Ok(_) => return Some(v),
            Err(resolve::ResolveError::NoSolution(why)) => why.lowest_toolchain(),
            Err(resolve::ResolveError::Provider(_)) => None,
        };
    }
    None
}

/// The range `puy add` writes for a version (`^MAJOR.MINOR`, `^0.MINOR.PATCH` for `0.x`).
pub(crate) fn caret(v: &Version) -> String {
    if v.major == 0 {
        format!("^0.{}.{}", v.minor, v.patch)
    } else {
        format!("^{}.{}", v.major, v.minor)
    }
}

/// Serves the units of the archives from memory (`docs/spec/packages.md` 6.4: the archives are
/// never extracted) and the other files from the file system.
#[derive(Default)]
pub struct PackageProvider {
    /// The root of each archive's package (`@acme/json@1.2.0/`) and its files
    archives: Vec<(String, Archive)>,
}

impl PackageProvider {
    /// The files of the archive of the package whose root is `root` (`@acme/json@1.2.0/`).
    pub fn files_of(&self, root: &str) -> Option<&Archive> {
        self.archives
            .iter()
            .find(|(r, _)| r == root)
            .map(|(_, a)| a)
    }

    fn archive(&self, path: &str) -> Option<(&Archive, String)> {
        let path = normalize_path(path);
        self.archives.iter().find_map(|(root, a)| {
            let base = root.trim_end_matches('/');
            if path == base {
                Some((a, String::new()))
            } else {
                path.strip_prefix(root.as_str())
                    .map(|rest| (a, rest.to_string()))
            }
        })
    }
}

impl SourceProvider for PackageProvider {
    fn read(&mut self, path: &str) -> Result<Vec<u8>, puy_host::HostError> {
        (&*self).read(path)
    }

    fn list(&mut self, dir: &str) -> Result<Vec<String>, puy_host::HostError> {
        (&*self).list(dir)
    }

    fn list_with_links(
        &mut self,
        dir: &str,
    ) -> Result<(Vec<String>, Vec<String>), puy_host::HostError> {
        (&*self).list_with_links(dir)
    }

    fn canonicalize(&mut self, path: &str) -> Result<String, puy_host::HostError> {
        (&*self).canonicalize(path)
    }
}

/// Reading changes nothing: threads that compile at the same time share one provider.
impl SourceProvider for &PackageProvider {
    fn read(&mut self, path: &str) -> Result<Vec<u8>, puy_host::HostError> {
        match self.archive(path) {
            Some((a, rest)) => a.files.get(&rest).cloned().ok_or_else(|| {
                puy_host::HostError::new(
                    puy_host::HostErrorKind::NotFound,
                    format!("{path}: file not found"),
                )
            }),
            None => crate::runtime::FileSourceProvider.read(path),
        }
    }

    fn list(&mut self, dir: &str) -> Result<Vec<String>, puy_host::HostError> {
        self.list_with_links(dir).map(|(files, _)| files)
    }

    fn list_with_links(
        &mut self,
        dir: &str,
    ) -> Result<(Vec<String>, Vec<String>), puy_host::HostError> {
        match self.archive(dir) {
            Some((a, rest)) => {
                let prefix = as_prefix(&rest);
                let files = a
                    .files
                    .keys()
                    .filter_map(|p| p.strip_prefix(prefix.as_str()).map(str::to_string))
                    .collect();
                Ok((files, Vec::new()))
            }
            None => crate::runtime::FileSourceProvider.list_with_links(dir),
        }
    }

    fn canonicalize(&mut self, path: &str) -> Result<String, puy_host::HostError> {
        match self.archive(path) {
            Some(_) => Ok(normalize_path(path)),
            None => crate::runtime::FileSourceProvider.canonicalize(path),
        }
    }
}

/// The text of `puy sync` / `lock` / `add` / `remove --format json` (`docs/spec/packages.md`
/// 9.4, 9.5): `add` and `remove` also have the packages that changed.
pub fn result_json(
    command: &str,
    prepared: Option<&Prepared>,
    conflict: Option<&str>,
    diagnostics: &str,
) -> String {
    let changes = matches!(command, "add" | "remove").then(|| {
        let list: Vec<String> = prepared
            .map(|p| changes(&p.previous, &p.locked))
            .unwrap_or_default()
            .iter()
            .map(|(n, b, a)| {
                let v = |v: &Option<Version>| {
                    v.as_ref()
                        .map_or("null".to_string(), |v| json_string(&v.to_string()))
                };
                format!(
                    "{{\"name\":{},\"from\":{},\"to\":{}}}",
                    json_string(n),
                    v(b),
                    v(a)
                )
            })
            .collect();
        format!(",\"changes\":[{}]", list.join(","))
    });
    let packages: Vec<String> = prepared
        .map(|p| {
            p.locked
                .iter()
                .map(|l| {
                    let fetched = p.fetched.contains(&format!("{} {}", l.name, l.version));
                    format!(
                        "{{\"name\":{},\"version\":{},\"source\":{},\"fetched\":{fetched}}}",
                        json_string(&l.name),
                        json_string(&l.version.to_string()),
                        json_string(&l.source)
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let extensions: Vec<String> = prepared
        .map(|p| {
            p.locked_extensions
                .iter()
                .map(|e| {
                    format!(
                        "{{\"name\":{},\"version\":{},\"source\":{},\"sha256\":{}}}",
                        json_string(&e.name),
                        json_string(&e.version.to_string()),
                        json_string(&e.source),
                        json_string(&e.sha256)
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let warnings: Vec<String> = prepared
        .map(|p| p.warnings.iter().map(|w| json_string(w)).collect())
        .unwrap_or_default();
    format!(
        "{{\"schema\":\"puy.{command}/1\",\"ok\":{}{},\"packages\":[{}],\"extensions\":[{}],\"warnings\":[{}],\"conflict\":{},\"diagnostics\":{diagnostics}}}",
        prepared.is_some(),
        changes.unwrap_or_default(),
        packages.join(","),
        extensions.join(","),
        warnings.join(","),
        conflict.unwrap_or("null")
    )
}

#[cfg(test)]
mod tests {
    use super::{LockedPackage, Version, join, lock_text, parse_index};

    // Paths are joined and folded as text; an absolute path stands alone.
    #[test]
    fn joined_paths() {
        for (dir, path, joined) in [
            ("", "../util", "../util"),
            ("../util", "../json", "../json"),
            ("libs/a", "./b", "libs/a/b"),
            ("x", "/srv/repo", "/srv/repo"),
        ] {
            assert_eq!(join(dir, path), joined, "{dir} + {path}");
        }
    }

    // The lock file lists the packages with their sources, hashes and dependencies.
    #[test]
    fn lock_file_text() {
        let text = lock_text(
            &Version::current(),
            &[LockedPackage {
                name: "@acme/json".into(),
                version: Version::parse("1.2.0").expect("valid"),
                source: "local+../repo".into(),
                sha256: Some("ab".repeat(32)),
                commit: None,
                dependencies: vec!["@acme/text".into()],
            }],
            &[],
        );
        let expected = format!(
            "# This file is generated by `puy`. Do not edit it by hand.\nversion = 1\n\
             toolchain = \"{}\"\n\n[[package]]\nname = \"@acme/json\"\nversion = \"1.2.0\"\n\
             source = \"local+../repo\"\nsha256 = \"{}\"\ndependencies = [\"@acme/text\"]\n",
            Version::current(),
            "ab".repeat(32)
        );
        assert_eq!(text, expected);
    }

    // The errors of `index.json` name what is wrong.
    #[test]
    fn index_errors() {
        let sha = "0".repeat(64);
        for (text, why) in [
            ("{}", "missing `schema`"),
            (r#"{"schema": 2, "packages": {}}"#, "unknown `schema` 2"),
            (r#"{"schema": 1}"#, "`packages` must be an object"),
            (
                r#"{"schema": 1, "packages": {"a": [{"version": "1.0"}]}}"#,
                "invalid `version` in `packages.a[0]`",
            ),
            (
                &format!(
                    r#"{{"schema": 1, "packages": {{"a": [{{"version": "1.0.0", "archive": "../x.tar.gz", "sha256": "{sha}"}}]}}}}"#
                ),
                "`archive` in `packages.a[0]` must be a path inside the repository",
            ),
        ] {
            assert_eq!(
                parse_index(text.as_bytes()).err().as_deref(),
                Some(why),
                "{text}"
            );
        }
    }
}
