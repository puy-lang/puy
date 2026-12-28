//! `puy.toml` and inline metadata (`(*! puy` ... `*)`): both are read here, with `puy-toml`, into
//! one [`Manifest`] (`docs/spec/packages.md` 1, `docs/design/packages.md` 2.1).
//!
//! The shape of inline metadata (its first line, its TOML and its keys) is E2507; the contents of
//! either (types, required keys, `[package]`, `[dependencies]`, `[warnings]` and `[runtime]`) are
//! E2513; a `toolchain` this puy does not satisfy is E2514. The dependencies are resolved by `deps`.

#[cfg(not(target_os = "wasi"))]
use crate::prebuilt::link::Fixed;
use crate::prebuilt::link::Libc;
use crate::runtime::{ConfigValue, RuntimeConfig, SETTINGS, SettingSpec};
use crate::semver::VersionSet;
use puy_core::diagnostics::codes::{self, similar_name};
use puy_core::diagnostics::{Code, Diagnostic, Fix, Severity, Stage, TextEdit};
use puy_core::directives::WarnState;
use puy_core::package::{EDITIONS, NameError, check_name};
use puy_core::source::{FileId, Span, TextRange, normalize_path};
use puy_toml::{Item, Table, Value};
use std::cmp::Ordering;
use std::ops::Range;

/// The top-level keys of `puy.toml` read now.
const PROJECT_KEYS: &[&str] = &[
    "package",
    "dependencies",
    "warnings",
    "runtime",
    "sources",
    "fmt",
    "executable",
    "translations",
    "tasks",
    "workspace",
    "extensions",
    "web",
    "test",
];

/// The top-level tables a workspace root cannot have, with the table that stands for each
/// (`docs/spec/packages.md` 8.1): a workspace root is not a package.
const NOT_IN_WORKSPACE_ROOT: &[(&str, &str)] = &[
    ("dependencies", "`[workspace.dependencies]`"),
    ("warnings", "`[workspace.warnings]`"),
    ("runtime", "`[workspace.runtime]`"),
    ("sources", "`[workspace.sources]`"),
    ("fmt", "`[workspace.fmt]`"),
    ("executable", "the `puy.toml` of a member"),
    ("translations", "the `puy.toml` of a member"),
    ("extensions", "`[workspace.extensions]`"),
    ("web", "the `puy.toml` of a member"),
    ("test", "the `puy.toml` of a member"),
];

/// The keys of `[workspace]` (`docs/spec/packages.md` 8.1).
const WORKSPACE_KEYS: &[&str] = &[
    "members",
    "package",
    "dependencies",
    "sources",
    "warnings",
    "runtime",
    "fmt",
    "extensions",
];

/// The keys of `[package]` a member can take from `[workspace.package]` with `{ workspace = true }`
/// (`docs/spec/packages.md` 8.2).
const INHERITED_KEYS: &[&str] = &[
    "version",
    "edition",
    "toolchain",
    "license",
    "license-file",
    "description",
    "repository",
    "authors",
];

/// The keys of a task written as a table (`docs/spec/packages.md` 8.4).
const TASK_KEYS: &[&str] = &["cmd", "commands", "depends", "dir", "env"];

/// The keys of `[executable]` and `[executable.<name>]` (`docs/spec/build.md` 2.6). They change
/// the executables of Windows (chapter 3), but for `linux-libc` and `separate-extensions`; `puy
/// build` checks them on every target.
const EXECUTABLE_KEYS: &[&str] = &[
    "icon",
    "subsystem",
    "dpi-aware",
    "require-admin",
    "product-name",
    "company",
    "copyright",
    "linux-libc",
    "separate-extensions",
    "resources",
    "resources-gzip",
];

/// The top-level keys of inline metadata (requirements §9.3).
const INLINE_KEYS: &[&str] = &[
    "toolchain",
    "edition",
    "dependencies",
    "executable",
    "runtime",
    "resources",
    "resources-gzip",
];

/// The keys of `[package]` (`docs/design/packages.md` 2.2).
const PACKAGE_KEYS: &[&str] = &[
    "name",
    "version",
    "edition",
    "toolchain",
    "license",
    "license-file",
    "description",
    "repository",
    "authors",
    "include",
    "exclude",
    "resources",
    "resources-gzip",
];

/// The keys of a dependency written as a table (`docs/design/packages.md` 2.3).
const DEPENDENCY_KEYS: &[&str] = &[
    "version",
    "path",
    "source",
    "git",
    "tag",
    "rev",
    "branch",
    "workspace",
];

/// The keys of an extension crate written as a table (`docs/spec/build.md` 6.1).
const EXTENSION_KEYS: &[&str] = &["version", "path", "git", "tag", "rev", "branch", "features"];

/// What `puy.toml` or inline metadata says. The warnings and the runtime settings are used; the
/// items that use packages and dependencies (M5-303 and later) read the rest.
#[derive(Debug, Default)]
pub struct Manifest {
    /// `[package]` (`None` in inline metadata)
    pub package: Option<Package>,
    /// The edition of the code: `package.edition`, or `edition` of inline metadata (the latest
    /// when it does not say)
    pub edition: String,
    /// `package.toolchain`, or `toolchain` of inline metadata
    pub toolchain: Option<Version>,
    /// `[dependencies]` in the order written
    pub dependencies: Vec<Dependency>,
    /// `[warnings]` (`docs/spec/packages.md` 2.1): the state of each warning named
    pub warnings: Vec<(Code, WarnState)>,
    /// `[runtime]` (`docs/spec/packages.md` 2.2), as the environment variables write the values
    pub runtime: RuntimeConfig,
    /// `[sources]` (`docs/spec/packages.md` 6.1): the named sources, in the order written
    pub sources: Vec<NamedSource>,
    /// `sources.default`: the source of the dependencies that name none
    pub default_source: Option<String>,
    /// `exclude` of `[fmt]` (`docs/spec/fmt.md` 6.6): the files `puy fmt` leaves alone
    pub fmt_exclude: Vec<String>,
    /// `markdown` of `[test]` (`docs/spec/doc-comments.md` 9.1): the Markdown files whose
    /// examples `puy test` checks
    pub test_markdown: Vec<ResourceGlob>,
    /// The names of the tables `[executable.<name>]` (`docs/spec/build.md` 2.6), with where each
    /// is written: `puy build` checks that each names a program of `bin/`
    pub executable_programs: Vec<(String, Span)>,
    /// `resources` of `[package]`, or at the top of inline metadata (`docs/spec/build.md` 5.1)
    pub resources: Vec<ResourceGlob>,
    /// `resources` of `[executable]`: added for every program
    pub executable_resources: Vec<ResourceGlob>,
    /// `resources` of each `[executable.<name>]`: added for that program of `bin/`
    pub program_resources: Vec<(String, Vec<ResourceGlob>)>,
    /// `resources-gzip` (`docs/spec/build.md` 5.5) of `[package]` or the top of inline metadata,
    /// of `[executable]`, and of each `[executable.<name>]`: the files kept as gzip
    pub resources_gzip: Vec<ResourceGlob>,
    pub executable_resources_gzip: Vec<ResourceGlob>,
    pub program_resources_gzip: Vec<(String, Vec<ResourceGlob>)>,
    /// The other keys of `[executable]` (`docs/spec/build.md` 2.6)
    pub executable: ExecutableKeys,
    /// The other keys of each `[executable.<name>]`: over `[executable]` for that program
    pub program_executables: Vec<(String, ExecutableKeys)>,
    /// `dir` of `[translations]` (`docs/spec/packages.md` 10.4): the folder of the translations
    /// (from the root, with `/`), when the table is written
    pub translations: Option<String>,
    /// `[tasks]` (`docs/spec/packages.md` 8.4), in the order written
    pub tasks: Vec<Task>,
    /// `[workspace]` of a workspace root (`docs/spec/packages.md` 8.1)
    pub workspace: Option<WorkspaceTable>,
    /// The crates of `[extensions]` (`docs/spec/build.md` 6.1), in the order written
    pub extensions: Vec<ExtensionCrate>,
    /// The prebuilt extensions of `[extensions]` (`docs/spec/build.md` 6.9), in the order written
    pub prebuilt: Vec<PrebuiltExtension>,
    /// `output` of `[web]` (`docs/spec/build.md` 2.2): the folder of the outputs of `web` instead
    /// of `dist/web/`, from the root (with `/`, without the last `/`)
    pub web_output: Option<String>,
}

/// An extension crate of `[extensions]` or `[workspace.extensions]` (`docs/spec/build.md` 6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionCrate {
    /// The name of the Rust crate (its key)
    pub name: String,
    /// `version`: a version requirement of Cargo, as written
    pub version: Option<String>,
    pub source: ExtensionSource,
    /// `features`, in the order written
    pub features: Vec<String>,
}

/// A prebuilt extension of `[extensions]` or `[workspace.extensions]`: `name = { prebuilt = "…" }`
/// (`docs/spec/build.md` 6.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrebuiltExtension {
    pub name: String,
    /// The package (`.puyext`) or its unpacked folder, as written: from the folder of the
    /// `puy.toml`
    pub path: String,
    /// Where its name is written (the place of E2517)
    pub span: Span,
}

/// Where an extension crate comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionSource {
    /// crates.io (only `version`)
    Registry,
    /// `path`, as written: from the folder of the `puy.toml`
    Path(String),
    /// `git`, with `tag`, `rev` or `branch`
    Git { url: String, reference: GitRef },
}

/// A task of `[tasks]` (`docs/spec/packages.md` 8.4).
#[derive(Debug, Clone)]
pub struct Task {
    pub name: String,
    /// The commands, in order: each is the program and its arguments
    pub commands: Vec<Vec<String>>,
    /// The tasks run first
    pub depends: Vec<String>,
    /// The working directory, from the directory of `puy.toml`
    pub dir: Option<String>,
    /// The environment variables added
    pub env: Vec<(String, String)>,
}

/// `[workspace.package]`: the values the members can take (`docs/spec/packages.md` 8.2).
#[derive(Debug, Clone, Default)]
pub struct WorkspacePackage {
    pub version: Option<Version>,
    pub edition: Option<String>,
    pub toolchain: Option<Version>,
    pub license: Option<String>,
    pub license_file: Option<String>,
    pub description: Option<String>,
    pub repository: Option<String>,
    pub authors: Option<Vec<String>>,
}

/// `[workspace]` of a workspace root (`docs/spec/packages.md` 8.1, 8.2).
#[derive(Debug, Clone, Default)]
pub struct WorkspaceTable {
    /// The folders of the members, from the root (with `/`, without one at the end), with where
    /// each is written
    pub members: Vec<(String, Span)>,
    pub package: WorkspacePackage,
    /// The dependencies the members take with `workspace = true` (paths from the root)
    pub dependencies: Vec<Dependency>,
    pub sources: Vec<NamedSource>,
    pub default_source: Option<String>,
    /// The defaults of the members' `[warnings]`, `[runtime]` and `exclude` of `[fmt]`
    pub warnings: Vec<(Code, WarnState)>,
    pub runtime: RuntimeConfig,
    pub fmt_exclude: Vec<String>,
    /// `[workspace.extensions]`: the extension crates of every member (`docs/spec/build.md` 6.1)
    pub extensions: Vec<ExtensionCrate>,
    /// Its prebuilt extensions (`docs/spec/build.md` 6.9)
    pub prebuilt: Vec<PrebuiltExtension>,
}

/// What a member's `puy.toml` is read with: its workspace (`docs/spec/packages.md` 8.2).
pub struct MemberContext<'a> {
    /// The member's folder from the working directory, for `web.output` (docs/spec/build.md 2.2).
    dir: std::path::PathBuf,
    pub table: &'a WorkspaceTable,
    /// The package name and the folder (from the root) of each member whose name was read
    pub members: Vec<(String, String)>,
    /// From the folder of the member to the root (`../`, `../../`, ...)
    pub to_root: String,
}

/// The folder of the translations when `[translations]` does not name one.
pub const DEFAULT_TRANSLATIONS_DIR: &str = "locales";

/// A pattern of `resources` (`docs/spec/build.md` 5.1) or of another key, with where it is
/// written (for W0039, or the error of a pattern that names nothing).
#[derive(Debug, Clone)]
pub struct ResourceGlob {
    pub pattern: String,
    pub span: Span,
}

/// The keys of `[executable]` or of a program's table (`docs/spec/build.md` 2.6) other than
/// `resources`, and their command-line overrides. Only explicitly specified values are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutableKeys {
    pub icon: Option<ExecutableSetting<String>>,
    pub subsystem: Option<ExecutableSetting<String>>,
    pub dpi_aware: Option<ExecutableSetting<bool>>,
    pub require_admin: Option<ExecutableSetting<bool>>,
    pub product_name: Option<ExecutableSetting<String>>,
    pub company: Option<ExecutableSetting<String>>,
    pub copyright: Option<ExecutableSetting<String>>,
    /// The libc of the runtime on Linux (`docs/spec/build.md` 6.11); `--target` names it in the
    /// arguments
    pub linux_libc: Option<ExecutableSetting<Libc>>,
    /// Whether the libraries of the prebuilt extensions are next to the executable, not in it
    /// (`docs/spec/build.md` 6.11)
    pub separate_extensions: Option<ExecutableSetting<bool>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutableSetting<T> {
    pub value: T,
    pub source: ExecutableSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutableSource {
    Argument,
    Package,
    Program(String),
    Inline,
}

impl ExecutableSource {
    pub fn setting<T>(&self, value: T) -> ExecutableSetting<T> {
        ExecutableSetting {
            value,
            source: self.clone(),
        }
    }

    /// Where the key `name` is written.
    #[cfg(not(target_os = "wasi"))]
    pub fn place(&self, name: &str) -> std::borrow::Cow<'static, str> {
        match self {
            ExecutableSource::Argument => format!("--{name}").into(),
            ExecutableSource::Package => "puy.toml [executable]".into(),
            ExecutableSource::Program(program) => format!("puy.toml [executable.{program}]").into(),
            ExecutableSource::Inline => "inline [executable]".into(),
        }
    }
}

/// A key in the build report (`docs/spec/build.md` 2.7). Boolean values also have a string
/// representation in the JSON report; only TOML string values need quotes in the text report.
#[cfg(not(target_os = "wasi"))]
pub struct ReportedExecutableKey<'a> {
    pub name: &'static str,
    pub value: &'a str,
    pub quoted: bool,
    source: &'a ExecutableSource,
}

#[cfg(not(target_os = "wasi"))]
impl ReportedExecutableKey<'_> {
    pub fn source(&self) -> std::borrow::Cow<'_, str> {
        self.source.place(self.name)
    }
}

#[cfg(not(target_os = "wasi"))]
impl ExecutableKeys {
    /// The keys of `self`, with those of `base` where `self` has none.
    fn or(self, base: ExecutableKeys) -> ExecutableKeys {
        ExecutableKeys {
            icon: self.icon.or(base.icon),
            subsystem: self.subsystem.or(base.subsystem),
            dpi_aware: self.dpi_aware.or(base.dpi_aware),
            require_admin: self.require_admin.or(base.require_admin),
            product_name: self.product_name.or(base.product_name),
            company: self.company.or(base.company),
            copyright: self.copyright.or(base.copyright),
            linux_libc: self.linux_libc.or(base.linux_libc),
            separate_extensions: self.separate_extensions.or(base.separate_extensions),
        }
    }

    /// The libc `linux-libc` asks for, and where it is written.
    pub fn fixed_libc(&self) -> Option<Fixed> {
        self.linux_libc.as_ref().map(|key| Fixed {
            libc: key.value,
            by: format!("`linux-libc` ({})", key.source.place("linux-libc")),
        })
    }

    /// The specified keys of Windows in the order of the report, with the value and source that
    /// won.
    pub fn report(&self) -> impl Iterator<Item = ReportedExecutableKey<'_>> {
        fn string<'a>(
            name: &'static str,
            key: &'a ExecutableSetting<String>,
        ) -> ReportedExecutableKey<'a> {
            ReportedExecutableKey {
                name,
                value: &key.value,
                quoted: true,
                source: &key.source,
            }
        }
        fn flag<'a>(
            name: &'static str,
            key: &'a ExecutableSetting<bool>,
        ) -> ReportedExecutableKey<'a> {
            ReportedExecutableKey {
                name,
                value: if key.value { "true" } else { "false" },
                quoted: false,
                source: &key.source,
            }
        }
        [
            self.icon.as_ref().map(|k| string("icon", k)),
            self.subsystem.as_ref().map(|k| string("subsystem", k)),
            self.dpi_aware.as_ref().map(|k| flag("dpi-aware", k)),
            self.require_admin
                .as_ref()
                .map(|k| flag("require-admin", k)),
            self.product_name
                .as_ref()
                .map(|k| string("product-name", k)),
            self.company.as_ref().map(|k| string("company", k)),
            self.copyright.as_ref().map(|k| string("copyright", k)),
        ]
        .into_iter()
        .flatten()
    }
}

impl Manifest {
    /// The keys of `[executable]` for the program `program` (its name in `bin/`, if it is one
    /// there): the command line over its own table's over `[executable]`'s.
    #[cfg(not(target_os = "wasi"))]
    pub fn executable_of(&self, program: Option<&str>, args: &ExecutableKeys) -> ExecutableKeys {
        let keys = self
            .program_executables
            .iter()
            .filter(|(name, _)| Some(name.as_str()) == program)
            .fold(self.executable.clone(), |base, (_, own)| {
                own.clone().or(base)
            });
        args.clone().or(keys)
    }

    /// The patterns of `resources` of the program `program` (its name in `bin/`, if it is one
    /// there): `[package]`'s, `[executable]`'s, then its own table's.
    pub fn resources_of(&self, program: Option<&str>) -> Vec<ResourceGlob> {
        patterns_of(
            &self.resources,
            &self.executable_resources,
            &self.program_resources,
            program,
        )
    }

    /// The patterns of `resources-gzip` of the program `program` (`docs/spec/build.md` 5.5), as
    /// [`Manifest::resources_of`].
    pub fn resources_gzip_of(&self, program: Option<&str>) -> Vec<ResourceGlob> {
        patterns_of(
            &self.resources_gzip,
            &self.executable_resources_gzip,
            &self.program_resources_gzip,
            program,
        )
    }
}

/// The patterns of the package, of `[executable]`, then of the table of `program`.
fn patterns_of(
    package: &[ResourceGlob],
    executable: &[ResourceGlob],
    programs: &[(String, Vec<ResourceGlob>)],
    program: Option<&str>,
) -> Vec<ResourceGlob> {
    let mut out = package.to_vec();
    out.extend(executable.iter().cloned());
    if let Some(program) = program {
        for (name, globs) in programs {
            if name == program {
                out.extend(globs.iter().cloned());
            }
        }
    }
    out
}

/// A source named in `[sources]` (`docs/spec/packages.md` 6.1).
#[derive(Debug, Clone)]
pub struct NamedSource {
    pub name: String,
    pub location: SourceLocation,
}

/// Where a named source is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceLocation {
    /// The directory of a local repository, as written (relative to the directory of the file
    /// that names it, or absolute)
    Path(String),
    /// The URL of an HTTP index, ending with `/` (`docs/spec/packages.md` 6.6)
    Url(String),
}

#[derive(Debug, Default)]
pub struct Package {
    pub name: String,
    pub version: Option<Version>,
    pub license: Option<String>,
    pub license_file: Option<String>,
    pub description: Option<String>,
    pub repository: Option<String>,
    pub authors: Vec<String>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Dependency {
    /// The package name (of the right form; `docs/spec/packages.md` 3.1)
    pub name: String,
    /// The version range (`docs/spec/packages.md` 4.2), as written and as a set of versions
    pub version: Option<(String, VersionSet)>,
    pub source: DependencySource,
    /// Where its name is written in `puy.toml` (the place of E2510 and E2512)
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum DependencySource {
    /// The default source
    Default,
    /// A path, relative to the directory of `puy.toml` (or of the script)
    Path(String),
    /// A source named in `[sources]`
    Named(String),
    /// A Git repository (`docs/spec/packages.md` 6.7)
    Git { url: String, reference: GitRef },
}

/// What a Git dependency names in its repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum GitRef {
    /// The default branch
    Head,
    Tag(String),
    Rev(String),
    Branch(String),
}

/// A SemVer 2.0 version (`MAJOR.MINOR.PATCH`, a prerelease after `-`, build information after
/// `+`). Ordered by SemVer precedence, which ignores the build information.
#[derive(Clone, Debug)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// The dot-separated identifiers of the prerelease (empty for a release)
    pub pre: Vec<String>,
    pub build: Vec<String>,
}

impl Version {
    /// Parses a full version; `None` if `text` is not one (`1.2` and `v1.2.3` are not).
    pub fn parse(text: &str) -> Option<Version> {
        let (rest, build) = match text.split_once('+') {
            Some((r, b)) => (r, Some(b)),
            None => (text, None),
        };
        let (core, pre) = match rest.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (rest, None),
        };
        let mut parts = core.split('.');
        let major = numeric(parts.next()?)?;
        let minor = numeric(parts.next()?)?;
        let patch = numeric(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
            pre: identifiers(pre, true)?,
            build: identifiers(build, false)?,
        })
    }

    /// The version of this puy.
    pub fn current() -> Version {
        Version::parse(puy_core::VERSION).expect("the crate version is a SemVer version")
    }
}

/// A numeric part of a version: digits without a leading zero.
fn numeric(s: &str) -> Option<u64> {
    let ok =
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'));
    if ok { s.parse().ok() } else { None }
}

/// The dot-separated identifiers of a prerelease (`is_pre`) or of build information.
fn identifiers(s: Option<&str>, is_pre: bool) -> Option<Vec<String>> {
    let Some(s) = s else {
        return Some(Vec::new());
    };
    let mut out = Vec::new();
    for id in s.split('.') {
        let digits = id.bytes().all(|b| b.is_ascii_digit());
        let ok = !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !(is_pre && digits && id.len() > 1 && id.starts_with('0'));
        if !ok {
            return None;
        }
        out.push(id.to_string());
    }
    Some(out)
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        if !self.build.is_empty() {
            write!(f, "+{}", self.build.join("."))?;
        }
        Ok(())
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let core =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        core.then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            // A prerelease comes before its release
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&other.pre) {
                    let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        // Numeric identifiers come before the others
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        })
    }
}

/// What reading the manifest of a compilation gave: the diagnostics, the files they point into
/// besides the compiled one (numbered from `FileId(1)`), and the manifest when it has no error.
pub struct Loaded {
    pub diagnostics: Vec<Diagnostic>,
    pub files: Vec<(String, Vec<u8>)>,
    pub manifest: Option<Manifest>,
    /// `[warnings]`, without the entries that are errors: they apply even when the manifest has
    /// errors, so that the warnings reported with those errors are the package's.
    pub warnings: Vec<(Code, WarnState)>,
    /// The workspace of the package, when it is a member of one, or of the file in a workspace
    /// root (`docs/spec/packages.md` 8)
    pub workspace: Option<Workspace>,
}

/// A workspace (`docs/spec/packages.md` 8.1) as a command finds it.
#[derive(Debug, Clone)]
pub struct Workspace {
    /// The root from the working directory (`""` or ending with `/`)
    pub root: String,
    /// The `[workspace]` of its `puy.toml`
    pub table: WorkspaceTable,
    /// The members, in the order of `members`
    pub members: Vec<WorkspaceMember>,
    /// The member around what is done (`None` at the root)
    pub member: Option<usize>,
    /// The `[tasks]` of the root
    #[cfg(not(target_os = "wasi"))]
    pub tasks: Vec<Task>,
}

/// A member of a workspace.
#[derive(Debug, Clone)]
pub struct WorkspaceMember {
    /// Its folder from the root (with `/`)
    pub dir: String,
    /// Its package name, when its `puy.toml` gives one
    pub name: Option<String>,
    /// Where it is written in `members`
    pub span: Span,
}

impl Workspace {
    /// The root of the member `i` from the working directory (ending with `/`).
    pub fn member_root(&self, i: usize) -> String {
        format!("{}{}/", self.root, self.members[i].dir)
    }

    /// What the `puy.toml` of the member in the folder `dir` (from the root) is read with.
    pub fn context(&self, dir: &str) -> MemberContext<'_> {
        MemberContext {
            dir: std::path::Path::new(&self.root).join(dir),
            table: &self.table,
            members: self
                .members
                .iter()
                .filter_map(|m| Some((m.name.clone()?, m.dir.clone())))
                .collect(),
            to_root: "../".repeat(dir.split('/').count()),
        }
    }

    /// The member whose folder is `dir` (from the root, folded), if one is.
    pub fn member_at(&self, dir: &str) -> Option<usize> {
        self.members.iter().position(|m| m.dir == dir)
    }
}

impl Loaded {
    /// What was read of a manifest (`manifest`: `None` when it could not be read, as TOML or for
    /// its toolchain), kept when it has no errors.
    fn new(
        diagnostics: Vec<Diagnostic>,
        files: Vec<(String, Vec<u8>)>,
        manifest: Option<Manifest>,
    ) -> Loaded {
        let warnings = manifest
            .as_ref()
            .map(|m| m.warnings.clone())
            .unwrap_or_default();
        let has_errors = diagnostics.iter().any(Diagnostic::is_error);
        Loaded {
            diagnostics,
            files,
            manifest: manifest.filter(|_| !has_errors),
            warnings,
            workspace: None,
        }
    }

    /// Whether the file is in the root of a workspace, outside its members: it is compiled with
    /// all of them (`docs/spec/packages.md` 8.3).
    pub fn at_workspace_root(&self) -> bool {
        self.workspace.as_ref().is_some_and(|w| w.member.is_none())
    }

    /// The prefix the units under `src/` of the package are named with (E2509;
    /// `docs/spec/packages.md` 3.2): only for a name with a namespace (`@owner/name`), and not
    /// when the manifest has errors.
    pub fn unit_prefix(&self) -> Option<puy_core::driver::UnitPrefix> {
        let name = &self.manifest.as_ref()?.package.as_ref()?.name;
        name.starts_with('@').then(|| puy_core::driver::UnitPrefix {
            package: name.clone(),
            prefix: unit_prefix(name),
        })
    }

    /// `[runtime]` of the manifest (empty when it has errors: they stop the run).
    pub fn runtime(&self) -> RuntimeConfig {
        self.manifest
            .as_ref()
            .map(|m| m.runtime.clone())
            .unwrap_or_default()
    }
}

/// Reads what applies to compiling the file `path` (`bytes`, `FileId(0)`): the `puy.toml` of its
/// package, or else the inline metadata at its start (`docs/spec/packages.md` 1).
/// Of the versions of puy a script names, that of the lock file next to it counts first (1.5).
pub fn load_for_file(path: &str, bytes: &[u8]) -> Loaded {
    load_with_lock(path, bytes, Some(crate::deps::script_lock_path(path)))
}

/// [`load_for_file`] where the version of puy in the metadata counts, not that of the lock file:
/// for `puy lock <script>`, which writes the lock file (`docs/spec/build.md` 8.8), and for
/// `puy init --from`, which writes that version into `puy.toml`.
pub fn load_by_metadata(path: &str, bytes: &[u8]) -> Loaded {
    load_with_lock(path, bytes, None)
}

/// [`load_for_file`] with the path of the lock file of the script whose version of puy counts.
fn load_with_lock(path: &str, bytes: &[u8], lock: Option<String>) -> Loaded {
    let found = find_manifest(path).map(|(shown, b)| read_found(shown, b, 1, true));
    let mut diagnostics = Vec::new();
    // A test's inline metadata is E2507 from the compiler (`docs/spec/packages.md` 12)
    let inline = if puy_core::driver::is_test_file(path) {
        None
    } else {
        check_inline(bytes, found.is_some(), lock, &mut diagnostics)
    };
    match found {
        Some(mut f) => {
            f.diagnostics.append(&mut diagnostics);
            f.into_loaded()
        }
        None => Loaded::new(diagnostics, Vec::new(), inline),
    }
}

/// Reads the `puy.toml` of the package around the working directory (`puy test`): its shown path
/// and bytes are the first file (`FileId(0)` of the diagnostics), the `puy.toml` of its workspace
/// the next. `None` when there is no package.
pub fn load_package() -> Option<Loaded> {
    let (shown, bytes) = find_manifest("<eval>")?;
    Some(read_found(shown, bytes, 0, true).into_loaded())
}

/// Reads the `puy.toml` of the package whose root is `prefix` (empty, or ending with `/`) as
/// [`load_package`] does (`puy test` at the root of a workspace, for each member). `None` when it
/// cannot be read.
pub fn load_package_at(prefix: &str) -> Option<Loaded> {
    let shown = format!("{prefix}puy.toml");
    let bytes = std::fs::read(&shown).ok()?;
    Some(read_found(shown, bytes, 0, true).into_loaded())
}

/// What was read of a `puy.toml` and of the workspace around it.
struct Found {
    diagnostics: Vec<Diagnostic>,
    files: Vec<(String, Vec<u8>)>,
    manifest: Option<Manifest>,
    workspace: Option<Workspace>,
}

impl Found {
    fn into_loaded(self) -> Loaded {
        let mut loaded = Loaded::new(self.diagnostics, self.files, self.manifest);
        loaded.workspace = self.workspace;
        loaded
    }
}

/// Reads the `puy.toml` found at `shown` (`bytes`, numbered `first` among the files of the
/// diagnostics): a workspace root, a member of a workspace (whose root's `puy.toml` is the next
/// file), or a package alone (`docs/spec/packages.md` 8.1). `config`: with the errors of the
/// user's `config.toml` when there are dependencies.
fn read_found(shown: String, bytes: Vec<u8>, first: u32, config: bool) -> Found {
    let prefix = shown.strip_suffix("puy.toml").unwrap_or("").to_string();
    if is_workspace_root(&bytes) {
        let (diagnostics, mut manifest, workspace) =
            read_workspace(&prefix, &bytes, FileId(first), None, config);
        // The files of the root take the defaults of the workspace (`docs/spec/packages.md` 8.2)
        if let (Some(m), Some(w)) = (&mut manifest, &workspace) {
            m.warnings = w.table.warnings.clone();
            m.runtime = w.table.runtime.clone();
            m.fmt_exclude = w.table.fmt_exclude.clone();
            m.sources = w.table.sources.clone();
            m.default_source = w.table.default_source.clone();
        }
        return Found {
            diagnostics,
            files: vec![(shown, bytes)],
            manifest,
            workspace,
        };
    }
    let Some((root, root_bytes, dir)) = find_workspace(&prefix) else {
        let (diagnostics, manifest) = if config {
            check_root(FileId(first), &bytes, Some(prefix.into()))
        } else {
            check_with(
                FileId(first),
                &bytes,
                false,
                None,
                Some(prefix.into()),
                &use_toolchain,
            )
        };
        return Found {
            diagnostics,
            files: vec![(shown, bytes)],
            manifest,
            workspace: None,
        };
    };
    let (mut diagnostics, _, workspace) =
        read_workspace(&root, &root_bytes, FileId(first + 1), Some(&dir), config);
    let workspace = workspace.expect("a root found by its `members`");
    let (diags, manifest) = check_member(FileId(first), &bytes, &workspace.context(&dir));
    let mut all = diags;
    if config
        && manifest
            .as_ref()
            .is_some_and(|m| !m.dependencies.is_empty())
        // `read_workspace` reported them already for the workspace's dependencies
        && workspace.table.dependencies.is_empty()
    {
        all.extend(config_errors());
    }
    all.append(&mut diagnostics);
    Found {
        diagnostics: all,
        files: vec![(shown, bytes), (format!("{root}puy.toml"), root_bytes)],
        manifest,
        workspace: Some(workspace),
    }
}

/// Whether the `puy.toml` `bytes` is the root of a workspace (it has `[workspace]`).
fn is_workspace_root(bytes: &[u8]) -> bool {
    workspace_members(bytes).is_some()
}

/// The folders `members` of `[workspace]` lists in the `puy.toml` `bytes` (`/` at the end
/// dropped), or `None` without `[workspace]`; not checked.
fn workspace_members(bytes: &[u8]) -> Option<Vec<String>> {
    members_of(&puy_toml::parse(std::str::from_utf8(bytes).ok()?).ok()?)
}

/// [`workspace_members`] of a `puy.toml` that was parsed.
pub fn members_of(root: &Table) -> Option<Vec<String>> {
    let Value::Table(w) = &root.get("workspace")?.value else {
        return None;
    };
    let mut out = Vec::new();
    if let Some(Item {
        value: Value::Array(a),
        ..
    }) = w.get("members")
    {
        for e in a.items() {
            if let Value::String(s) = &e.value {
                out.push(s.strip_suffix('/').unwrap_or(s).to_string());
            }
        }
    }
    Some(out)
}

/// The root of the workspace whose member is the package at `prefix` (from the working
/// directory): the first `puy.toml` with `[workspace]` above it, when its `members` lists the
/// folder (`docs/spec/packages.md` 8.1). Its prefix, its bytes, and the member's folder from it.
pub fn find_workspace(prefix: &str) -> Option<(String, Vec<u8>, String)> {
    let cwd = std::env::current_dir().ok()?;
    let given = std::path::Path::new(if prefix.is_empty() { "." } else { prefix });
    let absolute = given.is_absolute();
    let start = fold_os_path(&if absolute {
        given.to_path_buf()
    } else {
        cwd.join(given)
    });
    let mut up = 0usize;
    let mut dir = start.parent();
    while let Some(d) = dir {
        up += 1;
        if let Ok(bytes) = std::fs::read(d.join("puy.toml"))
            && let Some(members) = workspace_members(&bytes)
        {
            let rel: Vec<String> = start
                .strip_prefix(d)
                .ok()?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let rel = rel.join("/");
            if !members.iter().any(|m| normalize_path(m) == rel) {
                return None;
            }
            let root = if absolute {
                format!("{}/", d.to_string_lossy().trim_end_matches('/'))
            } else {
                let folded = normalize_path(&format!("{prefix}{}", "../".repeat(up)));
                if folded.is_empty() {
                    folded
                } else {
                    format!("{folded}/")
                }
            };
            return Some((root, bytes, rel));
        }
        dir = d.parent();
    }
    None
}

/// `path` made absolute from the working directory, with `.` and `..` folded as text.
pub fn absolute(path: &std::path::Path) -> std::path::PathBuf {
    match std::env::current_dir() {
        Ok(cwd) if !path.is_absolute() => fold_os_path(&cwd.join(path)),
        _ => fold_os_path(path),
    }
}

/// The root (absolute) of the workspace whose member is the package at `dir`, if it is one.
pub fn workspace_root_of(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let abs = absolute(dir);
    let (root, _, _) =
        find_workspace(&format!("{}/", abs.to_string_lossy().trim_end_matches('/')))?;
    Some(std::path::PathBuf::from(root))
}

/// `path` with `.` and `..` folded as text.
fn fold_os_path(path: &std::path::Path) -> std::path::PathBuf {
    fold_os_path_with_escape(path).0
}

/// Also report whether a parent component went above the starting directory.
fn fold_os_path_with_escape(path: &std::path::Path) -> (std::path::PathBuf, bool) {
    let mut escaped = false;
    let mut out = std::path::PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    escaped = true;
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    (out, escaped)
}

/// Reads the `puy.toml` of the workspace root at `root` (`bytes`, numbered `file`) and the names
/// of its members (`docs/spec/packages.md` 8.1). `member`: the folder of the member around what
/// is done. The workspace is there whenever `[workspace]` could be read, even with errors.
fn read_workspace(
    root: &str,
    bytes: &[u8],
    file: FileId,
    member: Option<&str>,
    config: bool,
) -> (Vec<Diagnostic>, Option<Manifest>, Option<Workspace>) {
    let (mut diags, mut manifest) = check_project(file, bytes, false);
    let Some(table) = manifest.as_mut().and_then(|m| m.workspace.take()) else {
        return (diags, manifest, None);
    };
    if config && !table.dependencies.is_empty() {
        diags.extend(config_errors());
    }
    let mut members: Vec<WorkspaceMember> = Vec::new();
    for (dir, span) in &table.members {
        let path = format!("{root}{dir}/puy.toml");
        let name = match std::fs::read(&path) {
            Ok(b) => package_name_of(&b),
            Err(_) => {
                diags.push(
                    Diagnostic::new(
                        Code::E(2513),
                        Severity::Error,
                        format!("the member `{dir}` has no `puy.toml`"),
                        Stage::Driver,
                    )
                    .with_primary(*span, "")
                    .with_note("each folder of `members` is a package with its own `puy.toml`"),
                );
                None
            }
        };
        if let Some(n) = &name
            && let Some(other) = members.iter().find(|m| m.name.as_ref() == Some(n))
        {
            diags.push(
                Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    format!(
                        "the members `{}` and `{dir}` are both the package `{n}`",
                        other.dir
                    ),
                    Stage::Driver,
                )
                .with_primary(*span, ""),
            );
        }
        members.push(WorkspaceMember {
            dir: dir.clone(),
            name,
            span: *span,
        });
    }
    let mut workspace = Workspace {
        root: root.to_string(),
        member: None,
        members,
        table,
        #[cfg(not(target_os = "wasi"))]
        tasks: manifest
            .as_ref()
            .map(|m| m.tasks.clone())
            .unwrap_or_default(),
    };
    workspace.member = member.and_then(|m| workspace.member_at(m));
    if let Some(m) = &mut manifest {
        m.workspace = Some(workspace.table.clone());
    }
    (diags, manifest, Some(workspace))
}

/// `name` of `[package]` in the `puy.toml` `bytes`, when it is a string (not checked).
fn package_name_of(bytes: &[u8]) -> Option<String> {
    let root = puy_toml::parse(std::str::from_utf8(bytes).ok()?).ok()?;
    let Value::Table(p) = &root.get("package")?.value else {
        return None;
    };
    match &p.get("name")?.value {
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// The folder of the translations of the package around the working directory, as `puy i18n`
/// reads it when `--dir` / `-o` do not name one (`docs/spec/i18n.md` 1): `dir` of its
/// `[translations]` from the root, or `locales` (without a package, without `[translations]`, or
/// with errors in `puy.toml`, which the compilation reports).
pub fn translations_dir_here() -> String {
    let found = find_manifest("<eval>").and_then(|(shown, bytes)| {
        let prefix = shown.strip_suffix("puy.toml").unwrap_or("").to_string();
        let dir = read_found(shown, bytes, 0, false).manifest?.translations?;
        Some(format!("{prefix}{dir}"))
    });
    found.unwrap_or_else(|| DEFAULT_TRANSLATIONS_DIR.to_string())
}

/// Why `path` cannot be `output` of `[web]` (`docs/spec/build.md` 2.2): it is a folder from the
/// root of the package, which `..` can leave, and not the package's `web/` or a folder in it,
/// whose files are copied to the output.
fn web_output_problem(path: &str, dir: Option<&std::path::Path>) -> Option<&'static str> {
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    if trimmed.is_empty() {
        Some("it is empty")
    } else if trimmed.contains('\\') {
        Some("use `/` between the parts of the path")
    } else if trimmed.starts_with('/') || trimmed.contains(':') {
        Some("it must be a path from the root of the package, not an absolute path")
    } else if trimmed.split('/').any(|p| p.is_empty() || p == ".") {
        Some("a part of the path is empty or `.`")
    } else if trimmed.contains('\0') {
        Some("it contains #0")
    } else {
        web_destination_problem(std::path::Path::new(trimmed), dir)
    }
}

/// Only a path that leaves the package needs its location to tell whether it comes back.
fn web_destination_problem(
    path: &std::path::Path,
    dir: Option<&std::path::Path>,
) -> Option<&'static str> {
    let (folded, escaped) = fold_os_path_with_escape(path);
    let destination;
    let first = if escaped {
        let root = absolute(dir?);
        destination = fold_os_path(&root.join(path));
        if !destination.starts_with(&root) {
            return None;
        }
        destination.iter().nth(root.iter().count())
    } else {
        folded.iter().next()
    };
    match first {
        None => Some("it cannot be the root of the package, which holds `web/`"),
        Some(p) if p.eq_ignore_ascii_case("web") => {
            Some("it cannot be in `web/`, whose files are copied to the output")
        }
        _ => None,
    }
}

/// The files `puy i18n extract` / `update` compile when none is given (`docs/spec/i18n.md` 1):
/// the programs directly in `bin/` and the units under `src/` (not the test units; symbolic links
/// are not followed) of the package around the working directory, each in the order of its path.
/// `None` without a package: no `puy.toml`, or that of a workspace root. A `puy.toml` that cannot
/// be read as TOML is taken for a package, whose compilation reports the error.
pub fn package_programs_here() -> Option<Vec<String>> {
    let (shown, bytes) = find_manifest("<eval>")?;
    let workspace = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|t| puy_toml::parse(t).ok())
        .is_some_and(|root| root.get("workspace").is_some());
    if workspace {
        return None;
    }
    let prefix = shown.strip_suffix("puy.toml").unwrap_or("").to_string();
    let mut programs: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(format!("{prefix}bin")) {
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".pas"))
            .collect();
        names.sort();
        programs.extend(names.into_iter().map(|n| format!("{prefix}bin/{n}")));
    }
    let mut units = Vec::new();
    units_under(&format!("{prefix}src"), "", &mut units);
    units.sort();
    programs.extend(units.into_iter().map(|u| format!("{prefix}src/{u}")));
    Some(programs)
}

/// The units under the folder `dir`, as paths from it after `rel` (`docs/spec/units.md` 2.2):
/// the files whose path makes a unit name, without following symbolic links.
fn units_under(dir: &str, rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.filter_map(Result::ok) {
        let (Ok(kind), Ok(name)) = (e.file_type(), e.file_name().into_string()) else {
            continue;
        };
        let path = format!("{rel}{name}");
        if kind.is_dir() {
            units_under(&format!("{dir}/{name}"), &format!("{path}/"), out);
        } else if kind.is_file() && puy_core::driver::unit_name_of(&path).is_some() {
            out.push(path);
        }
    }
}

/// Checks the text of a `puy.toml` (`file`) of the package itself (`puy add` / `remove` check
/// the text they would write; `docs/spec/packages.md` 9.5).
pub fn check_manifest(file: FileId, bytes: &[u8]) -> (Vec<Diagnostic>, Option<Manifest>) {
    check_root(file, bytes, None)
}

/// Reads the `puy.toml` of the package whose root is `prefix` (empty, or ending with `/`) for
/// `puy fmt`, which reads no dependency (`docs/spec/fmt.md` 6.6): its path is the only file
/// (`FileId(0)` of the diagnostics). `None` when it cannot be read.
pub fn load_at(prefix: &str) -> Option<Loaded> {
    let shown = format!("{prefix}puy.toml");
    let bytes = std::fs::read(&shown).ok()?;
    Some(read_found(shown, bytes, 0, false).into_loaded())
}

/// Checks the `puy.toml` of the package itself: with the errors of the user's `config.toml`
/// when it has dependencies, whose sources may come from there (`docs/spec/packages.md` 6.1).
fn check_root(
    file: FileId,
    bytes: &[u8],
    dir: Option<std::path::PathBuf>,
) -> (Vec<Diagnostic>, Option<Manifest>) {
    let (mut diags, manifest) = check_with(file, bytes, false, None, dir, &use_toolchain);
    if manifest
        .as_ref()
        .is_some_and(|m| !m.dependencies.is_empty())
    {
        diags.extend(config_errors());
    }
    (diags, manifest)
}

/// The errors of the user's `config.toml` (E2513), for a manifest with dependencies, whose
/// sources may come from there (`docs/spec/packages.md` 6.1).
fn config_errors() -> Vec<Diagnostic> {
    let user = crate::config::user();
    let shown = user.shown.clone().unwrap_or_default();
    user.errors
        .iter()
        .map(|why| {
            Diagnostic::new(
                Code::E(2513),
                Severity::Error,
                format!("invalid `{shown}`: {why}"),
                Stage::Driver,
            )
        })
        .collect()
}

/// The latest edition this puy knows (`puy init` writes it; requirements §9.9).
pub fn latest_edition() -> &'static str {
    EDITIONS[EDITIONS.len() - 1]
}

/// Why `name` is not a package name (`docs/spec/packages.md` 3.1), for the usage errors of the
/// commands that take one; `None` when it is right.
pub fn package_name_problem(name: &str) -> Option<&'static str> {
    match check_name(name) {
        Ok(()) => None,
        Err(NameError::Reserved) => Some("`puy`, `system` and `xml` name the standard library"),
        Err(NameError::Form) => Some(
            "a package name is `@owner/name` or `name`: each of 1 to 64 lowercase ASCII \
             letters, digits and `-`, in words joined by single `-`, each word starting with a \
             letter",
        ),
    }
}

/// The inline metadata at the start of a script: the byte range of its comment and the TOML
/// text in it (`puy init --from`; `docs/spec/packages.md` 1.5). `None` without one. The shape
/// is checked by `load_for_file`.
pub fn inline_metadata(bytes: &[u8]) -> Option<(Range<usize>, &str)> {
    let (start, end) = find_head_comment(bytes)?;
    let body = &bytes[start + 2..end - 2];
    if !puy_core::lexer::starts_like_inline_metadata(body) {
        return None;
    }
    let from = start + 2 + b"! puy".len();
    let text = std::str::from_utf8(&bytes[from..end - 2]).ok()?;
    Some((start..end, text))
}

/// `license` and `license-file` of the `[package]` of a dependency's `puy.toml`, as written, for
/// `puy licenses` (nothing else is checked: `docs/spec/packages.md` 11.3). `None` for a value
/// that is not a string, or when it cannot be read.
pub fn license_fields(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let Some(root) = std::str::from_utf8(bytes)
        .ok()
        .and_then(|src| puy_toml::parse(src).ok())
    else {
        return (None, None);
    };
    let field = |key: &str| match &root.get("package")?.value {
        Value::Table(t) => match &t.get(key)?.value {
            Value::String(s) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    };
    (field("license"), field("license-file"))
}

/// Checks the `puy.toml` of a path or Git dependency (`file`): with the rules of the package's
/// own, since its author can fix it (`docs/spec/packages.md` 1.6), except for the expression of
/// `license`, which a newer puy may know more of (`docs/spec/packages.md` 11.1). `toolchain_notes`:
/// how to raise the puy of the project to the version it needs, for E2514.
pub fn check_dependency(
    file: FileId,
    bytes: &[u8],
    toolchain_notes: &dyn Fn(&Version) -> Vec<String>,
) -> (Vec<Diagnostic>, Option<Manifest>) {
    check_with(file, bytes, true, None, None, toolchain_notes)
}

/// The `[warnings]` of the `puy.toml` of a dependency package in an archive, for
/// `--dependency-warnings`: the entries that are not errors (the other keys are not checked;
/// `docs/spec/packages.md` 1.6).
pub fn dependency_warnings(bytes: &[u8]) -> Vec<(Code, WarnState)> {
    check_project(FileId(0), bytes, true)
        .1
        .map(|m| m.warnings)
        .unwrap_or_default()
}

/// The patterns of `resources` of `[package]` in the `puy.toml` of a dependency package: the
/// files it carries (`docs/spec/packages.md` 10.1). Its `[executable]` tables are its own
/// programs', which a package depending on it does not build.
pub fn dependency_resources(bytes: &[u8]) -> Vec<String> {
    check_project(FileId(0), bytes, true)
        .1
        .map(|m| m.resources.into_iter().map(|g| g.pattern).collect())
        .unwrap_or_default()
}

/// The patterns of `resources-gzip` of `[package]` in the `puy.toml` of a dependency package:
/// which of its files a build keeps as gzip (`docs/spec/build.md` 5.5).
pub fn dependency_resources_gzip(bytes: &[u8]) -> Vec<String> {
    check_project(FileId(0), bytes, true)
        .1
        .map(|m| m.resources_gzip.into_iter().map(|g| g.pattern).collect())
        .unwrap_or_default()
}

/// The folder of `[translations]` in the `puy.toml` of a dependency package, if it writes the
/// table: the translations it carries (`docs/spec/packages.md` 10.4).
pub fn dependency_translations(bytes: &[u8]) -> Option<String> {
    check_project(FileId(0), bytes, true)
        .1
        .and_then(|m| m.translations)
}

/// The table `key` of `table`, if it is one.
pub fn table_in<'t>(table: &'t Table, key: &str) -> Option<&'t Table> {
    match &table.get(key)?.value {
        Value::Table(t) => Some(t),
        _ => None,
    }
}

/// The `toolchain` of `[package]`, or of `[workspace.package]`, when it is newer than this puy: its
/// table, the value and the version.
fn too_new(root: &Table) -> Option<(&Table, &Item, Version)> {
    let package = table_in(root, "package")
        .or_else(|| table_in(root, "workspace").and_then(|w| table_in(w, "package")))?;
    let item = package.get("toolchain")?;
    let Value::String(text) = &item.value else {
        return None;
    };
    let version = Version::parse(text).filter(|v| *v > Version::current())?;
    Some((package, item, version))
}

/// The note that says how to run the command with another version of puy. (There is no
/// `+<version>` on WASI.)
pub fn use_toolchain(version: &Version) -> Vec<String> {
    if cfg!(target_os = "wasi") {
        return Vec::new();
    }
    vec![format!(
        "`puy +{version} …` runs the command with puy `{version}`"
    )]
}

/// Checks `puy.toml` (`file`) of the package itself, or of a dependency (`dependency`).
fn check_project(
    file: FileId,
    bytes: &[u8],
    dependency: bool,
) -> (Vec<Diagnostic>, Option<Manifest>) {
    check_with(file, bytes, dependency, None, None, &use_toolchain)
}

/// Checks the `puy.toml` (`file`) of a member of a workspace (`docs/spec/packages.md` 8.2): its
/// values with `workspace = true` are taken from `context`, and the defaults of the workspace
/// apply.
pub fn check_member(
    file: FileId,
    bytes: &[u8],
    context: &MemberContext<'_>,
) -> (Vec<Diagnostic>, Option<Manifest>) {
    check_with(
        file,
        bytes,
        false,
        Some(context),
        Some(context.dir.clone()),
        &use_toolchain,
    )
}

/// [`check_project`] with the workspace of a member. `toolchain_notes`: how to get the version of
/// puy it needs, for E2514.
fn check_with(
    file: FileId,
    bytes: &[u8],
    dependency: bool,
    ws: Option<&MemberContext<'_>>,
    dir: Option<std::path::PathBuf>,
    toolchain_notes: &dyn Fn(&Version) -> Vec<String>,
) -> (Vec<Diagnostic>, Option<Manifest>) {
    let mut cx = Checker {
        file,
        base: 0,
        src: "",
        inline: false,
        dependency,
        dir,
        ws,
        ws_root: false,
        diags: Vec::new(),
    };
    let src = match std::str::from_utf8(bytes) {
        Ok(src) => src,
        Err(e) => {
            let at = e.valid_up_to();
            cx.error(at..at, "`puy.toml` is not valid UTF-8".to_string());
            return (cx.diags, None);
        }
    };
    cx.src = src;
    let root = match puy_toml::parse(src) {
        Ok(root) => root,
        Err(e) => {
            cx.error(
                char_range(src, e.offset),
                format!("invalid TOML: {}", e.message),
            );
            return (cx.diags, None);
        }
    };
    // A toolchain this puy does not satisfy goes first and alone: an older puy says that it is
    // too old, not that the keys of a newer one are unknown (`docs/spec/packages.md` 1.4)
    if let Some((package, item, v)) = too_new(&root) {
        let mut d = Diagnostic::new(
            Code::E(2514),
            Severity::Error,
            format!(
                "toolchain `{v}` is newer than this puy (`{}`)",
                Version::current()
            ),
            Stage::Driver,
        )
        .with_primary(cx.span(cx.value_range(package, "toolchain", item)), "")
        .with_note(format!("this package needs puy `{v}` or newer"));
        d.notes.extend(toolchain_notes(&v));
        cx.diags.push(d);
        return (cx.diags, None);
    }
    let mut manifest = Manifest::default();
    for (key, _) in root.iter() {
        let range = key_range(&root, key);
        match key {
            "package" => {
                if let Some(t) = cx.table(&root, key, "`package`") {
                    manifest.package = cx.package(t, range, &mut manifest);
                }
            }
            "dependencies" => {
                if let Some(t) = cx.table(&root, key, "`dependencies`") {
                    manifest.dependencies = cx.dependencies(t);
                }
            }
            "warnings" => {
                if let Some(t) = cx.table(&root, key, "`warnings`") {
                    manifest.warnings = cx.warnings(t);
                }
            }
            "runtime" => {
                if let Some(t) = cx.table(&root, key, "`runtime`") {
                    manifest.runtime = cx.runtime(t);
                }
            }
            "sources" => {
                if let Some(t) = cx.table(&root, key, "`sources`") {
                    (manifest.sources, manifest.default_source) = cx.sources(t);
                }
            }
            "fmt" => {
                if let Some(t) = cx.table(&root, key, "`fmt`") {
                    manifest.fmt_exclude = cx.fmt(t);
                }
            }
            "executable" => {
                if let Some(t) = cx.table(&root, key, "`executable`") {
                    manifest.executable_programs = cx.executable(t, &mut manifest);
                }
            }
            "translations" => {
                if let Some(t) = cx.table(&root, key, "`translations`") {
                    manifest.translations = Some(cx.translations(t));
                }
            }
            "tasks" => {
                if let Some(t) = cx.table(&root, key, "`tasks`") {
                    manifest.tasks = cx.tasks(t);
                }
            }
            "test" => {
                if let Some(t) = cx.table(&root, key, "`test`") {
                    manifest.test_markdown = cx.only_patterns(t, "test", "markdown");
                }
            }
            "web" => {
                if let Some(t) = cx.table(&root, key, "`web`") {
                    manifest.web_output = cx.web(t);
                }
            }
            // A dependency package is Pascal only: its `[extensions]` is not read
            // (`docs/spec/build.md` 6.1)
            "extensions" if dependency => {}
            "extensions" => {
                if cx.ws.is_some() {
                    let d = Diagnostic::new(
                        Code::E(2513),
                        Severity::Error,
                        "a member of a workspace cannot have `[extensions]`",
                        Stage::Driver,
                    )
                    .with_primary(cx.span(range), "")
                    .with_note(
                        "write the extensions in `[workspace.extensions]` of the workspace root: \
                         the members share one custom puy",
                    );
                    cx.diags.push(d);
                } else if let Some(t) = cx.table(&root, key, "`extensions`") {
                    (manifest.extensions, manifest.prebuilt) = cx.extensions(t, "extensions");
                }
            }
            "workspace" => {
                if cx.ws.is_some() || dependency {
                    let message = if dependency {
                        "a dependency package cannot have `[workspace]`"
                    } else {
                        "a member of a workspace cannot have `[workspace]`"
                    };
                    cx.error(range, message.to_string());
                } else if let Some(t) = cx.table(&root, key, "`workspace`") {
                    manifest.workspace = Some(cx.workspace(t, range));
                }
            }
            _ => cx.unknown_key(key, range, "in `puy.toml`", PROJECT_KEYS.iter().copied()),
        }
    }
    if manifest.workspace.is_some() {
        // A workspace root is not a package (`docs/spec/packages.md` 8.1)
        if root.get("package").is_some() {
            let d = Diagnostic::new(
                Code::E(2513),
                Severity::Error,
                "`[package]` and `[workspace]` cannot be in one `puy.toml`",
                Stage::Driver,
            )
            .with_primary(cx.span(key_range(&root, "workspace")), "")
            .with_note(
                "the root of a workspace is not a package: put the package in a member folder",
            );
            cx.diags.push(d);
        }
        for (key, instead) in NOT_IN_WORKSPACE_ROOT {
            if root.get(key).is_some() {
                let d = Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    format!("`[{key}]` is not allowed in the `puy.toml` of a workspace root"),
                    Stage::Driver,
                )
                .with_primary(cx.span(key_range(&root, key)), "")
                .with_note(format!("write it in {instead}"));
                cx.diags.push(d);
            }
        }
    } else if root.get("package").is_none() {
        cx.error(0..0, "missing `[package]` in `puy.toml`".to_string());
    }
    // The defaults of the workspace, under the member's own values (`docs/spec/packages.md` 8.2)
    if let Some(ws) = cx.ws {
        if root.get("sources").is_some() {
            let d = Diagnostic::new(
                Code::E(2513),
                Severity::Error,
                "a member of a workspace cannot have `[sources]`",
                Stage::Driver,
            )
            .with_primary(cx.span(key_range(&root, "sources")), "")
            .with_note("write the sources in `[workspace.sources]` of the workspace root");
            cx.diags.push(d);
        }
        let table = ws.table;
        manifest.sources = table.sources.clone();
        manifest.default_source = table.default_source.clone();
        let mut warnings = table.warnings.clone();
        for (code, state) in std::mem::take(&mut manifest.warnings) {
            warnings.retain(|(c, _)| *c != code);
            warnings.push((code, state));
        }
        manifest.warnings = warnings;
        let mut runtime = table.runtime.clone();
        runtime.extend(std::mem::take(&mut manifest.runtime));
        manifest.runtime = runtime;
        let mut exclude = table.fmt_exclude.clone();
        exclude.append(&mut manifest.fmt_exclude);
        manifest.fmt_exclude = exclude;
    }
    let default_written = |t: Option<&Item>| matches!(t.map(|s| &s.value), Some(Value::Table(t)) if t.get("default").is_some());
    let written = match cx.ws {
        Some(ws) => ws.table.default_source.is_some(),
        None => default_written(root.get("sources")),
    };
    cx.dependency_sources(
        &manifest.dependencies,
        &manifest.sources,
        manifest.default_source.as_deref(),
        written,
    );
    if let Some(w) = &manifest.workspace {
        let written = match root.get("workspace").map(|i| &i.value) {
            Some(Value::Table(t)) => default_written(t.get("sources")),
            _ => false,
        };
        cx.dependency_sources(
            &w.dependencies,
            &w.sources,
            w.default_source.as_deref(),
            written,
        );
    }
    // `[warnings]` applies to W0038 wherever `puy.toml` is reported (`docs/spec/packages.md` 11.1)
    let state = manifest
        .warnings
        .iter()
        .find(|(c, _)| *c == Code::W(38))
        .map(|(_, s)| *s);
    cx.diags.retain_mut(|d| match (d.code, state) {
        (Some(Code::W(38)), Some(WarnState::Off)) => false,
        (Some(Code::W(38)), Some(WarnState::Error)) => {
            d.severity = Severity::Error;
            true
        }
        (Some(Code::W(38)), _) => {
            d.notes
                .push("disable with `deprecated-license = \"off\"` in `[warnings]`".to_string());
            true
        }
        _ => true,
    });
    (cx.diags, Some(manifest))
}

/// Checks the inline metadata at the start of the file (after the BOM and shebang, skipping
/// whitespace and newlines; `FileId(0)`). `in_project`: a `puy.toml` was found (`FileId(1)`).
/// `lock`: the path of the lock file of the script, whose version of puy counts before that of the
/// metadata.
fn check_inline(
    bytes: &[u8],
    in_project: bool,
    lock: Option<String>,
    diags: &mut Vec<Diagnostic>,
) -> Option<Manifest> {
    let (start, end) = find_head_comment(bytes)?;
    let body = &bytes[start + 2..end - 2];
    if !puy_core::lexer::starts_like_inline_metadata(body) {
        return None;
    }
    let comment = Span::new(
        FileId(0),
        TextRange::new((start as u32).into(), (end as u32).into()),
    );
    let rest = &body[b"! puy".len()..];
    let mut i = 0;
    while i < rest.len() && matches!(rest[i], b' ' | b'\t') {
        i += 1;
    }
    if !matches!(rest.get(i), Some(b'\n' | b'\r')) {
        diags.push(shape_error("the first line must be `(*! puy`").with_primary(comment, ""));
        return None;
    }
    // Not allowed inside a project
    if in_project {
        diags.push(
            Diagnostic::new(
                Code::E(2507),
                Severity::Error,
                "inline metadata is not allowed inside a project",
                Stage::Driver,
            )
            .with_primary(comment, "")
            .with_secondary(
                Span::new(FileId(1), TextRange::empty(0.into())),
                "project manifest here",
            ),
        );
        return None;
    }
    let Ok(src) = std::str::from_utf8(&rest[i..]) else {
        diags.push(shape_error("it is not valid UTF-8").with_primary(comment, ""));
        return None;
    };
    let mut cx = Checker {
        file: FileId(0),
        base: start + 2 + b"! puy".len() + i,
        src,
        inline: true,
        dir: None,
        dependency: false,
        ws: None,
        ws_root: false,
        diags: Vec::new(),
    };
    let root = match puy_toml::parse(src) {
        Ok(root) => root,
        Err(e) => {
            let at = cx.span(char_range(src, e.offset));
            diags.push(shape_error(&e.message).with_primary(at, ""));
            return None;
        }
    };
    // The toolchain goes first and alone (as in `puy.toml`). A script names exactly one, unless
    // its lock file has this puy (`docs/spec/packages.md` 1.5)
    if let Some(item) = root.get("toolchain")
        && let Value::String(text) = &item.value
        && let Some(v) = Version::parse(text)
        && v != Version::current()
        && let locked = lock.and_then(|p| Some((crate::deps::locked_toolchain(&p).ok()??, p)))
        && locked
            .as_ref()
            .is_none_or(|(l, _)| *l != Version::current())
    {
        let current = Version::current();
        let relation = if v > current { "newer" } else { "older" };
        let mut d = Diagnostic::new(
            Code::E(2514),
            Severity::Error,
            format!("toolchain `{v}` is {relation} than this puy (`{current}`)"),
            Stage::Driver,
        )
        .with_primary(cx.span(cx.value_range(&root, "toolchain", item)), "");
        // The version that is chosen for the script
        let needed = match locked {
            Some((l, path)) => {
                d = d.with_note(format!("this script needs puy `{l}`, as in `{path}`"));
                l
            }
            None => {
                d = d.with_note(format!("this script needs puy `{v}`"));
                v
            }
        };
        d.notes.extend(use_toolchain(&needed));
        diags.push(d);
        return None;
    }
    let mut manifest = Manifest {
        edition: EDITIONS[EDITIONS.len() - 1].to_string(),
        ..Manifest::default()
    };
    for (key, item) in root.iter() {
        let range = key_range(&root, key);
        match key {
            "toolchain" => manifest.toolchain = cx.toolchain(&root, key, item),
            "edition" => {
                if let Some(e) = cx.edition(&root, key, item) {
                    manifest.edition = e;
                }
            }
            "dependencies" => {
                if let Some(t) = cx.table(&root, key, "`dependencies`") {
                    manifest.dependencies = cx.dependencies(t);
                }
            }
            "executable" => {
                if let Some(t) = cx.table(&root, key, "`executable`") {
                    cx.executable(t, &mut manifest);
                }
            }
            "resources" => manifest.resources = cx.resources(&root, key, item, "resources"),
            "resources-gzip" => {
                manifest.resources_gzip = cx.resources(&root, key, item, "resources-gzip")
            }
            // A script is one file: there is nothing to leave out (`docs/spec/fmt.md` 6.6)
            "fmt" => cx.error(
                range,
                "`[fmt]` is not allowed in inline metadata".to_string(),
            ),
            // The custom puy is made for a project (`docs/spec/build.md` 6.1)
            "extensions" => {
                let d = Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    "`[extensions]` is not allowed in inline metadata",
                    Stage::Driver,
                )
                .with_primary(cx.span(range), "")
                .with_note("make a package (`puy init --from`) and write them in its `puy.toml`");
                cx.diags.push(d);
            }
            "runtime" => {
                if let Some(t) = cx.table(&root, key, "`runtime`") {
                    manifest.runtime = cx.runtime(t);
                }
            }
            _ => cx.unknown_key(key, range, "", INLINE_KEYS.iter().copied()),
        }
    }
    // The sources of the dependencies are named in `config.toml` (`docs/spec/packages.md` 1.5)
    cx.dependency_sources(&manifest.dependencies, &[], None, false);
    if !manifest.dependencies.is_empty() {
        cx.diags.extend(config_errors());
    }
    diags.append(&mut cx.diags);
    Some(manifest)
}

/// An error in the shape of inline metadata (E2507).
fn shape_error(what: &str) -> Diagnostic {
    Diagnostic::new(
        Code::E(2507),
        Severity::Error,
        format!("invalid inline metadata: {what}"),
        Stage::Driver,
    )
}

/// The range of the key `key` of `t` (it is in `t`).
fn key_range(t: &Table, key: &str) -> Range<usize> {
    t.key_range(key).expect("the key was taken from the table")
}

/// The range of the character at `at` (empty at the end).
fn char_range(src: &str, at: usize) -> Range<usize> {
    let len = src[at..].chars().next().map_or(0, char::len_utf8);
    at..at + len
}

/// Checks a manifest's text (`src`, at `base` in `file`), collecting the diagnostics.
struct Checker<'a> {
    /// The package folder from the working directory. Without it, skip paths that leave the package.
    dir: Option<std::path::PathBuf>,
    file: FileId,
    base: usize,
    src: &'a str,
    /// Inline metadata (else `puy.toml`)
    inline: bool,
    /// The `puy.toml` of a dependency package: its `license` is not checked
    dependency: bool,
    /// The workspace of a member: `workspace = true` takes its values
    ws: Option<&'a MemberContext<'a>>,
    /// Reading `[workspace.dependencies]`, where `workspace` is an unknown key
    ws_root: bool,
    diags: Vec<Diagnostic>,
}

impl Checker<'_> {
    fn span(&self, r: Range<usize>) -> Span {
        Span::new(
            self.file,
            TextRange::new(
                ((self.base + r.start) as u32).into(),
                ((self.base + r.end) as u32).into(),
            ),
        )
    }

    /// An error in the contents (E2513).
    fn error(&mut self, r: Range<usize>, message: String) {
        let d = Diagnostic::new(Code::E(2513), Severity::Error, message, Stage::Driver)
            .with_primary(self.span(r), "");
        self.diags.push(d);
    }

    /// The range of a value: as written when it is a scalar on one line, else its key.
    fn value_range(&self, t: &Table, key: &str, item: &Item) -> Range<usize> {
        self.scalar_range(item).unwrap_or_else(|| key_range(t, key))
    }

    /// The range of a scalar value as written (`None` for an array, a table or a multi-line
    /// string).
    fn scalar_range(&self, item: &Item) -> Option<Range<usize>> {
        let at = item.offset;
        let rest = &self.src.as_bytes()[at..];
        let len = match (&item.value, rest) {
            (Value::Array(_) | Value::Table(_), _) => None,
            (_, [b'"', b'"', b'"', ..] | [b'\'', b'\'', b'\'', ..]) => None,
            (_, [b'"', ..]) => {
                let mut k = 1;
                while k < rest.len() && rest[k] != b'"' {
                    k += if rest[k] == b'\\' { 2 } else { 1 };
                }
                Some(k + 1)
            }
            (_, [b'\'', tail @ ..]) => tail.iter().position(|&b| b == b'\'').map(|k| k + 2),
            // A number, a boolean or a date-time: up to what ends a value
            _ => rest
                .iter()
                .position(|b| b" \t\r\n,]}#".contains(b))
                .or(Some(rest.len())),
        };
        len.filter(|&len| len <= rest.len()).map(|len| at..at + len)
    }

    /// An unknown key (`place`: where, after the key, in `puy.toml`). In inline metadata it is an
    /// error in the shape (E2507), in `puy.toml` one in the contents (E2513).
    fn unknown_key<'c>(
        &mut self,
        key: &str,
        r: Range<usize>,
        place: &str,
        candidates: impl Iterator<Item = &'c str>,
    ) {
        let span = self.span(r);
        let mut d = if self.inline && place.is_empty() {
            shape_error(&format!("unknown key `{key}`"))
        } else {
            Diagnostic::new(
                Code::E(2513),
                Severity::Error,
                format!("unknown key `{key}` {place}"),
                Stage::Driver,
            )
        }
        .with_primary(span, "");
        if let Some(s) = similar_name(key, candidates) {
            d = d.with_fix(Fix::suggestion(
                format!("replace with `{s}`"),
                vec![TextEdit::replace(self.file, span.range, s)],
            ));
        }
        self.diags.push(d);
    }

    /// The form of a package name (`docs/spec/packages.md` 3.1), at `r`: E2513, with the name
    /// in the right form as a suggestion when there is one. Whether it is right.
    fn package_name(&mut self, r: Range<usize>, name: &str) -> bool {
        let Err(why) = check_name(name) else {
            return true;
        };
        let span = self.span(r.clone());
        let mut d = match why {
            NameError::Reserved => Diagnostic::new(
                Code::E(2513),
                Severity::Error,
                format!("package name `{name}` is reserved"),
                Stage::Driver,
            )
            .with_note("`puy`, `system` and `xml` name the standard library"),
            NameError::Form => Diagnostic::new(
                Code::E(2513),
                Severity::Error,
                format!("invalid package name `{name}`"),
                Stage::Driver,
            )
            .with_note(
                "a package name is `@owner/name` or `name`: each of 1 to 64 lowercase ASCII \
                 letters, digits and `-`, in words joined by single `-`, each word starting \
                 with a letter",
            ),
        }
        .with_primary(span, "");
        let fixed = name.to_ascii_lowercase().replace('_', "-");
        if fixed != name && check_name(&fixed).is_ok() {
            // Inside the quotes of a quoted value or key
            let quoted = matches!(self.src.as_bytes().get(r.start), Some(b'"' | b'\''));
            let inner = if quoted && r.len() >= 2 {
                r.start + 1..r.end - 1
            } else {
                r
            };
            let edit = TextEdit::replace(self.file, self.span(inner).range, fixed.clone());
            d = d.with_fix(Fix::suggestion(
                format!("replace with `{fixed}`"),
                vec![edit],
            ));
        }
        self.diags.push(d);
        false
    }

    /// A value of the wrong kind (`shown` names the key).
    fn expected(&mut self, t: &Table, key: &str, item: &Item, what: &str, shown: &str) {
        let message = format!(
            "expected {what} for {shown}, found {}",
            item.value.kind_name()
        );
        self.error(self.value_range(t, key, item), message);
    }

    /// The table at `key` of `t`, or an error.
    fn table<'t>(&mut self, t: &'t Table, key: &str, shown: &str) -> Option<&'t Table> {
        let item = t.get(key)?;
        match &item.value {
            Value::Table(inner) => Some(inner),
            _ => {
                self.expected(t, key, item, "a table", shown);
                None
            }
        }
    }

    fn string(&mut self, t: &Table, key: &str, item: &Item, shown: &str) -> Option<String> {
        match &item.value {
            Value::String(s) => Some(s.clone()),
            _ => {
                self.expected(t, key, item, "a string", shown);
                None
            }
        }
    }

    fn strings(&mut self, t: &Table, key: &str, item: &Item, shown: &str) -> Vec<String> {
        let Value::Array(a) = &item.value else {
            self.expected(t, key, item, "an array of strings", shown);
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, element) in a.items().iter().enumerate() {
            match &element.value {
                Value::String(s) => out.push(s.clone()),
                v => {
                    let message = format!(
                        "expected a string for element {} of {shown}, found {}",
                        i + 1,
                        v.kind_name()
                    );
                    let r = self
                        .scalar_range(element)
                        .unwrap_or_else(|| key_range(t, key));
                    self.error(r, message);
                }
            }
        }
        out
    }

    fn version(&mut self, t: &Table, key: &str, item: &Item, shown: &str) -> Option<Version> {
        let text = self.string(t, key, item, shown)?;
        let v = Version::parse(&text);
        if v.is_none() {
            let message = format!("expected a version such as `1.2.3` for {shown}, found `{text}`");
            self.error(self.value_range(t, key, item), message);
        }
        v
    }

    fn toolchain(&mut self, t: &Table, key: &str, item: &Item) -> Option<Version> {
        let shown = if self.inline {
            "`toolchain`"
        } else {
            "`package.toolchain`"
        };
        self.version(t, key, item, shown)
    }

    fn edition(&mut self, t: &Table, key: &str, item: &Item) -> Option<String> {
        let shown = if self.inline {
            "`edition`"
        } else {
            "`package.edition`"
        };
        self.edition_as(t, key, item, shown)
    }

    fn edition_as(&mut self, t: &Table, key: &str, item: &Item, shown: &str) -> Option<String> {
        let e = self.string(t, key, item, shown)?;
        if EDITIONS.contains(&e.as_str()) {
            return Some(e);
        }
        let known: Vec<String> = EDITIONS.iter().map(|e| format!("`{e}`")).collect();
        let d = Diagnostic::new(
            Code::E(2513),
            Severity::Error,
            format!("unknown edition `{e}`"),
            Stage::Driver,
        )
        .with_primary(self.span(self.value_range(t, key, item)), "")
        .with_note(format!("known editions: {}", known.join(", ")));
        self.diags.push(d);
        None
    }

    /// `[package]` (`header`: the range of its key).
    fn package(
        &mut self,
        t: &Table,
        header: Range<usize>,
        manifest: &mut Manifest,
    ) -> Option<Package> {
        let mut p = Package::default();
        let mut name = None;
        let mut edition = None;
        for (key, item) in t.iter() {
            let shown = format!("`package.{key}`");
            // `{ workspace = true }` takes the value from the workspace (`docs/spec/packages.md`
            // 8.2)
            if let Value::Table(inner) = &item.value
                && inner.get("workspace").is_some()
                && PACKAGE_KEYS.contains(&key)
            {
                self.inherit(t, key, inner, &mut p, manifest, &mut edition);
                continue;
            }
            match key {
                "name" => {
                    name = self.string(t, key, item, &shown).filter(|n| {
                        let r = self.value_range(t, key, item);
                        self.package_name(r, n)
                    });
                }
                "version" => p.version = self.version(t, key, item, &shown),
                "edition" => edition = self.edition(t, key, item),
                "toolchain" => manifest.toolchain = self.toolchain(t, key, item),
                "license" => {
                    p.license = self.string(t, key, item, &shown);
                    if let Some(text) = &p.license
                        && !self.dependency
                    {
                        self.license(t, key, item, text);
                    }
                }
                "license-file" => p.license_file = self.string(t, key, item, &shown),
                "description" => p.description = self.string(t, key, item, &shown),
                "repository" => p.repository = self.string(t, key, item, &shown),
                "authors" => p.authors = self.strings(t, key, item, &shown),
                "include" => p.include = self.strings(t, key, item, &shown),
                "exclude" => p.exclude = self.strings(t, key, item, &shown),
                "resources" => {
                    manifest.resources = self.resources(t, key, item, "package.resources")
                }
                "resources-gzip" => {
                    manifest.resources_gzip = self.resources(t, key, item, "package.resources-gzip")
                }
                _ => self.unknown_key(
                    key,
                    key_range(t, key),
                    "in `[package]`",
                    PACKAGE_KEYS.iter().copied(),
                ),
            }
        }
        for key in ["name", "edition"] {
            if t.get(key).is_none() {
                self.error(header.clone(), format!("missing `{key}` in `[package]`"));
            }
        }
        manifest.edition = edition.unwrap_or_default();
        p.name = name?;
        Some(p)
    }

    /// `package.<key> = { workspace = true }` (`inner`): the value of `[workspace.package]`
    /// (`docs/spec/packages.md` 8.2).
    fn inherit(
        &mut self,
        t: &Table,
        key: &str,
        inner: &Table,
        p: &mut Package,
        manifest: &mut Manifest,
        edition: &mut Option<String>,
    ) {
        if !self.workspace_true(inner, &format!("`package.{key}`")) {
            return;
        }
        let r = key_range(t, key);
        if !INHERITED_KEYS.contains(&key) {
            self.error(
                r,
                format!("`package.{key}` cannot be taken from the workspace"),
            );
            return;
        }
        let Some(ws) = self.ws else {
            self.not_in_workspace(r);
            return;
        };
        let w = &ws.table.package;
        let found = match key {
            "version" => w.version.clone().map(|v| p.version = Some(v)),
            "edition" => w.edition.clone().map(|e| *edition = Some(e)),
            "toolchain" => w.toolchain.clone().map(|v| manifest.toolchain = Some(v)),
            "license" => w.license.clone().map(|v| p.license = Some(v)),
            "license-file" => w.license_file.clone().map(|v| p.license_file = Some(v)),
            "description" => w.description.clone().map(|v| p.description = Some(v)),
            "repository" => w.repository.clone().map(|v| p.repository = Some(v)),
            _ => w.authors.clone().map(|v| p.authors = v),
        };
        if found.is_none() {
            self.error(r, format!("`[workspace.package]` has no `{key}`"));
        }
    }

    /// Whether the table `inner` is `{ workspace = true }` (`shown` names what it is the value
    /// of); E2513 when it has another key or value.
    fn workspace_true(&mut self, inner: &Table, shown: &str) -> bool {
        let mut ok = true;
        for (k, item) in inner.iter() {
            if k != "workspace" {
                let message =
                    format!("`workspace = true` of {shown} cannot be combined with `{k}`");
                self.error(key_range(inner, k), message);
                ok = false;
            } else if !matches!(item.value, Value::Boolean(true)) {
                let message = format!("expected `true` for `workspace` of {shown}");
                let r = self.value_range(inner, k, item);
                self.error(r, message);
                ok = false;
            }
        }
        ok
    }

    /// `workspace = true` outside a workspace (at `r`).
    fn not_in_workspace(&mut self, r: Range<usize>) {
        let d = Diagnostic::new(
            Code::E(2513),
            Severity::Error,
            "`workspace = true` needs a workspace, and this package is not a member of one",
            Stage::Driver,
        )
        .with_primary(self.span(r), "")
        .with_note(
            "a package is a member when a `puy.toml` with `[workspace]` above it lists its folder in `members`",
        );
        self.diags.push(d);
    }

    /// `[workspace]` of a workspace root (`header`: the range of its key;
    /// `docs/spec/packages.md` 8.1).
    fn workspace(&mut self, t: &Table, header: Range<usize>) -> WorkspaceTable {
        let mut out = WorkspaceTable::default();
        for (key, item) in t.iter() {
            match key {
                "members" => out.members = self.members(t, key, item),
                "package" => {
                    if let Some(p) = self.table(t, key, "`workspace.package`") {
                        out.package = self.workspace_package(p);
                    }
                }
                "dependencies" => {
                    if let Some(d) = self.table(t, key, "`workspace.dependencies`") {
                        self.ws_root = true;
                        out.dependencies = self.dependencies(d);
                        self.ws_root = false;
                    }
                }
                "sources" => {
                    if let Some(s) = self.table(t, key, "`workspace.sources`") {
                        (out.sources, out.default_source) = self.sources(s);
                    }
                }
                "warnings" => {
                    if let Some(w) = self.table(t, key, "`workspace.warnings`") {
                        out.warnings = self.warnings(w);
                    }
                }
                "runtime" => {
                    if let Some(r) = self.table(t, key, "`workspace.runtime`") {
                        out.runtime = self.runtime(r);
                    }
                }
                "fmt" => {
                    if let Some(f) = self.table(t, key, "`workspace.fmt`") {
                        out.fmt_exclude = self.fmt(f);
                    }
                }
                "extensions" => {
                    if let Some(e) = self.table(t, key, "`workspace.extensions`") {
                        (out.extensions, out.prebuilt) = self.extensions(e, "workspace.extensions");
                    }
                }
                _ => self.unknown_key(
                    key,
                    key_range(t, key),
                    "in `[workspace]`",
                    WORKSPACE_KEYS.iter().copied(),
                ),
            }
        }
        if t.get("members").is_none() {
            self.error(header, "missing `members` in `[workspace]`".to_string());
        }
        out
    }

    /// `workspace.members`: the folders of the members, from the root.
    fn members(&mut self, t: &Table, key: &str, item: &Item) -> Vec<(String, Span)> {
        let shown = "`workspace.members`";
        let Value::Array(a) = &item.value else {
            self.expected(t, key, item, "an array of strings", shown);
            return Vec::new();
        };
        let mut out: Vec<(String, Span)> = Vec::new();
        for (i, element) in a.items().iter().enumerate() {
            let r = self
                .scalar_range(element)
                .unwrap_or_else(|| key_range(t, key));
            let Value::String(text) = &element.value else {
                let message = format!(
                    "expected a string for element {} of {shown}, found {}",
                    i + 1,
                    element.value.kind_name()
                );
                self.error(r, message);
                continue;
            };
            let dir = text.strip_suffix('/').unwrap_or(text);
            let wrong = dir.is_empty()
                || dir.contains('\\')
                || dir.starts_with('/')
                || dir.as_bytes().get(1) == Some(&b':')
                || dir.split('/').any(|p| matches!(p, "" | "." | ".."))
                || dir.contains(['*', '?']);
            if wrong {
                let message = format!(
                    "invalid member `{text}` in {shown}: it must be a folder under the root, such as `core` or `libs/core`"
                );
                self.error(r, message);
                continue;
            }
            if out.iter().any(|(d, _)| d == dir) {
                self.error(r, format!("the member `{dir}` is listed twice in {shown}"));
                continue;
            }
            out.push((dir.to_string(), self.span(r)));
        }
        out
    }

    /// `[workspace.package]`: the values the members can take.
    fn workspace_package(&mut self, t: &Table) -> WorkspacePackage {
        let mut out = WorkspacePackage::default();
        for (key, item) in t.iter() {
            let shown = format!("`workspace.package.{key}`");
            match key {
                "version" => out.version = self.version(t, key, item, &shown),
                "edition" => out.edition = self.edition_as(t, key, item, &shown),
                "toolchain" => out.toolchain = self.version(t, key, item, &shown),
                "license" => {
                    out.license = self.string(t, key, item, &shown);
                    if let Some(text) = out.license.clone() {
                        self.license(t, key, item, &text);
                    }
                }
                "license-file" => out.license_file = self.string(t, key, item, &shown),
                "description" => out.description = self.string(t, key, item, &shown),
                "repository" => out.repository = self.string(t, key, item, &shown),
                "authors" => out.authors = Some(self.strings(t, key, item, &shown)),
                _ => self.unknown_key(
                    key,
                    key_range(t, key),
                    "in `[workspace.package]`",
                    INHERITED_KEYS.iter().copied(),
                ),
            }
        }
        out
    }

    /// `[tasks]` (`docs/spec/packages.md` 8.4): each task, with the names it depends on checked
    /// and no cycle.
    fn tasks(&mut self, t: &Table) -> Vec<Task> {
        let mut out = Vec::new();
        // The range of each name in `depends`, for the errors
        let mut depends_at: Vec<Vec<Range<usize>>> = Vec::new();
        for (name, item) in t.iter() {
            let shown = format!("`tasks.{name}`");
            let mut task = Task {
                name: name.to_string(),
                commands: Vec::new(),
                depends: Vec::new(),
                dir: None,
                env: Vec::new(),
            };
            let mut at = Vec::new();
            let errors = self.diags.len();
            match &item.value {
                Value::Array(_) => {
                    if let Some(c) = self.command(t, name, item, &shown) {
                        task.commands.push(c);
                    }
                }
                Value::Table(spec) => {
                    for (key, value) in spec.iter() {
                        let what = format!("`tasks.{name}.{key}`");
                        match key {
                            "cmd" => {
                                if let Some(c) = self.command(spec, key, value, &what) {
                                    task.commands.push(c);
                                }
                            }
                            "commands" => {
                                let Value::Array(a) = &value.value else {
                                    self.expected(spec, key, value, "an array of commands", &what);
                                    continue;
                                };
                                if a.items().is_empty() {
                                    self.error(
                                        key_range(spec, key),
                                        format!("{what} needs a command"),
                                    );
                                }
                                for (i, c) in a.items().iter().enumerate() {
                                    let shown = format!("command {} of {what}", i + 1);
                                    if let Some(c) = self.command(spec, key, c, &shown) {
                                        task.commands.push(c);
                                    }
                                }
                            }
                            "depends" => {
                                task.depends = self.strings(spec, key, value, &what);
                                if let Value::Array(a) = &value.value {
                                    at = a
                                        .items()
                                        .iter()
                                        .map(|e| {
                                            self.scalar_range(e)
                                                .unwrap_or_else(|| key_range(spec, key))
                                        })
                                        .collect();
                                }
                            }
                            "dir" => task.dir = self.string(spec, key, value, &what),
                            "env" => {
                                let Value::Table(env) = &value.value else {
                                    self.expected(spec, key, value, "a table of strings", &what);
                                    continue;
                                };
                                for (var, v) in env.iter() {
                                    let shown = format!("`tasks.{name}.env.{var}`");
                                    if let Some(v) = self.string(env, var, v, &shown) {
                                        task.env.push((var.to_string(), v));
                                    }
                                }
                            }
                            _ => self.unknown_key(
                                key,
                                key_range(spec, key),
                                &format!("in {shown}"),
                                TASK_KEYS.iter().copied(),
                            ),
                        }
                    }
                    let ways: Vec<&str> = ["cmd", "commands"]
                        .into_iter()
                        .filter(|k| spec.get(k).is_some())
                        .collect();
                    match ways[..] {
                        [] => self.error(
                            key_range(t, name),
                            format!("{shown} needs `cmd` or `commands`"),
                        ),
                        [_, second] => self.error(
                            key_range(spec, second),
                            format!("{shown} has both `cmd` and `commands`"),
                        ),
                        _ => {}
                    }
                }
                _ => {
                    self.expected(t, name, item, "an array of strings or a table", &shown);
                }
            }
            if self.diags.len() == errors {
                out.push(task);
                depends_at.push(at);
            }
        }
        // The names in `depends`, then the cycles (`docs/spec/packages.md` 8.4)
        // Every name written, with or without errors of its own
        let names: Vec<String> = t.iter().map(|(n, _)| n.to_string()).collect();
        let mut known = true;
        for (task, at) in out.iter().zip(&depends_at) {
            for (dep, r) in task.depends.iter().zip(at) {
                if names.contains(dep) {
                    continue;
                }
                known = false;
                let span = self.span(r.clone());
                let mut d = Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    format!(
                        "the task `{}` depends on `{dep}`, which `[tasks]` does not have",
                        task.name
                    ),
                    Stage::Driver,
                )
                .with_primary(span, "");
                if let Some(s) = similar_name(dep, names.iter().map(String::as_str)) {
                    d = d.with_note(format!("a task with a similar name is `{s}`"));
                }
                self.diags.push(d);
            }
        }
        if known && let Some(cycle) = task_cycle(&out) {
            let route: Vec<String> = cycle.iter().map(|n| format!("`{n}`")).collect();
            let r = key_range(t, &cycle[0]);
            self.error(
                r,
                format!(
                    "the tasks depend on each other in a cycle: {}",
                    route.join(" -> ")
                ),
            );
            return Vec::new();
        }
        out
    }

    /// A command of a task: a non-empty array of strings (`shown` names it).
    fn command(&mut self, t: &Table, key: &str, item: &Item, shown: &str) -> Option<Vec<String>> {
        let errors = self.diags.len();
        let words = self.strings(t, key, item, shown);
        if self.diags.len() > errors {
            return None;
        }
        if words.is_empty() {
            self.error(
                self.value_range(t, key, item),
                format!("{shown} needs a command"),
            );
            return None;
        }
        Some(words)
    }

    /// The SPDX expression of `license` (`docs/spec/packages.md` 11.1): its errors (E2513) and
    /// deprecated identifiers (W0038) at their places in the string, with what to write instead
    /// as suggestions. In a string with escapes or on more than one line they are at the value,
    /// and what to write instead is in the notes.
    fn license(&mut self, t: &Table, key: &str, item: &Item, text: &str) {
        let inside = self
            .scalar_range(item)
            .filter(|r| r.len() == text.len() + 2)
            .map(|r| r.start + 1);
        for p in crate::license::check(text) {
            let r = match inside {
                Some(at) if p.range.is_empty() => char_range(self.src, at + p.range.start),
                Some(at) => at + p.range.start..at + p.range.end,
                None => self.value_range(t, key, item),
            };
            let span = self.span(r);
            let mut d = if p.is_error() {
                Diagnostic::new(Code::E(2513), Severity::Error, p.message, Stage::Driver)
            } else {
                Diagnostic::warning(Code::W(38), p.message, Stage::Driver)
            }
            .with_primary(span, "");
            for n in p.notes {
                d = d.with_note(n);
            }
            for with in p.replacements {
                d = match inside {
                    Some(_) => d.with_fix(Fix::suggestion(
                        format!("replace with `{with}`"),
                        vec![TextEdit::replace(self.file, span.range, with.clone())],
                    )),
                    None => d.with_note(format!("write `{with}` instead")),
                };
            }
            self.diags.push(d);
        }
    }

    /// `[warnings]`: `name = "on" | "off" | "error"` with the names of `diagnostics.md` 5 (only
    /// those: a name of the other compilers is an error, with the name it stands for).
    fn warnings(&mut self, t: &Table) -> Vec<(Code, WarnState)> {
        let mut out = Vec::new();
        for (key, item) in t.iter() {
            let range = key_range(t, key);
            // The names as written (`{$WARN}` takes them in any case)
            let code = codes::warning_names()
                .find(|n| *n == key)
                .and_then(codes::warning_by_name);
            let Some(code) = code else {
                let span = self.span(range);
                let mut d = Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    format!("unknown warning name `{key}` in `[warnings]`"),
                    Stage::Driver,
                )
                .with_primary(span, "");
                let similar = codes::delphi_warning_name(key)
                    .or_else(|| codes::warning_names().find(|n| n.eq_ignore_ascii_case(key)))
                    .or_else(|| similar_name(key, codes::warning_names()));
                if let Some(s) = similar {
                    d = d.with_fix(Fix::suggestion(
                        format!("replace with `{s}`"),
                        vec![TextEdit::replace(self.file, span.range, s)],
                    ));
                }
                self.diags.push(d);
                continue;
            };
            // The runtime warnings are switched by the runtime settings (`docs/spec/packages.md`
            // 2.1), so that a built program has them too
            if codes::is_runtime_warning(code) {
                let d = Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    format!("`{key}` is a runtime warning and cannot be set in `[warnings]`"),
                    Stage::Driver,
                )
                .with_primary(self.span(range), "")
                .with_note(format!(
                    "set it with `runtime-warnings = \"{key}=off\"` in `[runtime]`"
                ));
                self.diags.push(d);
                continue;
            }
            let shown = format!("`warnings.{key}`");
            let Some(state) = self.string(t, key, item, &shown) else {
                continue;
            };
            let state = match state.as_str() {
                "on" => WarnState::On,
                "off" => WarnState::Off,
                "error" => WarnState::Error,
                _ => {
                    let message =
                        format!("expected `on`, `off` or `error` for {shown}, found `{state}`");
                    self.error(self.value_range(t, key, item), message);
                    continue;
                }
            };
            out.push((code, state));
        }
        out
    }

    /// `[runtime]`: the runtime settings by the names of the table of the runtime (`SETTINGS`),
    /// each value checked as far as it can be without the file system (the rest is checked when
    /// the runtime starts, F0006).
    fn runtime(&mut self, t: &Table) -> RuntimeConfig {
        let mut out = RuntimeConfig::new();
        for (key, item) in t.iter() {
            let Some(spec) = crate::runtime::setting_spec(key) else {
                let names: Vec<String> = SETTINGS.iter().map(SettingSpec::name).collect();
                self.unknown_key(
                    key,
                    key_range(t, key),
                    "in `[runtime]`",
                    names.iter().map(String::as_str),
                );
                continue;
            };
            let shown = format!("`runtime.{key}`");
            let value = match (&item.value, spec.value) {
                (Value::String(s), _) => s.clone(),
                (Value::Integer(n), ConfigValue::Integer) => n.to_string(),
                (Value::Boolean(b), ConfigValue::Flag) => if *b { "1" } else { "0" }.to_string(),
                (_, kind) => {
                    let what = match kind {
                        ConfigValue::Text => "a string",
                        ConfigValue::Integer => "an integer or a string",
                        ConfigValue::Flag => "a boolean or a string",
                    };
                    self.expected(t, key, item, what, &shown);
                    continue;
                }
            };
            if let Err(message) = spec.check(&value) {
                let detail = crate::runtime::setting_message_parts(&message)
                    .map_or(message.as_str(), |(_, detail)| detail);
                let message = format!("invalid value for {shown}: {detail}");
                self.error(self.value_range(t, key, item), message);
                continue;
            }
            out.insert(key.to_string(), value);
        }
        out
    }

    /// `[executable]` (`docs/spec/build.md` 2.6): its keys, and in `puy.toml` the tables
    /// `[executable.<name>]` of the programs of `bin/`, whose names it returns with where they
    /// are written (a script is one program: inline metadata has no such table).
    fn executable(&mut self, t: &Table, manifest: &mut Manifest) -> Vec<(String, Span)> {
        let mut programs = Vec::new();
        let source = if self.inline {
            ExecutableSource::Inline
        } else {
            ExecutableSource::Package
        };
        for (key, item) in t.iter() {
            match &item.value {
                Value::Table(inner) if !self.inline => {
                    let range = key_range(t, key);
                    let (globs, gzip, keys) = self.executable_keys(inner, key);
                    manifest.program_resources.push((key.to_string(), globs));
                    manifest
                        .program_resources_gzip
                        .push((key.to_string(), gzip));
                    manifest.program_executables.push((key.to_string(), keys));
                    programs.push((key.to_string(), self.span(range)));
                }
                _ => {
                    let mut keys = std::mem::take(&mut manifest.executable);
                    let globs = self.executable_key(t, key, item, "executable", &source, &mut keys);
                    manifest.executable = keys;
                    match globs {
                        Some((false, globs)) => manifest.executable_resources = globs,
                        Some((true, globs)) => manifest.executable_resources_gzip = globs,
                        None => {}
                    }
                }
            }
        }
        programs
    }

    /// The keys of `[executable.<program>]`: the patterns of its `resources` and of its
    /// `resources-gzip`, and its other keys.
    #[allow(clippy::type_complexity)]
    fn executable_keys(
        &mut self,
        t: &Table,
        program: &str,
    ) -> (Vec<ResourceGlob>, Vec<ResourceGlob>, ExecutableKeys) {
        let mut globs = Vec::new();
        let mut gzip = Vec::new();
        let mut keys = ExecutableKeys::default();
        let table = format!("executable.{program}");
        let source = ExecutableSource::Program(program.to_string());
        for (key, item) in t.iter() {
            match self.executable_key(t, key, item, &table, &source, &mut keys) {
                Some((false, g)) => globs = g,
                Some((true, g)) => gzip = g,
                None => {}
            }
        }
        (globs, gzip, keys)
    }

    /// One key of `[executable]` (`shown`, the table): its kind and its value, kept in `keys`,
    /// and for `resources` and `resources-gzip` (`true`) its patterns.
    fn executable_key(
        &mut self,
        t: &Table,
        key: &str,
        item: &Item,
        table: &str,
        source: &ExecutableSource,
        keys: &mut ExecutableKeys,
    ) -> Option<(bool, Vec<ResourceGlob>)> {
        let shown = format!("`{table}.{key}`");
        match key {
            // A script has one program: its files are written at the top (`docs/spec/build.md`
            // 5.1)
            "resources" | "resources-gzip" if self.inline => self.error(
                key_range(t, key),
                format!(
                    "`executable.{key}` is not allowed in inline metadata: write `{key}` at the top"
                ),
            ),
            "resources" | "resources-gzip" => {
                let globs = self.resources(t, key, item, &format!("{table}.{key}"));
                return Some((key == "resources-gzip", globs));
            }
            "icon" | "product-name" | "company" | "copyright" => {
                let value = self.string(t, key, item, &shown);
                *match key {
                    "icon" => &mut keys.icon,
                    "product-name" => &mut keys.product_name,
                    "company" => &mut keys.company,
                    _ => &mut keys.copyright,
                } = value.map(|value| source.setting(value));
            }
            "dpi-aware" | "require-admin" | "separate-extensions" => {
                let value = match item.value {
                    Value::Boolean(b) => Some(b),
                    _ => {
                        self.expected(t, key, item, "a boolean", &shown);
                        None
                    }
                };
                *match key {
                    "dpi-aware" => &mut keys.dpi_aware,
                    "require-admin" => &mut keys.require_admin,
                    _ => &mut keys.separate_extensions,
                } = value.map(|value| source.setting(value));
            }
            "subsystem" => {
                let r = self.value_range(t, key, item);
                let value = self.string(t, key, item, &shown);
                match value.as_deref() {
                    None => {}
                    Some("console") => keys.subsystem = value.map(|value| source.setting(value)),
                    Some("gui") => self.error(
                        r,
                        "`subsystem = \"gui\"` is not supported yet (planned for M8)".to_string(),
                    ),
                    Some(other) => self.error(
                        r,
                        format!(
                            "invalid value for {shown}: expected `\"console\"` or `\"gui\"`, \
                             found `\"{other}\"`"
                        ),
                    ),
                }
            }
            "linux-libc" => {
                let r = self.value_range(t, key, item);
                if let Some(value) = self.string(t, key, item, &shown) {
                    match Libc::parse(&value) {
                        Some(libc) => keys.linux_libc = Some(source.setting(libc)),
                        None => self.error(
                            r,
                            format!(
                                "invalid value for {shown}: expected `\"musl\"` or `\"gnu\"`, \
                                 found `\"{value}\"`"
                            ),
                        ),
                    }
                }
            }
            _ => self.unknown_key(
                key,
                key_range(t, key),
                &format!("in `[{table}]`"),
                EXECUTABLE_KEYS.iter().copied(),
            ),
        }
        None
    }

    /// The patterns of `resources` (`shown`: where, as `package.resources`;
    /// `docs/spec/build.md` 5.1), without the wrong ones: a pattern of `puy.toml` that names no
    /// place a resource cannot come from.
    fn resources(&mut self, t: &Table, key: &str, item: &Item, shown: &str) -> Vec<ResourceGlob> {
        self.patterns(t, key, item, shown, crate::resources::forbidden)
    }

    /// An array of patterns of `puy.toml` (`crate::glob::problem`; `shown`: where, as
    /// `fmt.exclude`), without the wrong ones: `forbidden` also gives why one cannot be there.
    fn patterns(
        &mut self,
        t: &Table,
        key: &str,
        item: &Item,
        shown: &str,
        forbidden: fn(&str) -> Option<&'static str>,
    ) -> Vec<ResourceGlob> {
        let Value::Array(a) = &item.value else {
            self.expected(t, key, item, "an array of strings", &format!("`{shown}`"));
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, element) in a.items().iter().enumerate() {
            let r = self
                .scalar_range(element)
                .unwrap_or_else(|| key_range(t, key));
            match &element.value {
                Value::String(p) => match crate::glob::problem(p).or_else(|| forbidden(p)) {
                    None => out.push(ResourceGlob {
                        pattern: p.clone(),
                        span: self.span(r),
                    }),
                    Some(why) => {
                        self.error(r, format!("invalid pattern `{p}` in `{shown}`: {why}"));
                    }
                },
                v => {
                    let message = format!(
                        "expected a string for element {} of `{shown}`, found {}",
                        i + 1,
                        v.kind_name()
                    );
                    self.error(r, message);
                }
            }
        }
        out
    }

    /// `[translations]` (`docs/spec/packages.md` 10.4): the folder of `dir` (the default one when
    /// it is not written or is wrong).
    fn translations(&mut self, t: &Table) -> String {
        let mut dir = DEFAULT_TRANSLATIONS_DIR.to_string();
        for (key, item) in t.iter() {
            if key != "dir" {
                self.unknown_key(
                    key,
                    key_range(t, key),
                    "in `[translations]`",
                    ["dir"].into_iter(),
                );
                continue;
            }
            let Some(d) = self.string(t, key, item, "`translations.dir`") else {
                continue;
            };
            let r = self.scalar_range(item).unwrap_or_else(|| key_range(t, key));
            let trimmed = d.strip_suffix('/').unwrap_or(&d);
            let why = if trimmed.is_empty() {
                Some("it is empty")
            } else if trimmed.contains(['*', '?']) {
                // `dir` names one folder; the translations are matched as `{dir}/*.po`
                Some("it must be a folder, not a pattern")
            } else {
                puy_host::check_resource_name(trimmed)
                    .or_else(|| crate::resources::forbidden(trimmed))
            };
            match why {
                None => dir = trimmed.to_string(),
                Some(why) => self.error(
                    r,
                    format!("invalid folder `{d}` in `translations.dir`: {why}"),
                ),
            }
        }
        dir
    }

    /// `[web]` (`docs/spec/build.md` 2.2): `output`, when it is written and right.
    fn web(&mut self, t: &Table) -> Option<String> {
        let mut output = None;
        for (key, item) in t.iter() {
            if key != "output" {
                self.unknown_key(key, key_range(t, key), "in `[web]`", ["output"].into_iter());
                continue;
            }
            let Some(d) = self.string(t, key, item, "`web.output`") else {
                continue;
            };
            let r = self.scalar_range(item).unwrap_or_else(|| key_range(t, key));
            match web_output_problem(&d, self.dir.as_deref()) {
                None => output = Some(d.strip_suffix('/').unwrap_or(&d).to_string()),
                Some(why) => self.error(r, format!("invalid folder `{d}` in `web.output`: {why}")),
            }
        }
        output
    }

    /// `[fmt]` (`docs/spec/fmt.md` 6.6): the patterns of `exclude`, without the wrong ones.
    fn fmt(&mut self, t: &Table) -> Vec<String> {
        let exclude = self.only_patterns(t, "fmt", "exclude");
        exclude.into_iter().map(|g| g.pattern).collect()
    }

    /// The table `[table]`, whose only key is the array of patterns `key`.
    fn only_patterns(&mut self, t: &Table, table: &str, key: &str) -> Vec<ResourceGlob> {
        let mut out = Vec::new();
        for (written, item) in t.iter() {
            if written == key {
                out = self.patterns(t, key, item, &format!("{table}.{key}"), |_| None);
            } else {
                self.unknown_key(
                    written,
                    key_range(t, written),
                    &format!("in `[{table}]`"),
                    [key].into_iter(),
                );
            }
        }
        out
    }

    /// `[extensions]` or `[workspace.extensions]` (`table`: its name; `docs/spec/build.md` 6.1):
    /// the crates and the prebuilt extensions, without the wrong ones.
    fn extensions(
        &mut self,
        t: &Table,
        table: &str,
    ) -> (Vec<ExtensionCrate>, Vec<PrebuiltExtension>) {
        let mut out = Vec::new();
        let mut prebuilt = Vec::new();
        for (name, item) in t.iter() {
            let r = key_range(t, name);
            if !is_crate_name(name) {
                let d = Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    format!("invalid crate name `{name}` in `[{table}]`"),
                    Stage::Driver,
                )
                .with_primary(self.span(r), "")
                .with_note(
                    "the name of a Rust crate is 1 to 64 ASCII letters, digits, `-` and `_`, \
                     starting with a letter",
                );
                self.diags.push(d);
                continue;
            }
            let shown = format!("extension crate `{name}`");
            match &item.value {
                Value::String(version) => out.push(ExtensionCrate {
                    name: name.to_string(),
                    version: Some(version.clone()),
                    source: ExtensionSource::Registry,
                    features: Vec::new(),
                }),
                Value::Table(spec) if spec.get("prebuilt").is_some() => {
                    prebuilt.extend(self.prebuilt_extension(name, r, spec));
                }
                Value::Table(spec) => {
                    if let Some(c) = self.extension_crate(name, r, spec, &shown) {
                        out.push(c);
                    }
                }
                _ => self.expected(t, name, item, "a version or a table", &shown),
            }
        }
        (out, prebuilt)
    }

    /// A prebuilt extension (`header`: the range of its name): `prebuilt` alone
    /// (`docs/spec/build.md` 6.9).
    fn prebuilt_extension(
        &mut self,
        name: &str,
        header: Range<usize>,
        t: &Table,
    ) -> Option<PrebuiltExtension> {
        let errors = self.diags.len();
        let shown = format!("extension `{name}`");
        let mut path = String::new();
        for (key, item) in t.iter() {
            if key == "prebuilt" {
                path = self
                    .string(t, key, item, &format!("`prebuilt` of {shown}"))
                    .unwrap_or_default();
                if path.is_empty() && self.diags.len() == errors {
                    let r = self.value_range(t, key, item);
                    self.error(r, format!("`prebuilt` of {shown} is empty"));
                }
            } else if EXTENSION_KEYS.contains(&key) {
                let message = format!("{shown} has both `prebuilt` and `{key}`");
                self.error(key_range(t, key), message);
            } else {
                let place = format!("in {shown}");
                self.unknown_key(key, key_range(t, key), &place, ["prebuilt"].into_iter());
            }
        }
        (self.diags.len() == errors).then(|| PrebuiltExtension {
            name: name.to_string(),
            path,
            span: self.span(header),
        })
    }

    /// An extension crate written as a table (`header`: the range of its name).
    fn extension_crate(
        &mut self,
        name: &str,
        header: Range<usize>,
        t: &Table,
        shown: &str,
    ) -> Option<ExtensionCrate> {
        let errors = self.diags.len();
        let mut version = None;
        let mut sources: Vec<(&str, String)> = Vec::new();
        let mut refs: Vec<(&str, String)> = Vec::new();
        let mut features = Vec::new();
        for (key, item) in t.iter() {
            let what = format!("`{key}` of {shown}");
            match key {
                "version" => version = self.string(t, key, item, &what),
                "path" | "git" => {
                    if let Some(s) = self.string(t, key, item, &what) {
                        sources.push((key, s));
                    }
                }
                "tag" | "rev" | "branch" => {
                    if let Some(s) = self.string(t, key, item, &what) {
                        refs.push((key, s));
                    }
                }
                "features" => features = self.strings(t, key, item, &what),
                _ => self.unknown_key(
                    key,
                    key_range(t, key),
                    &format!("in {shown}"),
                    EXTENSION_KEYS.iter().copied().chain(["prebuilt"]),
                ),
            }
        }
        if self.diags.len() > errors {
            return None;
        }
        if let [(first, _), (second, _), ..] = sources[..] {
            let message = format!("{shown} has both `{first}` and `{second}`");
            self.error(key_range(t, second), message);
            return None;
        }
        if let [(first, _), (second, _), ..] = refs[..] {
            let message = format!("{shown} has both `{first}` and `{second}`");
            self.error(key_range(t, second), message);
            return None;
        }
        let is_git = matches!(sources.first(), Some(("git", _)));
        if let (Some((key, _)), false) = (refs.first(), is_git) {
            let message = format!("`{key}` of {shown} needs `git`");
            self.error(key_range(t, key), message);
            return None;
        }
        if let Some((_, url)) = sources.first().filter(|_| is_git)
            && !is_git_url(url)
        {
            let message =
                format!("`git` of {shown} must be a URL such as `https://example.com/repo.git`");
            let r = self.value_range(t, "git", t.get("git").expect("`git` was read"));
            self.error(r, message);
            return None;
        }
        let source = match sources.pop() {
            None => ExtensionSource::Registry,
            Some(("path", p)) => ExtensionSource::Path(p),
            Some((_, url)) => ExtensionSource::Git {
                url,
                reference: match refs.pop() {
                    None => GitRef::Head,
                    Some(("tag", s)) => GitRef::Tag(s),
                    Some(("rev", s)) => GitRef::Rev(s),
                    Some((_, s)) => GitRef::Branch(s),
                },
            },
        };
        if version.is_none() && source == ExtensionSource::Registry {
            self.error(header, format!("{shown} needs `version`, `path` or `git`"));
            return None;
        }
        Some(ExtensionCrate {
            name: name.to_string(),
            version,
            source,
            features,
        })
    }

    /// `[dependencies]`.
    fn dependencies(&mut self, t: &Table) -> Vec<Dependency> {
        let mut out = Vec::new();
        for (name, item) in t.iter() {
            if !self.package_name(key_range(t, name), name) {
                continue;
            }
            match &item.value {
                Value::String(range) => {
                    if let Some(set) = self.range(t, name, item, range, name) {
                        out.push(Dependency {
                            name: name.to_string(),
                            version: Some((range.clone(), set)),
                            source: DependencySource::Default,
                            span: self.span(key_range(t, name)),
                        });
                    }
                }
                Value::Table(spec) => {
                    if let Some(d) = self.dependency(name, key_range(t, name), spec) {
                        out.push(d);
                    }
                }
                _ => {
                    let shown = format!("dependency `{name}`");
                    self.expected(t, name, item, "a version range or a table", &shown);
                }
            }
        }
        out
    }

    /// A dependency written as a table (`header`: the range of its name).
    fn dependency(&mut self, name: &str, header: Range<usize>, t: &Table) -> Option<Dependency> {
        let shown = format!("dependency `{name}`");
        let inline = self.inline;
        let errors = self.diags.len();
        let mut version = None;
        let mut sources: Vec<(&str, String)> = Vec::new();
        let mut refs: Vec<(&str, String)> = Vec::new();
        // `workspace = true`: a member, or a row of `[workspace.dependencies]`
        // (`docs/spec/packages.md` 8.2). A script is never a member of a workspace, and a row of
        // `[workspace.dependencies]` takes nothing from it: there `workspace` is an unknown key
        let takes_workspace = !inline && !self.ws_root;
        if takes_workspace && t.get("workspace").is_some() {
            if !self.workspace_true(t, &shown) {
                return None;
            }
            return self.workspace_dependency(name, header);
        }
        for (key, item) in t.iter() {
            let what = format!("`{key}` of {shown}");
            match key {
                "version" => {
                    version = self
                        .string(t, key, item, &what)
                        .and_then(|r| Some((r.clone(), self.range(t, key, item, &r, name)?)))
                }
                "path" | "source" | "git" => {
                    if let Some(s) = self.string(t, key, item, &what) {
                        sources.push((key, s));
                    }
                }
                "tag" | "rev" | "branch" => {
                    if let Some(s) = self.string(t, key, item, &what) {
                        refs.push((key, s));
                    }
                }
                _ => self.unknown_key(
                    key,
                    key_range(t, key),
                    &format!("in {shown}"),
                    DEPENDENCY_KEYS
                        .iter()
                        .copied()
                        .filter(|k| takes_workspace || *k != "workspace"),
                ),
            }
        }
        if self.diags.len() > errors {
            return None;
        }
        if let [(first, _), (second, _), ..] = sources[..] {
            let message = format!("{shown} has more than one source (`{first}` and `{second}`)");
            self.error(key_range(t, second), message);
            return None;
        }
        if let [(first, _), (second, _), ..] = refs[..] {
            let message = format!("{shown} has both `{first}` and `{second}`");
            self.error(key_range(t, second), message);
            return None;
        }
        let is_git = matches!(sources.first(), Some(("git", _)));
        if let (Some((key, _)), false) = (refs.first(), is_git) {
            let message = format!("`{key}` of {shown} needs `git`");
            self.error(key_range(t, key), message);
            return None;
        }
        if let Some((_, url)) = sources.first().filter(|_| is_git)
            && !is_git_url(url)
        {
            let message =
                format!("`git` of {shown} must be a URL such as `https://example.com/repo.git`");
            let r = self.value_range(t, "git", t.get("git").expect("`git` was read"));
            self.error(r, message);
            return None;
        }
        let source = match sources.pop() {
            None => DependencySource::Default,
            Some(("path", p)) => DependencySource::Path(p),
            Some(("source", s)) => DependencySource::Named(s),
            Some((_, url)) => DependencySource::Git {
                url,
                reference: match refs.pop() {
                    None => GitRef::Head,
                    Some(("tag", s)) => GitRef::Tag(s),
                    Some(("rev", s)) => GitRef::Rev(s),
                    Some((_, s)) => GitRef::Branch(s),
                },
            },
        };
        if version.is_none() && matches!(source, DependencySource::Default) {
            self.error(header, format!("{shown} needs a version range or a source"));
            return None;
        }
        Some(Dependency {
            name: name.to_string(),
            version,
            source,
            span: self.span(header),
        })
    }

    /// The dependency `name = { workspace = true }` (`header`: the range of its name): the
    /// member of that name, as a path from the member's folder, or the row of
    /// `[workspace.dependencies]`, its path made one from the member's folder.
    fn workspace_dependency(&mut self, name: &str, header: Range<usize>) -> Option<Dependency> {
        let Some(ws) = self.ws else {
            self.not_in_workspace(header);
            return None;
        };
        let span = self.span(header.clone());
        if let Some((_, dir)) = ws.members.iter().find(|(n, _)| n == name) {
            return Some(Dependency {
                name: name.to_string(),
                version: None,
                source: DependencySource::Path(format!("{}{dir}", ws.to_root)),
                span,
            });
        }
        if let Some(d) = ws.table.dependencies.iter().find(|d| d.name == name) {
            let mut d = d.clone();
            if let DependencySource::Path(p) = &mut d.source
                && !(p.starts_with(['/', '\\']) || p.as_bytes().get(1) == Some(&b':'))
            {
                *p = format!("{}{p}", ws.to_root);
            }
            d.span = span;
            return Some(d);
        }
        let d = Diagnostic::new(
            Code::E(2513),
            Severity::Error,
            format!(
                "dependency `{name}` is not a member of the workspace and not in `[workspace.dependencies]`"
            ),
            Stage::Driver,
        )
        .with_primary(span, "")
        .with_note("`workspace = true` takes a member by its package name, or a row of `[workspace.dependencies]`");
        self.diags.push(d);
        None
    }

    /// A version range (`docs/spec/packages.md` 4.2) written as the value of `key` in `t`, for
    /// the dependency `dep`: an error points at the place in the string.
    fn range(
        &mut self,
        t: &Table,
        key: &str,
        item: &Item,
        text: &str,
        dep: &str,
    ) -> Option<VersionSet> {
        match crate::semver::parse_range(text) {
            Ok(set) => Some(set),
            Err(e) => {
                // Inside the quotes of a one-line string without escapes; else the whole value
                let r = match self.scalar_range(item) {
                    Some(r) if r.len() == text.len() + 2 => {
                        char_range(self.src, r.start + 1 + e.offset.min(text.len()))
                    }
                    _ => self.value_range(t, key, item),
                };
                self.error(
                    r,
                    format!(
                        "invalid version range for dependency `{dep}`: {}",
                        e.message
                    ),
                );
                None
            }
        }
    }

    /// `[sources]` (`docs/spec/packages.md` 6.1): the local repositories by name, and the
    /// default source.
    fn sources(&mut self, t: &Table) -> (Vec<NamedSource>, Option<String>) {
        let mut out = Vec::new();
        let mut default = None;
        for (name, item) in t.iter() {
            if name == "default" {
                default = self
                    .string(t, name, item, "`sources.default`")
                    .map(|d| (d, self.value_range(t, name, item)));
                continue;
            }
            let shown = format!("`sources.{name}`");
            let Some(spec) = self.table(t, name, &shown) else {
                continue;
            };
            let mut location = None;
            let errors = self.diags.len();
            for (key, item) in spec.iter() {
                match key {
                    "path" | "url" => {
                        let what = format!("`{key}` of {shown}");
                        let Some(value) = self.string(spec, key, item, &what) else {
                            continue;
                        };
                        if location.is_some() {
                            let message = format!("{shown} has both `path` and `url`");
                            self.error(key_range(spec, key), message);
                        } else if key == "path" {
                            location = Some(SourceLocation::Path(value));
                        } else if let Some(url) = http_url(&value) {
                            location = Some(SourceLocation::Url(url));
                        } else {
                            let message =
                                format!("`url` of {shown} must start with `http://` or `https://`");
                            let r = self.value_range(spec, key, item);
                            self.error(r, message);
                        }
                    }
                    _ => self.unknown_key(
                        key,
                        key_range(spec, key),
                        &format!("in {shown}"),
                        ["path", "url"].into_iter(),
                    ),
                }
            }
            match location {
                Some(location) if self.diags.len() == errors => out.push(NamedSource {
                    name: name.to_string(),
                    location,
                }),
                None if !spec.iter().any(|(k, _)| k == "path" || k == "url") => {
                    let message = format!("{shown} needs `path` or `url`");
                    self.error(key_range(t, name), message);
                }
                _ => {}
            }
        }
        let user = crate::config::user();
        let default = default.and_then(|(d, r)| {
            if out.iter().chain(&user.sources).any(|s| s.name == d) {
                Some(d)
            } else {
                self.error(r, format!("unknown source `{d}` in `sources.default`"));
                None
            }
        });
        (out, default)
    }

    /// The sources the dependencies name exist, and the dependencies that name none have a
    /// default source (`docs/spec/packages.md` 6.1).
    /// `default_written`: `default` is written in `[sources]` (an error in it was reported
    /// already).
    fn dependency_sources(
        &mut self,
        dependencies: &[Dependency],
        sources: &[NamedSource],
        default_source: Option<&str>,
        default_written: bool,
    ) {
        let user = crate::config::user();
        let defined = |name: &str| sources.iter().chain(&user.sources).any(|s| s.name == name);
        for d in dependencies {
            let message = match &d.source {
                DependencySource::Named(s) if !defined(s) => format!(
                    "dependency `{}` names the source `{s}`, which `[sources]` does not have",
                    d.name
                ),
                DependencySource::Default
                    if default_source.is_none()
                        && user.default_source.is_none()
                        && !default_written =>
                {
                    format!(
                        "dependency `{}` needs a source: `[sources]` has no `default`",
                        d.name
                    )
                }
                _ => continue,
            };
            self.diags.push(
                Diagnostic::new(Code::E(2513), Severity::Error, message, Stage::Driver)
                    .with_primary(d.span, "")
                    .with_note(if self.inline {
                        "a script takes the sources of its dependencies from `[sources]` of `config.toml` in \
                         `PUY_HOME` (`~/.puy` when it is not set), or names each by `path` or `git`"
                    } else {
                        "name a local repository or an HTTP index in `[sources]` (`team = { path = \"../repo\" }` \
                         or `team = { url = \"https://example.com/puy/\" }`) and choose it with \
                         `source = \"team\"` or `default = \"team\"`"
                    }),
            );
        }
    }
}

/// A cycle of the tasks through `depends` (the names, the first again at the end), if there is
/// one: found from the tasks in the order written.
fn task_cycle(tasks: &[Task]) -> Option<Vec<String>> {
    fn visit(
        tasks: &[Task],
        i: usize,
        state: &mut [u8],
        path: &mut Vec<usize>,
    ) -> Option<Vec<String>> {
        match state[i] {
            2 => return None,
            1 => {
                let from = path.iter().position(|&p| p == i).expect("on the path");
                let mut cycle: Vec<String> = path[from..]
                    .iter()
                    .map(|&p| tasks[p].name.clone())
                    .collect();
                cycle.push(tasks[i].name.clone());
                return Some(cycle);
            }
            _ => {}
        }
        state[i] = 1;
        path.push(i);
        for dep in &tasks[i].depends {
            if let Some(j) = tasks.iter().position(|t| &t.name == dep)
                && let Some(c) = visit(tasks, j, state, path)
            {
                return Some(c);
            }
        }
        path.pop();
        state[i] = 2;
        None
    }
    let mut state = vec![0u8; tasks.len()];
    (0..tasks.len()).find_map(|i| visit(tasks, i, &mut state, &mut Vec::new()))
}

/// The URL of an HTTP index as a source writes it, ending with `/` (`docs/spec/packages.md`
/// 6.1); `None` when it does not start with `http://` or `https://` or has nothing after that.
pub(crate) fn http_url(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))?;
    if rest.is_empty() || rest.starts_with('/') || text.contains(char::is_whitespace) {
        return None;
    }
    Some(if text.ends_with('/') {
        text.to_string()
    } else {
        format!("{text}/")
    })
}

/// Whether `name` is the name of a Rust crate as Cargo takes it: 1 to 64 ASCII letters, digits,
/// `-` and `_`, starting with a letter.
pub(crate) fn is_crate_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The extension crates of the project of the file `path` (`"<eval>"`: of the working
/// directory; `docs/spec/build.md` 6.4): the `[extensions]` of its package, or the
/// `[workspace.extensions]` of its workspace, with the folder (absolute) the paths of the crates
/// are from. `None` when there are none, or when the manifest has errors (the command reports
/// them when it reads it).
pub fn project_extensions(path: &str) -> Option<(std::path::PathBuf, Vec<ExtensionCrate>)> {
    let (shown, bytes) = find_manifest(path)?;
    let found = read_found(shown.clone(), bytes, 0, false);
    if found.diagnostics.iter().any(Diagnostic::is_error) {
        return None;
    }
    let (root, crates) = match &found.workspace {
        Some(w) => (w.root.clone(), w.table.extensions.clone()),
        None => (
            shown.strip_suffix("puy.toml").unwrap_or("").to_string(),
            found.manifest?.extensions,
        ),
    };
    if crates.is_empty() {
        return None;
    }
    let root = if root.is_empty() { "." } else { &root };
    Some((absolute(std::path::Path::new(root)), crates))
}

/// Whether `git` of a dependency is a URL Git can fetch (`docs/spec/packages.md` 1.3): a scheme
/// of Git (`https`, `http`, `ssh`, `git`, `file`) followed by `://`, or the form of `scp`
/// (`git@example.com:acme/tz.git`). A path is not one, as in Cargo.
fn is_git_url(text: &str) -> bool {
    if text.is_empty() || text.contains(char::is_whitespace) {
        return false;
    }
    // A host starting with `-` would be read as an option by ssh
    if let Some((scheme, rest)) = text.split_once("://") {
        let host = rest.split('/').next().unwrap_or_default();
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        return ["https", "http", "ssh", "git", "file"]
            .iter()
            .any(|s| s.eq_ignore_ascii_case(scheme))
            && !rest.is_empty()
            && !host.starts_with('-');
    }
    // `[user@]host:path`: a host of more than one character (not a drive letter) without `/`
    match text.split_once(':') {
        Some((host, path)) => {
            let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
            host.len() > 1
                && !host.starts_with('-')
                && !host.contains(['/', '\\'])
                && !path.is_empty()
        }
        None => false,
    }
}

/// The prefix of the units of a package (`docs/spec/packages.md` 3.2): `@acme/http-kit` is
/// `Acme.HttpKit`, each word of each part capitalized. For a name of the right form.
pub fn unit_prefix(name: &str) -> String {
    name.trim_start_matches('@')
        .split('/')
        .map(|part| {
            part.split('-')
                .map(|w| {
                    let mut c = w.chars();
                    c.next()
                        .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                        .unwrap_or_default()
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// Range of the leading block comment `(* ... *)` (located after skipping BOM, shebang, whitespace,
/// and newlines).
fn find_head_comment(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }
    if bytes[i..].starts_with(b"#!") {
        while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
            i += 1;
        }
    }
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }
    if !bytes[i..].starts_with(b"(*") || bytes[i..].starts_with(b"(*$") {
        return None;
    }
    let start = i;
    let mut j = i + 2;
    while j + 1 < bytes.len() {
        if bytes[j] == b'*' && bytes[j + 1] == b')' {
            return Some((start, j + 2));
        }
        j += 1;
    }
    None
}

/// Searches upward from the file's directory for `puy.toml`. The returned path is for diagnostics:
/// it is joined with `/` starting from the directory of the path passed to `puy`, with `../`
/// repeated for levels above the working directory (an OS-independent form, same idea as `{$I}`
/// paths; `docs/spec/directives.md` chapter 5).
pub fn find_manifest(path: &str) -> Option<(String, Vec<u8>)> {
    let cwd = std::env::current_dir().ok()?;
    // Directory of the given path (relative form for display, and the actual path for reading)
    let given_dir: Option<std::path::PathBuf> = if path == "<stdin>" || path == "<eval>" {
        None
    } else {
        std::path::Path::new(path)
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .map(|d| d.to_path_buf())
    };
    let abs_start = match &given_dir {
        Some(d) if d.is_absolute() => d.clone(),
        Some(d) => cwd.join(d),
        None => cwd.clone(),
    };
    // For display: components of the given directory (if it contains `..`, use the folded OS path)
    let simple_rel: Option<Vec<String>> = match &given_dir {
        Some(d) if !d.is_absolute() => {
            let mut parts = Vec::new();
            for c in d.components() {
                match c {
                    std::path::Component::Normal(n) => parts.push(n.to_string_lossy().into_owned()),
                    std::path::Component::CurDir => {}
                    _ => return find_manifest_os(&abs_start),
                }
            }
            Some(parts)
        }
        Some(_) => return find_manifest_os(&abs_start),
        None => Some(Vec::new()),
    };
    let parts = simple_rel?;
    let mut dir = Some(abs_start.as_path());
    let mut level = 0usize;
    while let Some(d) = dir {
        let candidate = d.join("puy.toml");
        if let Ok(bytes) = std::fs::read(&candidate) {
            let shown = if level <= parts.len() {
                let mut s = parts[..parts.len() - level].join("/");
                if !s.is_empty() {
                    s.push('/');
                }
                s + "puy.toml"
            } else {
                "../".repeat(level - parts.len()) + "puy.toml"
            };
            return Some((shown, bytes));
        }
        dir = d.parent();
        level += 1;
    }
    None
}

/// Fold before walking ancestors so both searches count the same levels as `root_prefix`
/// without resolving symbolic links (docs/spec/units.md 2.1 and 8.2).
fn fold_search_start(start: &std::path::Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for c in start.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Searches while displaying the folded OS path, e.g. when given an absolute path.
fn find_manifest_os(start: &std::path::Path) -> Option<(String, Vec<u8>)> {
    // Preserve the original spelling in diagnostics unless a parent step changes the search.
    let folded;
    let start = if start
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        folded = fold_search_start(start);
        &folded
    } else {
        start
    };
    let mut dir = Some(start);
    while let Some(d) = dir {
        let candidate = d.join("puy.toml");
        if let Ok(bytes) = std::fs::read(&candidate) {
            return Some((candidate.to_string_lossy().into_owned(), bytes));
        }
        dir = d.parent();
    }
    None
}

/// The package root (`docs/spec/units.md` 2.1): the nearest directory holding `puy.toml`, from the
/// directory of the passed file (the working directory for `-e` / stdin) upward. Returns how many
/// levels up it is and the file's path relative to it.
pub fn find_package_root(path: &str) -> Option<puy_core::driver::PackageRoot> {
    let cwd = std::env::current_dir().ok()?;
    let is_file = path != "<stdin>" && path != "<eval>";
    let start = if is_file {
        let p = std::path::Path::new(path);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        abs.parent()?.to_path_buf()
    } else {
        cwd
    };
    let start = fold_search_start(&start);
    let mut dir = Some(start.as_path());
    let mut levels = 0u32;
    while let Some(d) = dir {
        if d.join("puy.toml").is_file() {
            let file = if is_file {
                std::path::Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|name| {
                        let rel = start.strip_prefix(d).ok()?;
                        let mut parts: Vec<String> = rel
                            .components()
                            .map(|c| c.as_os_str().to_string_lossy().into_owned())
                            .collect();
                        parts.push(name.to_string());
                        Some(parts.join("/"))
                    })
            } else {
                None
            };
            return Some(puy_core::driver::PackageRoot {
                levels,
                file,
                unit_prefix: None,
                ..Default::default()
            });
        }
        dir = d.parent();
        levels += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_os = "wasi"))]
    use super::{ExecutableKeys, ExecutableSource, Manifest, check_project};
    use super::{NameError, Version, check_name, http_url, is_git_url, unit_prefix};
    #[cfg(not(target_os = "wasi"))]
    use puy_core::source::FileId;

    #[cfg(not(target_os = "wasi"))]
    fn executable_manifest() -> Manifest {
        let toml = "[package]\nname = \"app\"\nedition = \"2027\"\n\n\
                    [executable]\nicon = \"app.png\"\ncompany = \"Acme\"\ndpi-aware = true\n\n\
                    [executable.tool]\nicon = \"tool.ico\"\ndpi-aware = false\nrequire-admin = true\n";
        let (diagnostics, m) = check_project(FileId(0), toml.as_bytes(), false);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        m.expect("a manifest")
    }

    #[cfg(not(target_os = "wasi"))]
    fn reported(keys: &ExecutableKeys) -> Vec<(&'static str, &str, String)> {
        keys.report()
            .map(|key| (key.name, key.value, key.source().into_owned()))
            .collect()
    }

    // A program without its own table inherits every explicitly set package key.
    #[cfg(not(target_os = "wasi"))]
    #[test]
    fn executable_keys_without_a_program_table() {
        let m = executable_manifest();
        for program in [None, Some("app")] {
            let keys = m.executable_of(program, &ExecutableKeys::default());
            assert_eq!(
                reported(&keys),
                [
                    ("icon", "app.png", "puy.toml [executable]".to_string()),
                    ("dpi-aware", "true", "puy.toml [executable]".to_string()),
                    ("company", "Acme", "puy.toml [executable]".to_string()),
                ],
                "{program:?}"
            );
        }
    }

    // The program table overrides the package table one key at a time.
    #[cfg(not(target_os = "wasi"))]
    #[test]
    fn executable_keys_of_a_program() {
        let keys = executable_manifest().executable_of(Some("tool"), &ExecutableKeys::default());
        assert_eq!(
            reported(&keys),
            [
                ("icon", "tool.ico", "puy.toml [executable.tool]".to_string()),
                (
                    "dpi-aware",
                    "false",
                    "puy.toml [executable.tool]".to_string()
                ),
                (
                    "require-admin",
                    "true",
                    "puy.toml [executable.tool]".to_string()
                ),
                ("company", "Acme", "puy.toml [executable]".to_string()),
            ]
        );
    }

    // The command line wins key by key, leaving the other values and sources from the tables.
    #[cfg(not(target_os = "wasi"))]
    #[test]
    fn executable_arguments_win_over_tables() {
        let args = ExecutableKeys {
            icon: Some(ExecutableSource::Argument.setting("from-cli.ico".to_string())),
            company: Some(ExecutableSource::Argument.setting("Command Line Co".to_string())),
            ..Default::default()
        };
        let keys = executable_manifest().executable_of(Some("tool"), &args);
        assert_eq!(
            reported(&keys),
            [
                ("icon", "from-cli.ico", "--icon".to_string()),
                (
                    "dpi-aware",
                    "false",
                    "puy.toml [executable.tool]".to_string()
                ),
                (
                    "require-admin",
                    "true",
                    "puy.toml [executable.tool]".to_string()
                ),
                ("company", "Command Line Co", "--company".to_string()),
            ]
        );
    }

    // The URLs `git` accepts: a scheme of Git with `://`, or the form of `scp`; never a path.
    #[test]
    fn git_urls() {
        for (url, ok) in [
            ("https://example.com/acme/tz.git", true),
            ("FILE:///srv/tz", true),
            ("ssh://git@example.com/tz.git", true),
            ("git@example.com:acme/tz.git", true),
            ("ftp://example.com/tz.git", false),
            ("https://", false),
            ("../tz", false),
            ("/srv/tz", false),
            ("C:/repos/tz", false),
            ("a/b:c", false),
            ("-oProxyCommand=x:repo", false),
            ("ssh://-oProxyCommand=x/repo", false),
            ("ssh://git@-oProxyCommand=x/repo", false),
        ] {
            assert_eq!(is_git_url(url), ok, "{url}");
        }
    }

    // The URL of an HTTP index ends with `/`; other schemes and a missing host are refused.
    #[test]
    fn http_index_urls() {
        for (url, read) in [
            ("https://example.com/puy", Some("https://example.com/puy/")),
            ("HTTP://example.com/", Some("HTTP://example.com/")),
            ("ftp://example.com/", None),
            ("https:///puy", None),
            ("https://", None),
        ] {
            assert_eq!(http_url(url).as_deref(), read, "{url}");
        }
    }

    // The forms of package names (`docs/spec/packages.md` 3.1), each with what it gives.
    #[test]
    fn package_name_forms() {
        let ok = [
            "a",
            "my-app",
            "@acme/json",
            "@big-corp/x509-tools",
            "json5",
            "@a1/b2",
        ];
        for name in ok {
            assert_eq!(check_name(name), Ok(()), "{name}");
        }
        let long = "a".repeat(65);
        let bad = [
            "",
            "My-App",
            "my_app",
            "-app",
            "app-",
            "my--app",
            "json-5",
            "5json",
            "@acme",
            "@acme/",
            "@/json",
            "@acme/json/x",
            "acme/json",
            long.as_str(),
        ];
        for name in bad {
            assert_eq!(check_name(name), Err(NameError::Form), "{name}");
        }
        for name in ["puy", "system", "xml", "@puy/json", "@xml/a"] {
            assert_eq!(check_name(name), Err(NameError::Reserved), "{name}");
        }
        assert_eq!(check_name(&"a".repeat(64)), Ok(()));
        assert_eq!(check_name("@acme/puy"), Ok(()));
    }

    // The prefix of the units of a package (`docs/spec/packages.md` 3.2).
    #[test]
    fn unit_prefixes() {
        for (name, prefix) in [
            ("@acme/http-kit", "Acme.HttpKit"),
            ("@acme/json", "Acme.Json"),
            ("@big-corp/x509-tools", "BigCorp.X509Tools"),
            ("my-app", "MyApp"),
        ] {
            assert_eq!(unit_prefix(name), prefix, "{name}");
        }
    }

    // Only full SemVer versions parse: three numeric parts without leading zeros, then an
    // optional prerelease and build information.
    #[test]
    fn version_forms() {
        for (text, ok) in [
            ("1.2.3", true),
            ("0.0.0", true),
            ("1.2.3-beta.1+build.5", true),
            ("1.2.3+build", true),
            ("1.0.0-0.3.7", true),
            ("1.2", false),
            ("1", false),
            ("v1.2.3", false),
            ("01.2.3", false),
            ("1.2.3.4", false),
            ("1.2.3-", false),
            ("1.2.3-01", false),
            ("1.2.3-a..b", false),
            ("1.2.3+", false),
            ("1.2.x", false),
        ] {
            assert_eq!(Version::parse(text).is_some(), ok, "{text}");
        }
    }

    // SemVer precedence: a prerelease comes before its release, numeric identifiers compare as
    // numbers and before the others, and the build information is ignored.
    #[test]
    fn version_order() {
        let order = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.2.0",
            "1.10.0",
            "2.0.0",
        ];
        for pair in order.windows(2) {
            let a = Version::parse(pair[0]).expect("valid");
            let b = Version::parse(pair[1]).expect("valid");
            assert!(a < b, "{} < {}", pair[0], pair[1]);
        }
        let with_build = Version::parse("1.0.0+abc").expect("valid");
        assert_eq!(with_build, Version::parse("1.0.0").expect("valid"));
        assert_eq!(with_build.to_string(), "1.0.0+abc");
    }
}
