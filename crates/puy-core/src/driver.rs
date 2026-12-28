//! Entry point that connects the stages (`driver` in `docs/design/compiler-pipeline.md` 2.1).
//!
//! Lexing → directive processing → parsing → semantic analysis → lowering to IR → code generation. Diagnostics are collected without stopping at each stage.
//!
//! With a package root (`puy.toml`), the units named in `uses` are found under `src/`, read in
//! depth-first order and analyzed dependencies first (`docs/spec/units.md`,
//! `docs/design/compiler-pipeline.md` 3.8).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::coverage::CoverageMap;
use crate::diagnostics::{Code, Diagnostic, DiagnosticSink, Fix, Severity, Stage, TextEdit, codes};
use crate::directives::{self, BuildConfig, DirectiveOutput, WarnState};
use crate::lexer;
use crate::parser::{self, ParseInput};
use crate::sema::{self, hir};
use crate::source::{
    FileId, MAX_SOURCE_SIZE, Piece, SourceFile, SourceMap, SourceProvider, Span, TOO_LARGE_MESSAGE,
    TextRange, TextSize,
};
use crate::syntax::ast::{self, AstNode};
use crate::syntax::{SyntaxKind, SyntaxNode};

/// Compilation options.
#[derive(Debug, Clone, Default)]
pub struct CompileOptions {
    pub build: BuildConfig,
    /// Diagnostics created by the CLI (E2507, F0002). Rendered in the same order as the other diagnostics.
    pub extra_diagnostics: Vec<Diagnostic>,
    /// Name of the script's program (derived from the file name; `Script` if `None`).
    pub script_name: Option<String>,
    /// Additional files referenced by `extra_diagnostics` (`puy.toml` etc.). Numbered in order starting at `FileId(1)`.
    pub extra_files: Vec<(String, Vec<u8>)>,
    /// The package root, if `puy.toml` was found (`docs/spec/units.md` 2.1).
    pub package: Option<PackageRoot>,
    /// Compiling to run the file (`puy run`): a unit is E0408.
    pub run: bool,
    /// The extensions of the runtime (`docs/spec/extensions.md` 1): their units are found after
    /// the package's and the standard library's.
    pub extensions: crate::ext::ExtensionSet,
    /// The runtime settings and the build information to put in the module (section 8 of
    /// `.puyc`; `docs/spec/build.md` 1.4). `None` writes no such section.
    pub build_info: Option<crate::bytecode::BuildSection>,
    /// The embedded files to put in the module (section 7 of `.puyc`; `docs/spec/build.md`
    /// 5.4). `None` writes no such section.
    pub resources: Option<std::sync::Arc<crate::bytecode::resources::ResourceSection>>,
    /// Compile for showing the arguments and local variables of the frames in the report of an
    /// uncaught exception (`docs/spec/exceptions.md` 7.3; [`crate::vm::IsolateConfig`] turns it
    /// on when the program runs). The code is slower and larger. Not in a release build.
    pub variable_dump: bool,
    /// Compile for the coverage of the lines of the package's own units (`docs/spec/test.md` 16):
    /// their routines all go in the module, neither inlined nor optimized, and
    /// [`CompileOutput::coverage`] tells where their lines are.
    pub coverage: bool,
}

/// Where the package root is, as seen from the file passed to `puy`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageRoot {
    /// Number of directories to go up from the directory of the passed file (the working
    /// directory for `puy -e` / `puy run -`) to reach the root.
    pub levels: u32,
    /// The passed file relative to the root, with `/` between the parts (`None` for `-e` / stdin).
    pub file: Option<String>,
    /// The prefix the names of the units under `src/` start with (E2509;
    /// `docs/spec/packages.md` 3.2). `None` for a package without a namespace or whose
    /// `puy.toml` has errors.
    pub unit_prefix: Option<UnitPrefix>,
    /// The packages the package depends on, directly or not (`docs/spec/packages.md` 3.7), in
    /// the order the CLI resolved them.
    pub packages: Vec<DependencyPackage>,
    /// The packages of [`PackageRoot::packages`] the package depends on directly: only their
    /// units can be used.
    pub dependencies: Vec<usize>,
    /// The root of the dependencies of a script (its inline metadata; `docs/spec/packages.md`
    /// 1.5): the directory of the script, which has no units of its own (`src/` and `tests/`
    /// are not read) and does not limit `{$I}`. Only [`PackageRoot::packages`] and
    /// [`PackageRoot::dependencies`] are used.
    pub script: bool,
}

/// A package the compiled package depends on (`docs/spec/packages.md` 3.7, 6.4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DependencyPackage {
    /// Its name and the prefix of its units (E2509 applies to the units read).
    pub prefix: UnitPrefix,
    /// The path of its root through the [`SourceProvider`], ending with `/`: the units are under
    /// `<root>src/`, and diagnostics show their files with this path.
    pub root: String,
    /// The path of its root in the unit section of the module (`@acme/json@1.2.0/`).
    pub module_root: String,
    /// The packages of [`PackageRoot::packages`] it depends on directly.
    pub dependencies: Vec<usize>,
    /// The warnings of its files (`[warnings]`; `docs/spec/packages.md` 2.1).
    pub warnings: Vec<(Code, WarnState)>,
    /// Its warnings are reported; otherwise they are dropped (`docs/spec/packages.md` 6.5).
    pub show_warnings: bool,
    /// Its files can be rewritten by `puy fix` (a path dependency): they are among
    /// [`CompileOutput::files`].
    pub editable: bool,
}

/// The prefix of the units of a package (`docs/spec/packages.md` 3.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitPrefix {
    /// The package name (`@acme/http-kit`).
    pub package: String,
    /// Its prefix (`Acme.HttpKit`).
    pub prefix: String,
}

impl UnitPrefix {
    /// Whether the unit `name` is the prefix or starts with it and `.` (case-insensitive).
    pub fn covers(&self, name: &str) -> bool {
        let (name, prefix) = (name.to_ascii_lowercase(), self.prefix.to_ascii_lowercase());
        name == prefix
            || name
                .strip_prefix(&prefix)
                .is_some_and(|rest| rest.starts_with('.'))
    }

    /// Whether the test unit `name` is the test paired with the root unit: the prefix followed by
    /// `_test` (case-insensitive; `Acme.Kit_test`). Not E2509 (`docs/spec/packages.md` 3.2).
    pub fn is_root_test(&self, name: &str) -> bool {
        name.len() == self.prefix.len() + "_test".len()
            && name.is_char_boundary(self.prefix.len())
            && name[..self.prefix.len()].eq_ignore_ascii_case(&self.prefix)
            && name[self.prefix.len()..].eq_ignore_ascii_case("_test")
    }
}

/// Result of a compilation.
pub struct CompileOutput {
    /// Bytes of the module (`.puyc`). `None` if there are errors or the file is a unit.
    pub module: Option<Vec<u8>>,
    /// Diagnostics sorted in ascending order of position.
    pub diagnostics: Vec<Diagnostic>,
    /// Files that entered the compilation unit (used to render diagnostics).
    pub sources: SourceMap,
    /// For dumping stages (`--dump`).
    pub stages: Stages,
    /// The passed file is a unit (no module is built, unless it is a test unit).
    pub is_unit: bool,
    /// The passed file is a test unit (`docs/spec/units.md` 2.4): its module has an empty
    /// `<main>` and the test table (`docs/spec/attributes.md` 5.2).
    pub is_test: bool,
    /// The source files checked, in file order (`docs/spec/units.md` 8.1): the passed file, then
    /// the units (not the included files, nor the units of the standard library, which
    /// `puy fix` does not rewrite).
    pub files: Vec<FileId>,
    /// With [`CompileOptions::coverage`], where the lines of the measured units are in the
    /// module.
    pub coverage: Option<CoverageMap>,
}

/// Per-stage results (for dumps).
#[derive(Default)]
pub struct Stages {
    pub tokens: Option<Vec<lexer::Token>>,
    pub cst: Option<SyntaxNode>,
    pub hir: Option<hir::Program>,
    /// Built only when there are no errors up to semantic analysis.
    pub ir: Option<crate::ir::Module>,
    pub module: Option<crate::bytecode::Module>,
}

/// The part of `Puy.Serialization` declaring `SerialRttiUseJson<T>` and the part of `Puy.Json`
/// declaring `TJsonDom`, as (unit, a name the part declares): when a program reads the first and
/// has `Puy.Json`, it reads the second, whose `UseInRtti` or `ReadInRtti` the bodies of the
/// instantiations of the first's routines call (`sema/serial.rs`). No name written leads there, as
/// `Puy.Serialization` does not use `Puy.Json` (`docs/spec/collections.md` 1.2).
const SERIAL_HOOKS_PART: ((&str, &str), (&str, &str)) = (
    ("Puy.Serialization", "SerialRttiUseJson"),
    ("Puy.Json", "TJsonDom"),
);

/// One file after lexing, directives and parsing.
pub(crate) struct Front {
    file: FileId,
    pub(crate) dir: DirectiveOutput,
    pub(crate) root: SyntaxNode,
    invalid_utf8: bool,
    /// The positions of the binary operators, in ascending order (`ir::lower::UnitSource`).
    operators: Vec<TextSize>,
}

pub(crate) fn front(
    file: FileId,
    sources: &mut SourceMap,
    provider: &mut dyn SourceProvider,
    build: &BuildConfig,
    sink: &mut DiagnosticSink,
) -> Front {
    let lexed = lexer::lex(file, sources.get(file), sink, false);
    let invalid_utf8 = lexed.is_invalid_utf8();
    // Directive processing (skipped for files stopped by E0001)
    let dir: DirectiveOutput = if invalid_utf8 {
        DirectiveOutput {
            tokens: lexed.tokens.clone(),
            switches: directives::SwitchTable::new(directives::Switches::initial(build)),
            placements: Vec::new(),
            blocks: Vec::new(),
            unicode_guard_ranges: Vec::new(),
            suppress_after: None,
            include_positions: Vec::new(),
        }
    } else {
        let mut cx = directives::ProcessContext {
            config: build,
            provider,
            sources,
            sink,
            include_positions: Vec::new(),
        };
        directives::process(file, lexed.tokens, &mut cx)
    };
    let bytes = sources.get(file).bytes.clone();
    let parsed = parser::parse(
        &ParseInput {
            file,
            bytes: &bytes,
            tokens: &dir.tokens,
            directives: &dir,
            invalid_utf8,
        },
        sink,
    );
    let operators = dir
        .tokens
        .iter()
        .filter(|t| parser::binary_prec(t.kind).is_some())
        .map(|t| t.range.start())
        .collect();
    Front {
        file,
        dir,
        root: parsed.root,
        invalid_utf8,
        operators,
    }
}

/// The unit name of a file under `src/` (`docs/spec/units.md` 2.2): the folders joined with `.`
/// and the file name without `.pas`. `None` for a file that is not a unit: not `.pas`, a part
/// that is not an identifier, or a test (`*_test.pas`).
pub fn unit_name_of(rel: &str) -> Option<String> {
    let stem = rel.strip_suffix(".pas")?;
    if without_test_suffix(stem).is_some() {
        return None;
    }
    let parts: Vec<&str> = stem.split(['/', '.']).collect();
    parts
        .iter()
        .all(|p| is_identifier(p))
        .then(|| parts.join("."))
}

/// For a test unit under `src/` (`docs/spec/units.md` 2.4), its unit name and the name of the
/// unit it is paired with: `MyApp/Calc_test.pas` is `MyApp.Calc_test`, paired with `MyApp.Calc`.
/// `None` for a file that is not a test (or whose name is not a unit name).
pub fn test_unit_name_of(rel: &str) -> Option<(String, String)> {
    let stem = rel.strip_suffix(".pas")?;
    let paired = without_test_suffix(stem)?;
    // The last part of the paired name is an identifier, and so is it with `_test` added
    let pair = unit_name_of(&format!("{paired}.pas"))?;
    Some((format!("{pair}{}", &stem[paired.len()..]), pair))
}

/// Whether the source is a unit rather than a program or a script: its first token is `unit`.
pub fn is_unit_source(bytes: &[u8]) -> bool {
    let mut sources = SourceMap::new();
    let file = sources.add(SourceFile::new("", bytes.to_vec()));
    let lexed = lexer::lex(file, sources.get(file), &mut DiagnosticSink::new(), false);
    let first = lexed.tokens.iter().find(|t| !t.kind.is_trivia());
    first.is_some_and(|t| t.kind == SyntaxKind::UNIT_KW)
}

/// Whether the file at `path` is named as a test (`*_test.pas`, case-insensitive;
/// `docs/spec/units.md` 2.4).
pub fn is_test_file(path: &str) -> bool {
    path.rsplit(['/', '\\'])
        .next()
        .and_then(|f| f.strip_suffix(".pas"))
        .and_then(without_test_suffix)
        .is_some()
}

/// For a test file at `path` (`dir/foo_test.pas`), the name of the program next to it and its
/// path (`foo`, `dir/foo.pas`; `docs/spec/units.md` 2.6): the file name without `_test`, which
/// is an identifier. `None` for a file that is not a test or whose name is not an identifier.
pub fn adjacent_program(path: &str) -> Option<(String, String)> {
    let at = path.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let stem = path[at..].strip_suffix(".pas")?;
    let name = without_test_suffix(stem)?;
    is_identifier(name).then(|| (name.to_string(), format!("{}{name}.pas", &path[..at])))
}

/// The file name (without `.pas`) of a test without its `_test` (case-insensitive;
/// `docs/spec/units.md` 2.2, 2.4); `None` when it does not end with `_test`.
fn without_test_suffix(stem: &str) -> Option<&str> {
    const SUFFIX: &str = "_test";
    let at = stem.len().checked_sub(SUFFIX.len())?;
    let suffix = stem.get(at..)?;
    suffix.eq_ignore_ascii_case(SUFFIX).then(|| &stem[..at])
}

/// The program name of a script at `path` (`docs/spec/semantics.md` 1.1): the file name without
/// its extension, when that is an identifier (`None` otherwise; the name is then `Script`). The
/// file name follows the last `/`, `\\` or `:` (a drive of Windows, `C:hello.pas`) on every OS.
pub fn script_name_of(path: &str) -> Option<String> {
    let name = &path[path.rfind(['/', '\\', ':']).map_or(0, |i| i + 1)..];
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    };
    is_identifier(stem).then(|| stem.to_string())
}

fn is_identifier(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && SyntaxKind::reserved_word(&s.to_ascii_lowercase()).is_none()
}

/// The path that reaches the package root from the passed file (`docs/spec/units.md` 8.2): the
/// directory part of `path` with `levels` trailing parts dropped, then `../` for the levels left.
/// Empty, or ending with `/`.
pub fn root_prefix(path: &str, levels: u32) -> String {
    let dir = match path.rfind(['/', '\\']) {
        Some(i) => &path[..i],
        None => "",
    };
    let mut parts: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split(['/', '\\']).collect()
    };
    let mut up = 0u32;
    for _ in 0..levels {
        match parts.last() {
            Some(p) if !matches!(*p, ".." | "." | "") => {
                parts.pop();
            }
            _ => up += 1,
        }
    }
    let mut out = String::new();
    for p in &parts {
        out.push_str(p);
        out.push('/');
    }
    for _ in 0..up {
        out.push_str("../");
    }
    out
}

pub use crate::source::normalize_path;

/// State of a unit found under `src/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Visit {
    NotRead,
    Visiting,
    Done,
}

struct UnitEntry {
    /// The name from the path (`MyApp.Models.User`).
    name: String,
    /// The path from the root (`src/MyApp/Models.User.pas`).
    rel: String,
    /// The files mapping to the name, from the root (more than one is E2506).
    files: Vec<String>,
    front: Option<Front>,
    visit: Visit,
    /// Its names are the error type (`docs/spec/units.md` 3.4).
    broken: bool,
    /// Index into `ModuleState::units` once analyzed.
    iface: Option<usize>,
    /// A unit of the standard library (`docs/spec/collections.md` 1.2); `None` for a unit of the
    /// package, read through the provider.
    stdlib: Option<puy_stdlib::Unit>,
    /// For a unit of the standard library, which of its parts are read (`docs/spec/collections.md`
    /// 1.2).
    parts: Vec<bool>,
    /// The unit of an extension (`docs/spec/extensions.md` 1).
    ext: Option<&'static crate::ext::Extension>,
    /// The runtime marked this extension as internal when registering it.
    internal_extension: bool,
    /// A unit under `tests/` (`docs/spec/units.md` 2.5): only the units under `tests/` see it.
    in_tests: bool,
    /// The unit of a dependency package (index into [`Units::packages`]).
    package: Option<usize>,
    /// The program next to a test, read as a unit (`docs/spec/units.md` 2.6), with its path in
    /// the unit section of the module; `rel` is then its display path.
    program: Option<String>,
}

impl UnitEntry {
    /// The file of a visited unit.
    fn file(&self) -> FileId {
        self.front.as_ref().expect("a visited unit was parsed").file
    }
}

/// What an item of `uses` was found to be.
#[derive(Debug, Clone, Copy)]
enum Found {
    /// A unit of the table (its names are the error type if it is broken).
    Unit(usize),
    Broken,
}

struct Units<'p> {
    provider: &'p mut dyn SourceProvider,
    /// Units read as units of the standard library before the table of `puy-stdlib` (only the
    /// tests pass any; [`compile_with_stdlib`]).
    extra_stdlib: &'p [puy_stdlib::Unit],
    extensions: &'p crate::ext::ExtensionSet,
    build: BuildConfig,
    /// `build` without `[warnings]`, for the units of the standard library and of the extensions.
    library_build: BuildConfig,
    /// The prefix that reaches the root from the passed file (`None` without a root).
    prefix: Option<String>,
    /// The root is a script's ([`PackageRoot::script`]): the diagnostics name its inline
    /// metadata in place of `puy.toml`.
    script: bool,
    /// The prefix the units under `src/` are named with (E2509).
    unit_prefix: Option<UnitPrefix>,
    entries: Vec<UnitEntry>,
    /// The units of the package under `src/` by lowercase name.
    by_name: HashMap<String, usize>,
    /// The helper units of the package under `tests/` by lowercase name (`docs/spec/units.md`
    /// 2.5).
    tests_by_name: HashMap<String, usize>,
    /// The files under `tests/`, which see the helper units there.
    tests_files: HashSet<FileId>,
    /// The program next to each test unit outside `src/` and `tests/` (`docs/spec/units.md` 2.6),
    /// seen only from that test unit.
    adjacent: HashMap<FileId, usize>,
    /// The units of the standard library named so far, by lowercase name.
    stdlib_by_name: HashMap<String, usize>,
    /// What each item of `uses` names, per file.
    found: HashMap<FileId, Vec<(TextRange, Found)>>,
    /// The symbolic links under `src/` and `tests/`, as shown (W0036).
    links: Vec<String>,
    /// The packages the package depends on (`docs/spec/packages.md` 3.7).
    packages: Vec<DependencyPackage>,
    /// The packages the package depends on directly.
    root_dependencies: Vec<usize>,
    /// The units of each dependency package under its `src/`, by lowercase name.
    package_units: Vec<HashMap<String, usize>>,
    /// The files of the units of the dependency packages, with their package.
    file_package: HashMap<FileId, usize>,
    /// The options each dependency package's files are read with.
    package_builds: Vec<BuildConfig>,
    /// Units being read (for cycles), innermost last.
    stack: Vec<usize>,
    /// Units to analyze, in the postorder of the initial reads.
    loaded: Vec<usize>,
    /// Source files in file order.
    files: Vec<FileId>,
    /// The files of the units of the standard library.
    stdlib_files: Vec<FileId>,
    /// Units that cannot be used, with the E2500 to report at their first item in file order
    /// (`docs/spec/units.md` 3.4, 8.1): a file that cannot be read or is not a unit.
    unusable: HashMap<usize, (String, Vec<String>)>,
    /// The parts of the units of the standard library are chosen ([`Units::read_parts`]): a unit
    /// read from then on is read once, with the parts it is given.
    parts_chosen: bool,
    /// The files included by the units of the standard library, by path, added to the sources
    /// once.
    included: HashMap<&'static str, FileId>,
}

impl Units<'_> {
    /// The files whose lines are measured for coverage (`docs/spec/test.md` 16.1): the package's
    /// own units read, the programs next to tests among them, without those under `tests/`.
    fn measured_files(&self) -> HashSet<FileId> {
        self.entries
            .iter()
            .filter(|e| e.stdlib.is_none() && e.ext.is_none() && e.package.is_none() && !e.in_tests)
            .filter_map(|e| e.front.as_ref())
            .map(|f| f.file)
            .collect()
    }

    fn list(&mut self) {
        // A script's root has no units of its own, only its dependencies'
        let bases: &[&str] = if self.prefix.is_some() {
            &["src", "tests"]
        } else {
            &[]
        };
        let prefix = self.prefix.clone().unwrap_or_default();
        for &base in bases {
            let (files, links) = self
                .provider
                .list_with_links(&format!("{prefix}{base}"))
                .unwrap_or_default();
            let mut files: Vec<String> = files.into_iter().map(|f| f.replace('\\', "/")).collect();
            files.sort();
            for f in files {
                self.list_unit(base, &f);
            }
            let mut links: Vec<String> = links.into_iter().map(|f| f.replace('\\', "/")).collect();
            links.sort();
            for l in links {
                self.links.push(self.display(&format!("{base}/{l}")));
            }
        }
        // The units of the dependency packages (`docs/spec/packages.md` 3.7): their links are
        // not followed, and not reported
        for p in 0..self.packages.len() {
            let root = self.packages[p].root.clone();
            let (files, _) = self
                .provider
                .list_with_links(&format!("{root}src"))
                .unwrap_or_default();
            let mut files: Vec<String> = files.into_iter().map(|f| f.replace('\\', "/")).collect();
            files.sort();
            for f in files {
                self.list_package_unit(p, &f);
            }
        }
    }

    /// Adds the file `f` under the `src/` of the dependency package `p` to the table of its
    /// units, if it is a unit.
    fn list_package_unit(&mut self, p: usize, f: &str) {
        let Some(name) = unit_name_of(f) else {
            return;
        };
        let rel = format!("src/{f}");
        let lower = name.to_ascii_lowercase();
        match self.package_units[p].get(&lower) {
            Some(&i) => self.entries[i]
                .files
                .push(self.packages[p].root.clone() + &rel),
            None => {
                self.package_units[p].insert(lower, self.entries.len());
                self.entries.push(UnitEntry {
                    name,
                    files: vec![self.packages[p].root.clone() + &rel],
                    rel,
                    front: None,
                    visit: Visit::NotRead,
                    broken: false,
                    iface: None,
                    stdlib: None,
                    parts: Vec::new(),
                    ext: None,
                    internal_extension: false,
                    in_tests: false,
                    package: Some(p),
                    program: None,
                });
            }
        }
    }

    /// The unit `lower` among the units of the dependency package `p` that other packages see:
    /// those under its prefix (`docs/spec/packages.md` 3.2).
    fn package_unit(&self, p: usize, lower: &str) -> Option<usize> {
        let idx = *self.package_units[p].get(lower)?;
        self.packages[p]
            .prefix
            .covers(&self.entries[idx].name)
            .then_some(idx)
    }

    /// The path of the unit `idx` in the unit section of the module: from the root of its
    /// package, a dependency's under its module root (`docs/spec/packages.md` 3.5).
    fn module_path(&self, idx: usize) -> String {
        let e = &self.entries[idx];
        if let Some(m) = &e.program {
            return m.clone();
        }
        match e.package {
            Some(p) => format!("{}{}", self.packages[p].module_root, e.rel),
            None => e.rel.clone(),
        }
    }

    /// W0036 for each symbolic link under `src/` and `tests/` (`docs/spec/packages.md` 3.4): it
    /// is not followed, so a unit behind it is not found.
    fn report_links(&self, sink: &mut DiagnosticSink) {
        for l in &self.links {
            sink.push(
                Diagnostic::warning(
                    Code::W(36),
                    format!("`{l}` is a symbolic link, which is not followed"),
                    Stage::Driver,
                )
                .with_note("the units of a package are the files under its `src/` and `tests/`")
                .with_note("move or copy the files into the package"),
            );
        }
    }

    /// Adds the file `f` under the directory `base` (`src` or `tests`) to the table of its
    /// units, if it is a unit (`docs/spec/units.md` 2.2, 2.5).
    fn list_unit(&mut self, base: &str, f: &str) {
        let Some(name) = unit_name_of(f) else {
            return;
        };
        let in_tests = base == "tests";
        let lower = name.to_ascii_lowercase();
        let rel = format!("{base}/{f}");
        let table = if in_tests {
            &mut self.tests_by_name
        } else {
            &mut self.by_name
        };
        match table.get(&lower) {
            Some(&i) => self.entries[i].files.push(rel),
            None => {
                table.insert(lower, self.entries.len());
                self.entries.push(UnitEntry {
                    name,
                    rel: rel.clone(),
                    files: vec![rel],
                    front: None,
                    visit: Visit::NotRead,
                    broken: false,
                    iface: None,
                    stdlib: None,
                    parts: Vec::new(),
                    ext: None,
                    internal_extension: false,
                    in_tests,
                    package: None,
                    program: None,
                });
            }
        }
    }

    /// Registers the program next to the test unit `file` (shown as `path`, `rel` from the
    /// root, `root` its tree): `foo.pas` next to `foo_test.pas`, outside `src/` and `tests/`
    /// (`docs/spec/units.md` 2.6). Nothing when its `uses` does not name it, or when the file
    /// cannot be read.
    fn add_adjacent(&mut self, file: FileId, root: &SyntaxNode, path: &str, rel: Option<&str>) {
        if rel.is_some_and(|r| r.starts_with("src/") || r.starts_with("tests/")) {
            return;
        }
        let Some((program, shown)) = adjacent_program(path) else {
            return;
        };
        if !uses_items(root)
            .iter()
            .any(|i| i.name.eq_ignore_ascii_case(&program))
        {
            return;
        }
        if self.provider.read(&shown).is_err() {
            return;
        }
        let module = rel
            .and_then(adjacent_program)
            .map_or_else(|| shown.clone(), |(_, r)| r);
        self.adjacent.insert(file, self.entries.len());
        self.entries.push(UnitEntry {
            name: program,
            rel: shown.clone(),
            files: vec![shown],
            front: None,
            visit: Visit::NotRead,
            broken: false,
            iface: None,
            stdlib: None,
            parts: Vec::new(),
            ext: None,
            internal_extension: false,
            in_tests: false,
            package: None,
            program: Some(module),
        });
    }

    /// The display path of a file under the root (`docs/spec/units.md` 8.2).
    fn display(&self, rel: &str) -> String {
        format!("{}{rel}", self.prefix.as_deref().unwrap_or(""))
    }

    /// The display path of the unit `idx`: a unit of the standard library is shown as
    /// `<stdlib>/Name.pas` (`docs/spec/collections.md` 1.2).
    fn unit_path(&self, idx: usize) -> String {
        let e = &self.entries[idx];
        if e.stdlib.is_some() || e.ext.is_some() || e.program.is_some() {
            return e.rel.clone();
        }
        if let Some(p) = e.package {
            return format!("{}{}", self.packages[p].root, e.rel);
        }
        self.display(&e.rel)
    }

    /// The unit of the standard library named `lower`, added to the table the first time it is
    /// named. Found after the units of the package (`docs/spec/collections.md` 1.2).
    fn stdlib_unit(&mut self, lower: &str) -> Option<usize> {
        if let Some(&i) = self.stdlib_by_name.get(lower) {
            return Some(i);
        }
        let unit = self
            .extra_stdlib
            .iter()
            .find(|u| u.name.eq_ignore_ascii_case(lower))
            .or_else(|| puy_stdlib::find(lower));
        let Some(unit) = unit else {
            return self.ext_unit(lower);
        };
        let rel = stdlib_path(unit.files[0].path);
        let idx = self.entries.len();
        self.entries.push(UnitEntry {
            name: unit.name.to_string(),
            rel: rel.clone(),
            files: vec![rel],
            front: None,
            visit: Visit::NotRead,
            broken: false,
            iface: None,
            stdlib: Some(*unit),
            parts: vec![false; unit.parts.len()],
            ext: None,
            internal_extension: false,
            in_tests: false,
            package: None,
            program: None,
        });
        self.stdlib_by_name.insert(lower.to_string(), idx);
        Some(idx)
    }

    /// The unit of an extension named `lower`, after the standard library's
    /// (`docs/spec/extensions.md` 1), added to the table the first time it is named.
    fn ext_unit(&mut self, lower: &str) -> Option<usize> {
        let ext = self.extensions.find(lower)?;
        let rel = ext_path(ext.unit);
        let idx = self.entries.len();
        self.entries.push(UnitEntry {
            name: ext.unit.to_string(),
            rel: rel.clone(),
            files: vec![rel],
            front: None,
            visit: Visit::NotRead,
            broken: false,
            iface: None,
            stdlib: None,
            parts: Vec::new(),
            ext: Some(ext),
            internal_extension: self.extensions.is_internal(lower),
            in_tests: false,
            package: None,
            program: None,
        });
        self.stdlib_by_name.insert(lower.to_string(), idx);
        Some(idx)
    }

    /// Reads the units named in the `uses` of a file, depth first (`docs/spec/units.md` 8.1).
    fn visit(
        &mut self,
        file: FileId,
        root: &SyntaxNode,
        sources: &mut SourceMap,
        sink: &mut DiagnosticSink,
    ) {
        let mut found: Vec<(TextRange, Found)> = Vec::new();
        let from_tests = self.tests_files.contains(&file);
        for item in uses_items(root) {
            let lower = item.name.to_ascii_lowercase();
            // `System` is always used; `SysUtils` is E2501 in the analysis
            if matches!(lower.as_str(), "system" | "sysutils") {
                continue;
            }
            // The package first, then the standard library (`docs/spec/collections.md` 1.2); the
            // helper units under `tests/` only from the units there (`docs/spec/units.md` 2.5)
            let in_package = self.file_package.get(&file).copied();
            let (src, tests) = match (self.prefix.as_ref(), in_package) {
                (_, Some(p)) => (self.package_units[p].get(&lower).copied(), None),
                (Some(_), None) => (
                    self.by_name.get(&lower).copied(),
                    from_tests
                        .then(|| self.tests_by_name.get(&lower).copied())
                        .flatten(),
                ),
                (None, None) => (None, None),
            };
            // Then the packages it depends on directly (`docs/spec/packages.md` 3.7)
            let src = src.or_else(|| {
                let deps = match in_package {
                    Some(p) => &self.packages[p].dependencies,
                    None => &self.root_dependencies,
                };
                deps.iter().find_map(|&d| self.package_unit(d, &lower))
            });
            // The program next to a test unit (`docs/spec/units.md` 2.6)
            let adjacent = self
                .adjacent
                .get(&file)
                .copied()
                .filter(|&i| self.entries[i].name.eq_ignore_ascii_case(&lower));
            let span = Span::new(file, item.range);
            let files: Vec<&String> = adjacent
                .iter()
                .chain(src.iter())
                .chain(tests.iter())
                .flat_map(|&i| &self.entries[i].files)
                .collect();
            if files.len() > 1 {
                let mut d = Diagnostic::error(
                    Code::E(2506),
                    format!("two files map to the unit name `{}`", item.name),
                    Stage::Driver,
                )
                .with_primary(span, "");
                for f in files {
                    d = d.with_note(format!("`{f}`"));
                }
                sink.push(d);
                found.push((item.range, Found::Broken));
                continue;
            }
            let Some(idx) = adjacent
                .or(tests)
                .or(src)
                .or_else(|| self.stdlib_unit(&lower))
            else {
                if let Some(p) =
                    (0..self.packages.len()).find(|&p| self.package_unit(p, &lower).is_some())
                {
                    let script = self.script && in_package.is_none();
                    self.not_a_dependency(&item, span, p, script, sink);
                    found.push((item.range, Found::Broken));
                }
                continue;
            };
            self.check_spelling(&item, span, idx, sink);
            match self.entries[idx].visit {
                Visit::Visiting => {
                    self.cycle(idx, span, sink);
                    found.push((item.range, Found::Broken));
                    continue;
                }
                Visit::Done => {}
                Visit::NotRead => self.read(idx, sources, sink),
            }
            if let Some(in_path) = &item.in_path
                && self.entries[idx].stdlib.is_none()
                && self.entries[idx].ext.is_none()
            {
                self.check_in_path(file, idx, in_path, sources, sink);
            }
            found.push((item.range, Found::Unit(idx)));
        }
        // Resolution and diagnostics at uses items still refer to their source positions.
        found.sort_by_key(|(range, _)| range.start());
        self.found.insert(file, found);
    }

    /// E2511: the item of `uses` is spelled with other cases than the name of the unit found,
    /// which is that of its file (or the declared name of a unit of the standard library or of an
    /// extension; `docs/spec/units.md` 2.2).
    fn check_spelling(&self, item: &UsesItem, span: Span, idx: usize, sink: &mut DiagnosticSink) {
        let e = &self.entries[idx];
        if item.name == e.name {
            return;
        }
        // Outside the standard library an internal unit is E2508, whatever the spelling
        let internal =
            (e.stdlib.is_some() || e.internal_extension) && puy_stdlib::is_internal_name(&e.name);
        if internal && !self.stdlib_files.contains(&span.file) {
            return;
        }
        let mut d = Diagnostic::error(
            Code::E(2511),
            format!(
                "unit name `{}` differs in case from the unit `{}`",
                item.name, e.name
            ),
            Stage::Driver,
        )
        .with_primary(span, "")
        .with_fix(Fix::safe(
            format!("replace with `{}`", e.name),
            vec![TextEdit::replace(span.file, span.range, e.name.clone())],
        ));
        d = if e.stdlib.is_some() || e.ext.is_some() {
            d.with_note("write the name of a unit of the standard library as it is declared")
        } else {
            d.with_note(format!(
                "write the name of a unit as its file is named: `{}`",
                self.unit_path(idx)
            ))
        };
        sink.push(d);
    }

    /// E2500: the item names a unit of a package that the using package does not depend on
    /// directly (`docs/spec/packages.md` 3.7). `script`: the item is in a script with inline
    /// metadata.
    fn not_a_dependency(
        &self,
        item: &UsesItem,
        span: Span,
        p: usize,
        script: bool,
        sink: &mut DiagnosticSink,
    ) {
        let package = &self.packages[p].prefix.package;
        let (user, place) = if script {
            ("script", "the inline metadata")
        } else {
            ("package", "`puy.toml`")
        };
        sink.push(
            Diagnostic::error(
                Code::E(2500),
                format!("unit `{}` not found", item.name),
                Stage::Driver,
            )
            .with_primary(span, "")
            .with_note(format!(
                "unit `{}` is in the package `{package}`, which is not a direct dependency of this {user}",
                item.name
            ))
            .with_note(if script {
                format!("add `{package}` to `[dependencies]` in {place}")
            } else {
                format!("add `{package}` to `[dependencies]` in {place} (`puy add {package}`)")
            }),
        );
    }

    /// E2505: the item closes a cycle (`docs/spec/units.md` 3.3).
    fn cycle(&self, idx: usize, span: Span, sink: &mut DiagnosticSink) {
        let at = self
            .stack
            .iter()
            .position(|&i| i == idx)
            .expect("a unit being visited is on the stack");
        let mut path: Vec<&str> = self.stack[at..]
            .iter()
            .map(|&i| self.entries[i].name.as_str())
            .collect();
        path.push(&self.entries[idx].name);
        let first = path[0];
        let second = path[1];
        let route: Vec<String> = path.iter().map(|n| format!("`{n}`")).collect();
        let d = Diagnostic::error(
            Code::E(2505),
            format!("units `{first}` and `{second}` depend on each other"),
            Stage::Driver,
        )
        .with_primary(span, "")
        .with_note(route.join(" -> "))
        .with_note("move the shared declarations to a separate unit");
        sink.push(d);
    }

    /// Reads, parses and visits a unit first named at `at`.
    fn read(&mut self, idx: usize, sources: &mut SourceMap, sink: &mut DiagnosticSink) {
        let path = self.unit_path(idx);
        let name = self.entries[idx].name.clone();
        let stdlib = self.entries[idx].stdlib;
        let ext = self.entries[idx].ext;
        let bytes = match (stdlib, ext) {
            (Some(unit), _) => Ok(self.stdlib_source(idx, &unit)),
            (None, Some(ext)) => Ok(ext.source.as_bytes().to_vec()),
            (None, None) => match self.provider.read(&path) {
                Ok(b) if b.len() as u64 > MAX_SOURCE_SIZE => Err(TOO_LARGE_MESSAGE.to_string()),
                Ok(b) => Ok(b),
                Err(e) => Err(e.fixed_text().to_string()),
            },
        };
        let bytes = match bytes {
            Ok(b) => b,
            Err(why) => {
                self.unusable.insert(
                    idx,
                    (format!("cannot read unit `{name}`: {why}"), Vec::new()),
                );
                self.entries[idx].visit = Visit::Done;
                self.entries[idx].broken = true;
                return;
            }
        };
        let file = sources.add(SourceFile::new(path.clone(), bytes));
        self.files.push(file);
        if let Some(p) = self.entries[idx].package {
            self.file_package.insert(file, p);
        }
        if let Some(unit) = &stdlib {
            self.stdlib_files.push(file);
            self.join_included(file, idx, unit, sources);
        }
        if ext.is_some() {
            self.stdlib_files.push(file);
        }
        // Before its parts are chosen, a unit of the standard library that has parts is parsed
        // without them, for its `uses` and its identifiers only: it is parsed again with them
        // ([`Units::read_parts`]), and only the diagnostics of that parse are kept
        let provisional = stdlib.is_some_and(|u| !u.parts.is_empty()) && !self.parts_chosen;
        let package = self.entries[idx].package;
        let build = if stdlib.is_some() || ext.is_some() {
            &self.library_build
        } else if let Some(p) = package {
            &self.package_builds[p]
        } else {
            &self.build
        };
        // The source of an extension is whole: it includes no file of the computer it is compiled on
        // (`docs/spec/build.md` 6.9)
        let mut none = crate::source::MemorySourceProvider::new();
        let mut fr = if ext.is_some() {
            front(file, sources, &mut none, build, sink)
        } else if provisional {
            front(
                file,
                sources,
                self.provider,
                build,
                &mut DiagnosticSink::new(),
            )
        } else {
            front(file, sources, self.provider, build, sink)
        };
        // Only the main file's tokens are kept (for the token dump); the parse is done with them
        fr.dir.tokens = Vec::new();
        // The files a dependency's unit includes are its package's
        if let Some(p) = package {
            for (inc, _) in &fr.dir.include_positions {
                self.file_package.insert(*inc, p);
            }
        }
        if fr.invalid_utf8 {
            // E0001 in the file; no E2500 on the item
            self.entries[idx].visit = Visit::Done;
            self.entries[idx].broken = true;
            self.entries[idx].front = Some(fr);
            return;
        }
        // The program next to a test is read as a unit without a heading to check
        // (`docs/spec/units.md` 2.6)
        if self.entries[idx].program.is_some() {
            if !fr
                .root
                .children()
                .any(|n| matches!(n.kind(), SyntaxKind::PROGRAM | SyntaxKind::SCRIPT))
            {
                self.unusable.insert(
                    idx,
                    (
                        format!("`{name}` is not a program"),
                        vec![
                            format!("a test outside `src/` and `tests/` uses the program or script next to it: `{path}`"),
                            "put a unit under `src/` and test it there".to_string(),
                        ],
                    ),
                );
                self.entries[idx].visit = Visit::Done;
                self.entries[idx].broken = true;
                self.entries[idx].front = Some(fr);
                return;
            }
            let root = fr.root.clone();
            self.entries[idx].front = Some(fr);
            self.entries[idx].visit = Visit::Visiting;
            self.stack.push(idx);
            self.visit(file, &root, sources, sink);
            self.stack.pop();
            self.entries[idx].visit = Visit::Done;
            self.loaded.push(idx);
            return;
        }
        let Some(unit) = fr.root.children().find(|n| n.kind() == SyntaxKind::UNIT) else {
            self.unusable
                .insert(idx, (format!("`{name}` is not a unit"), Vec::new()));
            self.entries[idx].visit = Visit::Done;
            self.entries[idx].broken = true;
            self.entries[idx].front = Some(fr);
            return;
        };
        let builtin = stdlib.is_some() || ext.is_some();
        let base = if self.entries[idx].in_tests {
            self.tests_files.insert(file);
            "tests"
        } else {
            "src"
        };
        check_unit_name(file, &unit, &name, base, builtin, false, sources, sink);
        let unit_prefix = match self.entries[idx].package {
            Some(p) => Some(&self.packages[p].prefix),
            None => self.unit_prefix.as_ref(),
        };
        check_prefix(file, &unit, &name, base, builtin, false, unit_prefix, sink);
        let root = fr.root.clone();
        self.entries[idx].front = Some(fr);
        self.entries[idx].visit = Visit::Visiting;
        self.stack.push(idx);
        self.visit(file, &root, sources, sink);
        self.stack.pop();
        self.entries[idx].visit = Visit::Done;
        self.loaded.push(idx);
    }

    /// The source of the unit of the standard library `idx` with the parts it reads.
    fn stdlib_source(&self, idx: usize, unit: &puy_stdlib::Unit) -> Vec<u8> {
        let parts = &self.entries[idx].parts;
        unit.source_with(|k| parts[k as usize])
            .into_owned()
            .into_bytes()
    }

    /// For a unit of the standard library kept in several files, adds the files it reads to the
    /// table (once) and records the pieces of `file` (its joined source) they make up, so that
    /// diagnostics and the line tables show the files and their own lines
    /// (`docs/spec/collections.md` 1.2).
    fn join_included(
        &mut self,
        file: FileId,
        idx: usize,
        unit: &puy_stdlib::Unit,
        sources: &mut SourceMap,
    ) {
        if unit.pieces.is_empty() {
            return;
        }
        let parts = &self.entries[idx].parts;
        let mut at = 0u32;
        let mut pieces: Vec<Piece> = Vec::new();
        for p in unit.pieces_with(|k| parts[k as usize]) {
            let f = unit.files[p.file as usize];
            let id = *self.included.entry(f.path).or_insert_with(|| {
                sources.add(SourceFile::new(
                    stdlib_path(f.path),
                    f.text().as_bytes().to_vec(),
                ))
            });
            let start = at;
            at += p.end - p.start;
            pieces.push(Piece {
                start: start.into(),
                end: at.into(),
                file: id,
                offset: p.start.into(),
            });
        }
        sources.join(file, pieces);
    }

    /// Chooses the parts of the units of the standard library read so far (except `System`,
    /// whose parts the analysis asks for) and reads those units again with them
    /// (`docs/spec/collections.md` 1.2): a part is read when a file of the package, the unit
    /// itself, a unit of the standard library or of an extension that uses the unit, or a part
    /// read of one of those writes a name the part declares ([`puy_stdlib::Part`]). Called once
    /// every file of the package was read.
    fn read_parts(
        &mut self,
        roots: &[&SyntaxNode],
        all: bool,
        sources: &mut SourceMap,
        sink: &mut DiagnosticSink,
    ) {
        self.parts_chosen = true;
        let lexical: Vec<usize> = (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                e.front.is_some()
                    && e.stdlib.is_some_and(|u| {
                        !u.parts.is_empty() && !u.name.eq_ignore_ascii_case("System")
                    })
            })
            .collect();
        if lexical.is_empty() {
            return;
        }
        // The names a part may be used by: those written in the files of the package, in the
        // unit itself, and in the units of the standard library and of extensions that use it
        // (their names coinciding with a part's elsewhere would read it for nothing)
        let mut user: HashSet<String> = HashSet::new();
        for root in roots {
            add_identifiers(root, &mut user);
        }
        for e in &self.entries {
            if let Some(fr) = &e.front
                && e.stdlib.is_none()
                && e.ext.is_none()
            {
                add_identifiers(&fr.root, &mut user);
            }
        }
        let mut written: Vec<HashSet<String>> = Vec::new();
        for &idx in &lexical {
            let mut set = user.clone();
            for (j, e) in self.entries.iter().enumerate() {
                if let Some(fr) = &e.front
                    && (e.stdlib.is_some() || e.ext.is_some())
                    && (j == idx || self.unit_uses(j, idx))
                {
                    add_identifiers(&fr.root, &mut set);
                }
            }
            written.push(set);
        }
        // The part of a unit declaring `name`, as (the index in `lexical`, the part's index)
        let part_named = |units: &Self, unit: &str, name: &str| {
            lexical.iter().enumerate().find_map(|(n, &idx)| {
                let u = units.entries[idx].stdlib?;
                if !u.name.eq_ignore_ascii_case(unit) {
                    return None;
                }
                // The unit is there but no part declares the name: the standard library changed
                let k = u
                    .parts
                    .iter()
                    .position(|p| p.names.iter().any(|n| n.eq_ignore_ascii_case(name)))
                    .unwrap_or_else(|| panic!("a part of {unit} declares {name}"));
                Some((n, k))
            })
        };
        if all {
            for &idx in &lexical {
                self.entries[idx].parts.fill(true);
            }
        }
        let (hooks, dom) = SERIAL_HOOKS_PART;
        let hooks = part_named(self, hooks.0, hooks.1);
        let dom = part_named(self, dom.0, dom.1);
        loop {
            let mut changed = false;
            for (n, &idx) in lexical.iter().enumerate() {
                add_system_refs(&mut written[n]);
                let unit = self.entries[idx]
                    .stdlib
                    .expect("a unit of the standard library");
                for (k, part) in unit.parts.iter().enumerate() {
                    if self.entries[idx].parts[k]
                        || !part.names.iter().any(|name| written[n].contains(*name))
                    {
                        continue;
                    }
                    self.mark_part(&lexical, &mut written, n, k);
                    changed = true;
                }
            }
            // The part of the hooks brings that of `TJsonDom` (see `SERIAL_HOOKS_PART`)
            if let (Some((hn, hk)), Some((dn, dk))) = (hooks, dom)
                && self.entries[lexical[hn]].parts[hk]
                && !self.entries[lexical[dn]].parts[dk]
            {
                self.mark_part(&lexical, &mut written, dn, dk);
                changed = true;
            }
            if !changed {
                break;
            }
        }
        for idx in lexical {
            self.read_again(idx, sources, sink);
        }
    }

    /// Reads the part `k` of the unit `lexical[n]`: the names it writes are written in its own
    /// unit and in the units it uses (`written` is by unit of `lexical`).
    fn mark_part(
        &mut self,
        lexical: &[usize],
        written: &mut [HashSet<String>],
        n: usize,
        k: usize,
    ) {
        let idx = lexical[n];
        let unit = self.entries[idx]
            .stdlib
            .expect("a unit of the standard library");
        self.entries[idx].parts[k] = true;
        for (m, &other) in lexical.iter().enumerate() {
            if other == idx || self.unit_uses(idx, other) {
                written[m].extend(unit.parts[k].refs.iter().map(|r| r.to_string()));
            }
        }
    }

    /// Whether a part of the unit `idx` that was not read ([`Units::read_parts`]) declares the
    /// type `written`, with or without the name of the unit.
    fn unread_part_declares(&self, idx: usize, written: &str) -> bool {
        let e = &self.entries[idx];
        let Some(unit) = e.stdlib else {
            return false;
        };
        let name = written.to_ascii_lowercase();
        let name = name
            .strip_prefix(&unit.name.to_ascii_lowercase())
            .and_then(|n| n.strip_prefix('.'))
            .unwrap_or(&name);
        let mut parts = unit.parts.iter().zip(&e.parts);
        parts.any(|(part, &read)| !read && part.names.contains(&name))
    }

    /// Whether a part of `System` that was not read declares the type `name`.
    fn unread_system_type(&self, name: &str) -> bool {
        puy_stdlib::system_type_part(&name.to_ascii_lowercase()).is_some_and(|part| {
            let read = |&idx: &usize| self.entries[idx].parts[part as usize];
            !self.stdlib_by_name.get("system").is_some_and(read)
        })
    }

    /// Whether the unit `j` names the unit `idx` in a `uses` clause.
    fn unit_uses(&self, j: usize, idx: usize) -> bool {
        self.unit_dependencies(j).any(|i| i == idx)
    }

    /// The units resolved from both uses clauses of a unit.
    fn unit_dependencies(&self, unit: usize) -> impl Iterator<Item = usize> + '_ {
        self.entries[unit]
            .front
            .as_ref()
            .and_then(|front| self.found.get(&front.file))
            .into_iter()
            .flatten()
            .filter_map(|&(_, found)| match found {
                Found::Unit(dep) => Some(dep),
                Found::Broken => None,
            })
    }

    /// Reads the unit of the standard library `idx` again with the parts it now reads, in place
    /// of its earlier reading (the units it uses were read then).
    fn read_again(&mut self, idx: usize, sources: &mut SourceMap, sink: &mut DiagnosticSink) {
        let unit = self.entries[idx]
            .stdlib
            .expect("a unit of the standard library");
        let file = self.entries[idx]
            .front
            .as_ref()
            .expect("the unit was read")
            .file;
        let path = sources.get(file).path.clone();
        let bytes = self.stdlib_source(idx, &unit);
        sources.replace(file, SourceFile::new(path, bytes));
        self.join_included(file, idx, &unit, sources);
        let mut fr = front(file, sources, self.provider, &self.library_build, sink);
        fr.dir.tokens = Vec::new();
        let root = fr.root.clone();
        self.entries[idx].front = Some(fr);
        self.visit(file, &root, sources, sink);
    }

    /// Chooses the first ready unit by name, with System and its dependencies ahead of its
    /// implicit users (`docs/spec/units.md` 5.2).
    fn initialization_order(&self, system: Option<usize>) -> Vec<usize> {
        let mut system_dependencies = HashSet::new();
        let mut pending: Vec<usize> = system.into_iter().collect();
        while let Some(unit) = pending.pop() {
            for dep in self.unit_dependencies(unit) {
                if system_dependencies.insert(dep) {
                    pending.push(dep);
                }
            }
        }
        let key = |unit| {
            let priority = if system == Some(unit) {
                1
            } else if system_dependencies.contains(&unit) {
                0
            } else {
                2
            };
            (priority, self.entries[unit].name.to_ascii_lowercase(), unit)
        };

        let mut remaining: HashMap<usize, usize> =
            self.loaded.iter().map(|&unit| (unit, 0)).collect();
        let mut dependents = vec![Vec::new(); self.entries.len()];
        let mut ready = BTreeSet::new();
        for &unit in &self.loaded {
            for dep in self.unit_dependencies(unit) {
                if remaining.contains_key(&dep) {
                    dependents[dep].push(unit);
                    *remaining.get_mut(&unit).expect("a loaded unit") += 1;
                }
            }
            if remaining[&unit] == 0 {
                ready.insert(key(unit));
            }
        }
        let mut order = Vec::with_capacity(self.loaded.len());
        while let Some((_, _, unit)) = ready.pop_first() {
            order.push(unit);
            for &dependent in &dependents[unit] {
                let count = remaining.get_mut(&dependent).expect("a loaded dependent");
                *count -= 1;
                if *count == 0 {
                    ready.insert(key(dependent));
                }
            }
        }
        // The initial traversal marks cycle-closing edges as broken. If rereading a library
        // unit ever leaves a cycle, keep analyzing the remaining files for diagnostics.
        order.extend(
            self.loaded
                .iter()
                .copied()
                .filter(|unit| remaining[unit] != 0),
        );
        order
    }

    /// Reads `System` (its part written in Pascal) with the parts `wanted` too, or reads it again
    /// with them, before its users (`docs/spec/stdlib/System/README.md` 2), and returns the names
    /// the analysis is given for the parts read (`sema::ModuleState::set_system_helpers`).
    fn read_system(
        &mut self,
        idx: usize,
        wanted: &[u32],
        sources: &mut SourceMap,
        sink: &mut DiagnosticSink,
    ) -> Vec<String> {
        for &k in wanted {
            self.entries[idx].parts[k as usize] = true;
        }
        if matches!(self.entries[idx].visit, Visit::NotRead) {
            self.read(idx, sources, sink);
        } else {
            self.read_again(idx, sources, sink);
        }
        let parts = &self.entries[idx].parts;
        puy_stdlib::SYSTEM_HELPER_MEMBERS
            .iter()
            .filter(|h| parts[h.part as usize])
            .map(|h| h.helper.to_ascii_lowercase())
            .chain(
                puy_stdlib::SYSTEM_EXPORTS
                    .iter()
                    .filter(|(_, k)| parts[*k as usize])
                    .map(|(n, _)| n.to_string()),
            )
            .collect()
    }

    /// The parts of `System` that the parts read of the units of the standard library (and
    /// their own files) use ([`puy_stdlib::SystemUses`]), with the parts of `System` those use.
    fn system_parts_used(&self) -> Vec<u32> {
        let mut used: Vec<u32> = Vec::new();
        for e in &self.entries {
            let Some(u) = e.stdlib else { continue };
            if e.front.is_none() || u.name.eq_ignore_ascii_case("System") {
                continue;
            }
            let read = (0..e.parts.len())
                .filter(|&k| e.parts[k])
                .map(|k| u32::try_from(k).expect("a unit has fewer than 2^32 parts"));
            for k in std::iter::once(puy_stdlib::NO_PART).chain(read) {
                for &s in puy_stdlib::system_parts_used(&u, k) {
                    if !used.contains(&s) {
                        used.push(s);
                    }
                }
            }
        }
        with_referenced_system_parts(used)
    }

    /// Reports each unit that cannot be used once, at its first item in file order (the order
    /// of `files`; `docs/spec/units.md` 3.4, 8.1).
    fn report_unusable(&mut self, sink: &mut DiagnosticSink) {
        for f in &self.files {
            let Some(items) = self.found.get(f) else {
                continue;
            };
            for (range, found) in items {
                if let Found::Unit(idx) = found
                    && let Some((msg, notes)) = self.unusable.remove(idx)
                {
                    let mut d = Diagnostic::error(Code::E(2500), msg, Stage::Driver)
                        .with_primary(Span::new(*f, *range), "");
                    for n in notes {
                        d = d.with_note(n);
                    }
                    sink.push(d);
                }
            }
        }
    }

    /// E2504: `uses … in '…'` names another file than the one found by name
    /// (`docs/spec/units.md` 2.3).
    fn check_in_path(
        &mut self,
        file: FileId,
        idx: usize,
        in_path: &(String, TextRange),
        sources: &SourceMap,
        sink: &mut DiagnosticSink,
    ) {
        let (written, range) = in_path;
        let using = sources.get(file).path.clone();
        let joined = directives::resolve_include_path(&using, written);
        let found = self.unit_path(idx);
        if normalize_path(&joined) == normalize_path(&found) {
            return;
        }
        // A path that no longer exists is only W0006 (the old path of a project)
        if self.provider.read(&joined).is_err() {
            return;
        }
        let d = Diagnostic::error(
            Code::E(2504),
            "file in `uses … in '…'` is not the unit found by name",
            Stage::Driver,
        )
        .with_primary(Span::new(file, *range), "")
        .with_note(format!(
            "units are always found by name; the file found is `{found}`"
        ));
        sink.push(d);
    }
}

/// E2507: a test file (`*_test.pas`) starts with inline metadata (`docs/spec/packages.md` 12):
/// a test follows the dependencies of its package or of the script it tests.
fn check_test_metadata(file: FileId, root: &SyntaxNode, sink: &mut DiagnosticSink) {
    let first = root
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .find(|t| {
            !matches!(
                t.kind(),
                SyntaxKind::WHITESPACE
                    | SyntaxKind::NEWLINE
                    | SyntaxKind::SHEBANG
                    | SyntaxKind::BOM
            )
        });
    let Some(t) = first.filter(|t| t.kind() == SyntaxKind::BLOCK_COMMENT) else {
        return;
    };
    let Some(body) = t.text().strip_prefix("(*") else {
        return;
    };
    if !lexer::starts_like_inline_metadata(body.as_bytes()) {
        return;
    }
    sink.push(
        Diagnostic::error(
            Code::E(2507),
            "inline metadata is not allowed in a test",
            Stage::Driver,
        )
        .with_primary(Span::new(file, t.text_range()), "")
        .with_note("a test follows the dependencies of its package, or the inline metadata of the script it tests"),
    );
}

/// The name in the heading of a unit (its `QUALIFIED_NAME`).
fn heading_name(unit: &SyntaxNode) -> Option<SyntaxNode> {
    unit.children()
        .find(|n| n.kind() == SyntaxKind::UNIT_HEADER)
        .and_then(|h| {
            h.children()
                .find(|n| n.kind() == SyntaxKind::QUALIFIED_NAME)
        })
}

/// E2509: the unit `path_name` (named by its path) under `base` is not under the prefix of its
/// package (`docs/spec/packages.md` 3.2). Only the units of the package under `src/` are checked;
/// a test unit (`test`) paired with the root unit is not reported. Reported at the name in its
/// heading.
#[allow(clippy::too_many_arguments)]
fn check_prefix(
    file: FileId,
    unit: &SyntaxNode,
    path_name: &str,
    base: &str,
    builtin: bool,
    test: bool,
    prefix: Option<&UnitPrefix>,
    sink: &mut DiagnosticSink,
) {
    let Some(prefix) = prefix else {
        return;
    };
    if base != "src"
        || builtin
        || prefix.covers(path_name)
        || (test && prefix.is_root_test(path_name))
    {
        return;
    }
    let Some(q) = heading_name(unit) else {
        return;
    };
    let d = Diagnostic::error(
        Code::E(2509),
        format!(
            "unit `{path_name}` is not under the prefix `{}` of the package `{}`",
            prefix.prefix, prefix.package
        ),
        Stage::Driver,
    )
    .with_primary(Span::new(file, q.text_range()), "")
    .with_note(format!(
        "the units of the package are `{0}` and the units whose names start with `{0}.`",
        prefix.prefix
    ))
    .with_note(format!(
        "move the file to `{}`",
        prefix_place(&prefix.prefix, path_name)
    ));
    sink.push(d);
}

/// Where the unit `name` goes under the prefix `prefix` (E2509): the parts of the prefix as
/// folders, then the name without the leading parts it already shares with the prefix
/// (case-insensitive): `Acme.JsonX.Extra` under `Acme.Json` goes to
/// `src/Acme/Json/JsonX.Extra.pas`.
fn prefix_place(prefix: &str, name: &str) -> String {
    let shared = prefix
        .split('.')
        .zip(name.split('.'))
        .take_while(|(p, n)| p.eq_ignore_ascii_case(n))
        .count();
    let rest: Vec<&str> = name.split('.').skip(shared).collect();
    let folders = prefix.replace('.', "/");
    if rest.is_empty() {
        format!("src/{folders}.pas")
    } else {
        format!("src/{folders}/{}.pas", rest.join("."))
    }
}

/// E2503: the name in the heading of a unit differs from the name of its path, or the name of a
/// unit of the package is reserved for the standard library (`docs/spec/units.md` 2.2).
#[allow(clippy::too_many_arguments)]
fn check_unit_name(
    file: FileId,
    unit: &SyntaxNode,
    path_name: &str,
    base: &str,
    stdlib: bool,
    test: bool,
    sources: &SourceMap,
    sink: &mut DiagnosticSink,
) {
    let Some(q) = heading_name(unit) else {
        return;
    };
    let range = q.text_range();
    let written = String::from_utf8_lossy(sources.get(file).text(range)).into_owned();
    let path_lower = path_name.to_ascii_lowercase();
    for prefix in ["System.", "Puy.", "Xml."] {
        if !stdlib && path_lower.starts_with(&prefix.to_ascii_lowercase()) {
            let d = Diagnostic::error(
                Code::E(2503),
                format!(
                    "unit names starting with `{prefix}` are reserved for the standard library"
                ),
                Stage::Driver,
            )
            .with_primary(Span::new(file, range), "")
            .with_note(format!(
                "the unit name is the path under `{base}/` with folders joined by `.`"
            ));
            sink.push(d);
            return;
        }
    }
    let written_name: String = written.split_whitespace().collect();
    if written_name.eq_ignore_ascii_case(path_name) {
        return;
    }
    let parts: Vec<&str> = written_name.split('.').collect();
    let place = match parts.as_slice() {
        [one] => format!("{base}/{one}.pas"),
        [first, rest @ ..] => format!("{base}/{first}/{}.pas", rest.join(".")),
        [] => String::new(),
    };
    let mut d = Diagnostic::error(
        Code::E(2503),
        format!("unit name `{written_name}` does not match its path"),
        Stage::Driver,
    )
    .with_primary(Span::new(file, range), "")
    .with_fix(Fix::suggestion(
        format!("replace with `{path_name}`"),
        vec![TextEdit::replace(file, range, path_name)],
    ))
    .with_note(format!(
        "the unit name is the path under `{base}/` with folders joined by `.`"
    ));
    // A test unit moved to a name without `_test` would no longer be a test unit
    // (`docs/spec/units.md` 2.4)
    let last = parts.last().copied().unwrap_or_default();
    if !test || without_test_suffix(last).is_some() {
        d = d.with_note(format!("move the file to `{place}`"));
    }
    sink.push(d);
}

/// E2506: two test units of `puy test` have the same name (`docs/spec/test.md` 2). Reported at
/// the heading of the later one, in name order.
fn check_test_name(
    file: FileId,
    unit: &SyntaxNode,
    path: &str,
    names: &mut HashMap<String, String>,
    sources: &SourceMap,
    sink: &mut DiagnosticSink,
) {
    let Some(q) = heading_name(unit) else {
        return;
    };
    let range = q.text_range();
    let written = String::from_utf8_lossy(sources.get(file).text(range)).into_owned();
    let name: String = written.split_whitespace().collect();
    match names.get(&name.to_ascii_lowercase()) {
        Some(first) => sink.push(
            Diagnostic::error(
                Code::E(2506),
                format!("two files map to the unit name `{name}`"),
                Stage::Driver,
            )
            .with_primary(Span::new(file, range), "")
            .with_note(format!("`{first}`"))
            .with_note(format!("`{path}`")),
        ),
        None => {
            names.insert(name.to_ascii_lowercase(), path.to_string());
        }
    }
}

/// An item of `uses`.
struct UsesItem {
    name: String,
    /// The `QUALIFIED_NAME`.
    range: TextRange,
    /// The string of `in '…'` and its range.
    in_path: Option<(String, TextRange)>,
}

/// The items of each `uses` clause by unit name (a unit's `interface` section first).
fn uses_items(root: &SyntaxNode) -> Vec<UsesItem> {
    use SyntaxKind::*;
    let mut out = Vec::new();
    for clause in crate::syntax::nodes_of_kind(root, USES_CLAUSE) {
        let ok = clause.parent().is_some_and(|p| {
            matches!(
                p.kind(),
                PROGRAM | SCRIPT | INTERFACE_SECTION | IMPLEMENTATION_SECTION
            )
        });
        if !ok {
            continue;
        }
        let start = out.len();
        for item in clause.children().filter(|n| n.kind() == USES_ITEM) {
            let Some(q) = item.children().find(|n| n.kind() == QUALIFIED_NAME) else {
                continue;
            };
            let name: Vec<String> = q
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .filter(|t| t.kind() == IDENT)
                .map(|t| crate::syntax::ident_name(t.text()).to_string())
                .collect();
            let in_path = item
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .find(|t| t.kind() == STRING_LIT)
                .and_then(|t| {
                    let text = t.text();
                    let inner = text.strip_prefix('\'')?.strip_suffix('\'')?;
                    Some((inner.replace("''", "'"), t.text_range()))
                });
            out.push(UsesItem {
                name: name.join("."),
                range: q.text_range(),
                in_path,
            });
        }
        out[start..].sort_by_cached_key(|item| item.name.to_ascii_lowercase());
    }
    out
}

/// Compiles the source of one file. `path` is the path shown in diagnostics (the string passed to `puy`, as is).
pub fn compile(
    path: &str,
    bytes: Vec<u8>,
    provider: &mut dyn SourceProvider,
    opts: &CompileOptions,
) -> CompileOutput {
    compile_with_stdlib(path, bytes, provider, opts, &[])
}

/// A test unit for [`compile_tests`].
#[derive(Debug, Clone)]
pub struct TestSource {
    /// The path shown in diagnostics (from the working directory).
    pub path: String,
    /// The path from the package root, with `/` between the parts (`None` without a root).
    pub rel: Option<String>,
    pub bytes: Vec<u8>,
}

/// What [`compile_tests`] adds to the compilation of the passed file.
#[derive(Default)]
struct TestSet<'a> {
    /// The other test units, analyzed before the passed file (the last by name).
    others: &'a [TestSource],
    /// The path from the working directory to the package root, in place of the one made from
    /// the passed file.
    prefix: Option<String>,
    /// The path of the passed file from the root, for the unit section of the module.
    main_rel: Option<String>,
    /// Makes the table of the parts of `System` the parts of the standard library use
    /// (`puy_stdlib::SystemUses`): every part of the units of the standard library read and of
    /// `System` is read, every body put off is analyzed, and what each part asks for is added
    /// here, by the part (`System.JSON/TJSONNumber`, or the unit for its own file).
    system_uses: Option<&'a RefCell<SystemUsesTable>>,
    /// Counts the runs of the analysis of all the files again to read parts of `System` (not
    /// those for the closure plan; for the tests).
    system_reruns: Option<&'a Cell<u32>>,
}

/// The table of the parts of `System` the parts of the standard library use, by the part (see
/// [`TestSet::system_uses`]): the parts of `System` named without the directory.
type SystemUsesTable = BTreeMap<String, BTreeSet<String>>;

/// The name of a test unit at `rel` (from the package root), the name of its paired unit and
/// the directory it is under (`docs/spec/units.md` 2.4, 2.5): a test unit under `tests/` has no
/// paired unit.
fn test_place(rel: &str) -> Option<(String, Option<String>, &'static str)> {
    if let Some(f) = rel.strip_prefix("src/") {
        let (name, pair) = test_unit_name_of(f)?;
        Some((name, Some(pair), "src"))
    } else {
        let f = rel.strip_prefix("tests/")?;
        let (name, _) = test_unit_name_of(f)?;
        Some((name, None, "tests"))
    }
}

/// Compiles the test units of `puy test` into one module (`docs/spec/test.md` 2): the units
/// they use are compiled once, and the tests of the units are put in the test table in the order
/// of the units' names. `prefix` is the path from the working directory to the package root
/// (`opts.package` says whether there is one). A file that is not a unit (a program or a script
/// named `*_test.pas`) is left out; `None` when no file is a unit.
pub fn compile_tests(
    tests: Vec<TestSource>,
    prefix: Option<String>,
    provider: &mut dyn SourceProvider,
    opts: &CompileOptions,
) -> Option<CompileOutput> {
    let mut named: Vec<(String, TestSource)> = Vec::new();
    for t in tests {
        let mut scratch_sources = SourceMap::new();
        let f = scratch_sources.add(SourceFile::new(t.path.clone(), t.bytes.clone()));
        let fr = front(
            f,
            &mut scratch_sources,
            provider,
            &opts.build,
            &mut DiagnosticSink::new(),
        );
        // A file that cannot be decoded is kept, to report it
        if !fr.invalid_utf8 && !fr.root.children().any(|n| n.kind() == SyntaxKind::UNIT) {
            continue;
        }
        let name = t
            .rel
            .as_deref()
            .and_then(test_place)
            .map(|(n, _, _)| n)
            .unwrap_or_else(|| {
                let file = t.path.rsplit(['/', '\\']).next().unwrap_or(&t.path);
                file.strip_suffix(".pas").unwrap_or(file).to_string()
            });
        named.push((name.to_ascii_lowercase(), t));
    }
    named.sort_by(|a, b| (&a.0, &a.1.path).cmp(&(&b.0, &b.1.path)));
    let mut sources: Vec<TestSource> = named.into_iter().map(|(_, t)| t).collect();
    let main = sources.pop()?;
    let mut opts = opts.clone();
    if let Some(p) = &mut opts.package {
        p.file = main.rel.clone();
    }
    let set = TestSet {
        others: &sources,
        prefix,
        main_rel: main.rel.clone(),
        system_uses: None,
        system_reruns: None,
    };
    Some(compile_inner(
        &main.path,
        main.bytes,
        provider,
        &opts,
        &[],
        &set,
    ))
}

/// Compiles the units under `src/` whose paths from the root are not among `used` into a module,
/// which is not to be run: only for [`CompileOutput::coverage`], the lines of the units no test
/// uses (`docs/spec/test.md` 16.1). `prefix` is the path from the working directory to the
/// package root. A file that is not a unit is left out; `None` when no unit is left.
pub fn compile_unused_units(
    used: &[String],
    prefix: &str,
    provider: &mut dyn SourceProvider,
    opts: &CompileOptions,
) -> Option<CompileOutput> {
    let mut names: Vec<String> = Vec::new();
    let mut listed = provider.list(&format!("{prefix}src")).unwrap_or_default();
    listed.sort();
    for f in listed {
        let f = f.replace('\\', "/");
        let Some(name) = unit_name_of(&f) else {
            continue;
        };
        let rel = format!("src/{f}");
        if used.contains(&rel) || names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let path = format!("{prefix}{rel}");
        // A file that cannot be read or decoded is kept, to report it
        if let Ok(bytes) = provider.read(&path) {
            let mut scratch = SourceMap::new();
            let file = scratch.add(SourceFile::new(path, bytes));
            let fr = front(
                file,
                &mut scratch,
                provider,
                &opts.build,
                &mut DiagnosticSink::new(),
            );
            if !fr.invalid_utf8 && !fr.root.children().any(|n| n.kind() == SyntaxKind::UNIT) {
                continue;
            }
        }
        names.push(name);
    }
    if names.is_empty() {
        return None;
    }
    // A name no unit has: a program cannot use a unit of its own name (E0701)
    let mut program = "Coverage".to_string();
    while names.iter().any(|n| n.eq_ignore_ascii_case(&program)) {
        program.push('_');
    }
    let source = format!(
        "program {program};\nuses {};\nbegin\nend.\n",
        names.join(", ")
    );
    let mut opts = opts.clone();
    if let Some(p) = &mut opts.package {
        p.file = None;
    }
    let set = TestSet {
        prefix: Some(prefix.to_string()),
        ..TestSet::default()
    };
    Some(compile_inner(
        "<coverage>",
        source.into_bytes(),
        provider,
        &opts,
        &[],
        &set,
    ))
}

/// An example in the documentation for [`compile_example`].
#[derive(Debug, Clone)]
pub struct ExampleSource {
    /// The path of the file the example is in, as shown in diagnostics.
    pub path: String,
    /// The path of that file from the package root, for the stack traces.
    pub module_path: String,
    /// The text of that file with only the example left: its lines are on their lines, and at
    /// their columns, of the file. The line before the first is empty.
    pub text: String,
    /// The line (from 1) the example starts on.
    pub line: u32,
    /// The units a script uses without naming them.
    pub uses: Vec<String>,
    /// The path from the working directory to the package root (`None` without a root).
    pub prefix: Option<String>,
}

/// Compiles an example in the documentation as a program (`docs/spec/doc-comments.md` 8.1). A
/// script uses [`ExampleSource::uses`] too, but for those it names itself.
pub fn compile_example(
    example: &ExampleSource,
    provider: &mut dyn SourceProvider,
    opts: &CompileOptions,
) -> CompileOutput {
    let build = BuildConfig {
        include_root: example.prefix.clone(),
        ..opts.build.clone()
    };
    let mut scratch = SourceMap::new();
    let file = scratch.add(SourceFile::new(
        example.path.clone(),
        example.text.clone().into_bytes(),
    ));
    let root = front(
        file,
        &mut scratch,
        provider,
        &build,
        &mut DiagnosticSink::new(),
    )
    .root;
    let mut text = example.text.clone();
    let mut named: Vec<String> = example.uses.clone();
    if let Some(script) = root.children().find(|n| n.kind() == SyntaxKind::SCRIPT) {
        // A `uses` after something else is an error (E0414), left as it is
        let clause = script
            .children()
            .next()
            .filter(|n| n.kind() == SyntaxKind::USES_CLAUSE);
        let written: Vec<String> = match &clause {
            Some(_) => uses_items(&root).into_iter().map(|i| i.name).collect(),
            None => Vec::new(),
        };
        let implicit: Vec<&str> = example
            .uses
            .iter()
            .filter(|u| !written.iter().any(|w| w.eq_ignore_ascii_case(u)))
            .map(String::as_str)
            .collect();
        named.extend(written);
        // The names go on the empty line before the example, so that nothing in it moves: the
        // `uses` of the example goes on from them
        let start = scratch
            .get(file)
            .line_start(example.line.saturating_sub(2))
            .into();
        let keyword = clause
            .and_then(|c| c.first_token())
            .filter(|t| t.kind() == SyntaxKind::USES_KW);
        if !implicit.is_empty() {
            let end = match keyword {
                Some(uses) => {
                    let range: std::ops::Range<usize> = uses.text_range().into();
                    let blank = " ".repeat(range.len());
                    text.replace_range(range, &blank);
                    ","
                }
                None => ";",
            };
            text.insert_str(start, &format!("uses {}{end}", implicit.join(", ")));
        }
    }
    let mut opts = opts.clone();
    if let Some(p) = &mut opts.package {
        p.file = None;
    }
    // A name no unit it uses has (E0701)
    let mut name = "Example".to_string();
    while named.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
        name.push('_');
    }
    opts.script_name = Some(name);
    opts.run = true;
    let set = TestSet {
        prefix: example.prefix.clone(),
        main_rel: Some(example.module_path.clone()),
        ..TestSet::default()
    };
    compile_inner(&example.path, text.into_bytes(), provider, &opts, &[], &set)
}

/// [`compile`], with `extra_stdlib` read as units of the standard library ahead of the table of
/// `puy-stdlib`: the tests compile sources that see the built-ins only the standard library uses
/// (`docs/spec/collections.md` 12.1) without adding them to the table.
pub(crate) fn compile_with_stdlib(
    path: &str,
    bytes: Vec<u8>,
    provider: &mut dyn SourceProvider,
    opts: &CompileOptions,
    extra_stdlib: &[puy_stdlib::Unit],
) -> CompileOutput {
    compile_inner(
        path,
        bytes,
        provider,
        opts,
        extra_stdlib,
        &TestSet::default(),
    )
}

/// A test unit of [`compile_tests`] other than the passed file.
struct OtherTest {
    front: Front,
    pair: Option<usize>,
    /// The path in the unit section of the module.
    module_path: String,
}

fn compile_inner(
    path: &str,
    bytes: Vec<u8>,
    provider: &mut dyn SourceProvider,
    opts: &CompileOptions,
    extra_stdlib: &[puy_stdlib::Unit],
    test_set: &TestSet<'_>,
) -> CompileOutput {
    let mut sources = SourceMap::new();
    let file = sources.add(SourceFile::new(path, bytes));
    for (p, b) in &opts.extra_files {
        sources.add(SourceFile::new(p.clone(), b.clone()));
    }
    let mut sink = DiagnosticSink::new();
    for d in &opts.extra_diagnostics {
        sink.push(d.clone());
    }
    let mut stages = Stages::default();
    // The prefix that reaches the root from the passed file; `{$I}` reads only under it
    // (`docs/spec/directives.md` 5)
    let prefix = test_set.prefix.clone().or_else(|| {
        opts.package
            .as_ref()
            .filter(|p| !p.script)
            .map(|p| root_prefix(path, p.levels))
    });
    let build = BuildConfig {
        include_root: prefix.clone(),
        ..opts.build.clone()
    };

    let mut main = front(file, &mut sources, provider, &build, &mut sink);
    stages.tokens = Some(std::mem::take(&mut main.dir.tokens));
    stages.cst = Some(main.root.clone());
    let main_unit = main.root.children().find(|n| n.kind() == SyntaxKind::UNIT);
    let is_unit = main_unit.is_some();

    // The units of the package (`docs/spec/units.md` 2) and of its dependencies
    let packages: Vec<DependencyPackage> = opts
        .package
        .as_ref()
        .map(|p| p.packages.clone())
        .unwrap_or_default();
    let mut units = Units {
        provider,
        extra_stdlib,
        extensions: &opts.extensions,
        build: build.clone(),
        library_build: BuildConfig {
            warnings: Vec::new(),
            include_root: None,
            ..opts.build.clone()
        },
        prefix,
        script: opts.package.as_ref().is_some_and(|p| p.script),
        unit_prefix: opts.package.as_ref().and_then(|p| p.unit_prefix.clone()),
        entries: Vec::new(),
        by_name: HashMap::new(),
        tests_by_name: HashMap::new(),
        tests_files: HashSet::new(),
        adjacent: HashMap::new(),
        stdlib_by_name: HashMap::new(),
        found: HashMap::new(),
        links: Vec::new(),
        packages: packages.clone(),
        root_dependencies: opts
            .package
            .as_ref()
            .map(|p| p.dependencies.clone())
            .unwrap_or_default(),
        package_units: vec![HashMap::new(); packages.len()],
        file_package: HashMap::new(),
        package_builds: packages
            .iter()
            .map(|p| BuildConfig {
                warnings: p.warnings.clone(),
                include_root: Some(p.root.clone()),
                ..opts.build.clone()
            })
            .collect(),
        stack: Vec::new(),
        loaded: Vec::new(),
        // The other test units come first, in name order (`docs/spec/test.md` 2)
        files: if test_set.others.is_empty() {
            vec![file]
        } else {
            Vec::new()
        },
        stdlib_files: Vec::new(),
        unusable: HashMap::new(),
        parts_chosen: false,
        included: HashMap::new(),
    };
    units.list();
    units.report_links(&mut sink);
    let main_rel = opts.package.as_ref().and_then(|p| p.file.as_deref());
    // A passed unit under `src/` (or `tests/`) is the unit of that name (a `uses` of it is a
    // cycle)
    let main_entry = main_rel
        .and_then(|f| {
            f.strip_prefix("src/")
                .map(|f| (f, false))
                .or_else(|| f.strip_prefix("tests/").map(|f| (f, true)))
        })
        .and_then(|(f, in_tests)| Some((unit_name_of(f)?, in_tests)))
        .filter(|_| is_unit)
        .and_then(|(n, in_tests)| {
            let table = if in_tests {
                &units.tests_by_name
            } else {
                &units.by_name
            };
            table.get(&n.to_ascii_lowercase()).copied()
        });
    if main_rel.is_some_and(|f| f.starts_with("tests/")) {
        units.tests_files.insert(file);
    }
    if let (Some(idx), Some(unit)) = (main_entry, &main_unit) {
        let name = units.entries[idx].name.clone();
        let base = if units.entries[idx].in_tests {
            "tests"
        } else {
            "src"
        };
        check_unit_name(file, unit, &name, base, false, false, &sources, &mut sink);
        let prefix = units.unit_prefix.as_ref();
        check_prefix(file, unit, &name, base, false, false, prefix, &mut sink);
        units.entries[idx].visit = Visit::Visiting;
        units.stack.push(idx);
    }
    // A passed unit named `*_test.pas` is a test unit; under `src/` or `tests/` it has the name
    // of its path, and under `src/` it is paired with the unit named without `_test`
    // (`docs/spec/units.md` 2.4)
    let is_test = is_unit && is_test_file(path);
    let mut pair_entry: Option<usize> = None;
    // The names of the test units (`puy test`), to report two of the same name
    let mut test_names: HashMap<String, String> = HashMap::new();
    let mut others: Vec<OtherTest> = Vec::new();
    for t in test_set.others {
        let f = sources.add(SourceFile::new(t.path.clone(), t.bytes.clone()));
        units.files.push(f);
        let mut fr = front(f, &mut sources, units.provider, &build, &mut sink);
        fr.dir.tokens = Vec::new();
        let place = t.rel.as_deref().and_then(test_place);
        if place.as_ref().is_some_and(|p| p.2 == "tests") {
            units.tests_files.insert(f);
        }
        let mut pair = None;
        if let Some(unit) = fr.root.children().find(|n| n.kind() == SyntaxKind::UNIT) {
            if let Some((name, p, base)) = &place {
                check_unit_name(f, &unit, name, base, false, true, &sources, &mut sink);
                check_prefix(
                    f,
                    &unit,
                    name,
                    base,
                    false,
                    true,
                    units.unit_prefix.as_ref(),
                    &mut sink,
                );
                pair = p
                    .as_ref()
                    .and_then(|p| units.by_name.get(&p.to_ascii_lowercase()).copied());
            }
            check_test_name(f, &unit, &t.path, &mut test_names, &sources, &mut sink);
            units.add_adjacent(f, &fr.root, &t.path, t.rel.as_deref());
        }
        check_test_metadata(f, &fr.root, &mut sink);
        if !fr.invalid_utf8 {
            let root = fr.root.clone();
            units.visit(f, &root, &mut sources, &mut sink);
        }
        others.push(OtherTest {
            front: fr,
            pair,
            module_path: t.rel.clone().unwrap_or_else(|| t.path.clone()),
        });
    }
    if !test_set.others.is_empty() {
        units.files.push(file);
    }
    if is_test
        && let (Some((name, pair, base)), Some(unit)) = (main_rel.and_then(test_place), &main_unit)
    {
        check_unit_name(file, unit, &name, base, false, true, &sources, &mut sink);
        let prefix = units.unit_prefix.as_ref();
        check_prefix(file, unit, &name, base, false, true, prefix, &mut sink);
        pair_entry = pair.and_then(|p| units.by_name.get(&p.to_ascii_lowercase()).copied());
    }
    if !test_set.others.is_empty()
        && let Some(unit) = &main_unit
    {
        check_test_name(file, unit, path, &mut test_names, &sources, &mut sink);
    }
    if is_test {
        units.add_adjacent(file, &main.root, path, main_rel);
    }
    // A file named as a test has no inline metadata of its own (`docs/spec/packages.md` 12)
    if is_test_file(path) {
        check_test_metadata(file, &main.root, &mut sink);
    }
    if !main.invalid_utf8 {
        let root = main.root.clone();
        units.visit(file, &root, &mut sources, &mut sink);
    }
    if let Some(idx) = main_entry {
        units.entries[idx].visit = Visit::Done;
    }
    units.report_unusable(&mut sink);
    let roots: Vec<&SyntaxNode> = others
        .iter()
        .map(|o| &o.front)
        .chain(std::iter::once(&main))
        .filter(|f| !f.invalid_utf8)
        .map(|f| &f.root)
        .collect();
    units.read_parts(
        &roots,
        test_set.system_uses.is_some(),
        &mut sources,
        &mut sink,
    );
    if opts.run
        && let Some(unit) = &main_unit
    {
        let kw = unit
            .descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .find(|t| t.kind() == SyntaxKind::UNIT_KW)
            .map(|t| t.text_range())
            .unwrap_or_default();
        sink.push(
            Diagnostic::error(
                Code::E(408),
                "a unit cannot be run as a program",
                Stage::Driver,
            )
            .with_primary(Span::new(file, kw), "")
            .with_note("run a program that uses this unit, or check it with `puy check`"),
        );
    }

    // Semantic analysis, dependencies first
    let script_name = opts
        .script_name
        .clone()
        .unwrap_or_else(|| "Script".to_string());
    let has_root = opts.package.as_ref().is_some_and(|p| !p.script);
    let mut script_dependencies: Vec<String> = if units.script {
        units
            .root_dependencies
            .iter()
            .map(|&index| units.packages[index].prefix.package.clone())
            .collect()
    } else {
        Vec::new()
    };
    script_dependencies.sort_unstable();
    let script_dependencies = script_dependencies.as_slice();
    // The part of `System` written in Pascal is read only when the analysis asks for a member it
    // declares or for a type it declares (`TInstant`), with the files of the helpers and types
    // asked for (`docs/spec/stdlib/System/README.md`); it is analyzed before its implicit users
    let mut system_helpers: Vec<String> = Vec::new();
    let mut system = None;
    // Whether a nested routine is compiled as a closure is known only once the routine it is
    // nested in is analyzed: when the analysis finds closure-form routines it was not given, it
    // runs again with them, its first diagnostics dropped (`docs/spec/objects.md` 9.13)
    // The parts of `System` the parts of the standard library read use are read from the start,
    // so that the analysis need not run again for them (`puy_stdlib::SystemUses`)
    let first_system_parts = match test_set.system_uses {
        Some(_) => puy_stdlib::find("System").map_or_else(Vec::new, |u| {
            (0..u.parts.len())
                .map(|k| u32::try_from(k).expect("System has fewer than 2^32 parts"))
                .collect()
        }),
        None => units.system_parts_used(),
    };
    if !first_system_parts.is_empty()
        && let Some(idx) = units.stdlib_unit("system")
    {
        system_helpers = units.read_system(idx, &first_system_parts, &mut sources, &mut sink);
        system = Some(idx);
    }
    let mut order = units.initialization_order(system);
    let mut sema_from = sink.len();
    let mut plan = sema::ClosurePlan::default();
    let state = loop {
        let mut state = sema::ModuleState::with_plan(std::mem::take(&mut plan));
        state.set_system_helpers(system_helpers.clone());
        if opts.coverage {
            state.set_measured_files(units.measured_files());
        }
        if test_set.system_uses.is_some() {
            state.record_system_asks();
            state.analyze_all_put_off();
        }
        for &idx in &order {
            let e = &units.entries[idx];
            let resolutions = resolutions_for(&units, e.file());
            sema::analyze(
                &unit_input(
                    e,
                    &resolutions,
                    &sources,
                    &script_name,
                    has_root,
                    script_dependencies,
                ),
                &mut state,
                &mut sink,
            );
            units.entries[idx].iface = Some(state.units.len() - 1);
        }
        for o in others.iter().filter(|o| !o.front.invalid_utf8) {
            let resolutions = resolutions_for(&units, o.front.file);
            sema::analyze(
                &sema::SemaInput {
                    file: o.front.file,
                    root: &o.front.root,
                    bytes: &sources.get(o.front.file).bytes,
                    directives: &o.front.dir,
                    script_name: &script_name,
                    uses: &resolutions,
                    has_root,
                    script_dependencies,
                    from_tests: units.tests_files.contains(&o.front.file),
                    stdlib: false,
                    extension: None,
                    internal_extension: false,
                    test: Some(sema::TestUnit {
                        pair: o.pair.and_then(|i| units.entries[i].iface),
                    }),
                    program_unit: None,
                },
                &mut state,
                &mut sink,
            );
        }
        if !main.invalid_utf8 {
            let resolutions = resolutions_for(&units, file);
            sema::analyze(
                &sema::SemaInput {
                    file,
                    root: &main.root,
                    bytes: &sources.get(file).bytes,
                    directives: &main.dir,
                    script_name: &script_name,
                    uses: &resolutions,
                    has_root,
                    script_dependencies,
                    from_tests: units.tests_files.contains(&file),
                    stdlib: false,
                    extension: None,
                    internal_extension: false,
                    test: is_test.then(|| sema::TestUnit {
                        pair: pair_entry.and_then(|i| units.entries[i].iface),
                    }),
                    program_unit: None,
                },
                &mut state,
                &mut sink,
            );
        }
        // The method bodies of the standard library's types the analyzed bodies use: only the
        // units of the standard library put bodies off (`docs/spec/units.md` 6.1)
        {
            let stdlib: Vec<(&UnitEntry, Vec<sema::UsesResolution>)> = order
                .iter()
                .map(|&idx| &units.entries[idx])
                .filter(|e| e.stdlib.is_some())
                .map(|e| (e, resolutions_for(&units, e.file())))
                .collect();
            let inputs: Vec<sema::SemaInput<'_>> = stdlib
                .iter()
                .map(|(e, uses)| {
                    unit_input(
                        e,
                        uses,
                        &sources,
                        &script_name,
                        has_root,
                        script_dependencies,
                    )
                })
                .collect();
            sema::analyze_deferred(&inputs, &mut state, &mut sink);
        }
        let wanted = with_referenced_system_parts(
            state
                .wanted_system_helpers()
                .filter_map(puy_stdlib::system_part)
                .collect(),
        );
        if !wanted.is_empty()
            && let Some(idx) = units.stdlib_unit("system")
            && wanted
                .iter()
                .any(|&k| !units.entries[idx].parts[k as usize])
        {
            sink.truncate(sema_from);
            system_helpers = units.read_system(idx, &wanted, &mut sources, &mut sink);
            order = units.initialization_order(Some(idx));
            if let Some(n) = test_set.system_reruns {
                n.set(n.get() + 1);
            }
            sema_from = sink.len();
            plan = sema::ClosurePlan::default();
            continue;
        }
        let found = state.closure_plan();
        if !state.plan().is_empty() {
            // The second run finds the plan it was given: the calls and the values that decide
            // it do not depend on it, and the routines (whose order numbers the groups) are
            // declared in the same order
            debug_assert_eq!(&found, state.plan(), "the closure plan is stable");
            break state;
        }
        if found.is_empty() {
            break state;
        }
        sink.truncate(sema_from);
        plan = found;
    };
    if let Some(table) = test_set.system_uses {
        add_system_uses(&units, state.system_asks(), &mut table.borrow_mut());
    }
    let fronts: Vec<&Front> = std::iter::once(&main)
        .chain(others.iter().map(|o| &o.front))
        .chain(units.entries.iter().filter_map(|e| {
            let own = e.stdlib.is_none()
                && e.ext.is_none()
                && e.package.is_none_or(|p| units.packages[p].show_warnings);
            e.front.as_ref().filter(|_| own)
        }))
        .collect();
    check_doc_comments(&fronts, &units, &state, &sources, &mut sink);
    let program = if main.invalid_utf8 {
        None
    } else {
        Some(sema::finish(state, &mut sink))
    };

    // Warning post-processing: `{$WARN}` state and the `disable with` hint
    let mut dirs: Vec<&Front> = vec![&main];
    dirs.extend(others.iter().map(|o| &o.front));
    dirs.extend(
        order
            .iter()
            .filter_map(|&i| units.entries[i].front.as_ref()),
    );
    dirs.extend(
        units
            .entries
            .iter()
            .filter(|e| e.broken)
            .filter_map(|e| e.front.as_ref()),
    );
    apply_warn_states(&mut sink, &dirs);
    let has_errors = sink.has_errors();

    // Lowering and code generation: a unit has no module, but a test unit has one with its tests
    // (`docs/spec/attributes.md` 5.2)
    let mut unit_packages: Vec<u32> = Vec::new();
    let ir = match (&program, has_errors || (is_unit && !is_test)) {
        (Some(p), false) => {
            let files: Vec<crate::ir::lower::UnitSource<'_>> = p
                .units
                .iter()
                .map(|u| {
                    let fr = dirs
                        .iter()
                        .find(|f| f.file == u.file)
                        .expect("each unit of the program was parsed");
                    crate::ir::lower::UnitSource {
                        dir: &fr.dir,
                        file: u.file,
                        operators: &fr.operators,
                    }
                })
                .collect();
            let paths: Vec<String> = p
                .units
                .iter()
                .map(|u| {
                    if u.file == file {
                        // From the root, with `/` between the parts
                        // (`docs/spec/packages.md` 3.5)
                        test_set
                            .main_rel
                            .clone()
                            .or_else(|| opts.package.as_ref().and_then(|p| p.file.clone()))
                            .unwrap_or_else(|| path.to_string())
                    } else if let Some(o) = others.iter().find(|o| o.front.file == u.file) {
                        o.module_path.clone()
                    } else {
                        units
                            .entries
                            .iter()
                            .position(|e| e.front.as_ref().is_some_and(|f| f.file == u.file))
                            .map(|i| units.module_path(i))
                            .unwrap_or_default()
                    }
                })
                .collect();
            // The package of each unit (`docs/spec/build.md` 5.2): the program's own units are
            // 0, a dependency's its number from 1, the standard library's and the extensions'
            // none
            unit_packages = p
                .units
                .iter()
                .map(|u| {
                    units
                        .entries
                        .iter()
                        .find(|e| e.front.as_ref().is_some_and(|f| f.file == u.file))
                        .map_or(0, |e| {
                            if e.stdlib.is_some() || e.ext.is_some() {
                                crate::bytecode::NO_PACKAGE
                            } else {
                                e.package.map_or(0, |k| k as u32 + 1)
                            }
                        })
                })
                .collect();
            // The distinct types are erased first (`docs/spec/types.md` 1.3)
            let erased = sema::erase::erase(p);
            Some(crate::ir::lower::lower(
                erased.as_ref().unwrap_or(p),
                &files,
                &sources,
                &paths,
                opts.variable_dump && !opts.build.release,
            ))
        }
        _ => None,
    };
    let module = ir
        .as_ref()
        .and_then(|ir| crate::codegen::generate(ir, &mut sink));
    let mut module = if sink.has_errors() { None } else { module };
    if let Some(m) = &mut module {
        m.build.clone_from(&opts.build_info);
        m.resources.clone_from(&opts.resources);
        // One row a unit, in the order of the program's units (`ir::lower::lower`)
        for (u, &package) in m.units.iter_mut().zip(&unit_packages) {
            u.package = package;
        }
    }
    let coverage = match (&program, &ir, &module) {
        (Some(p), Some(ir), Some(m)) if opts.coverage => Some(CoverageMap::new(p, ir, m)),
        _ => None,
    };
    let bytes_out = module
        .as_ref()
        .and_then(|m| match m.encode(crate::VERSION) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                let at = Span::new(FileId(0), module_anchor(&main.root));
                sink.push(
                    Diagnostic::error(Code::E(3400), e.to_string(), Stage::Codegen)
                        .with_primary(at, ""),
                );
                None
            }
        });
    stages.module = module;
    stages.hir = program;
    stages.ir = ir;
    let order = file_order(&units.files, &dirs);
    let mut diagnostics = sink.into_vec();
    // The warnings (and the hints of `{$MESSAGE HINT}`) of the dependency packages are not
    // reported unless asked for (`docs/spec/packages.md` 6.5)
    diagnostics.retain(|d| {
        !matches!(d.severity, Severity::Warning | Severity::Note)
            || d.primary.as_ref().is_none_or(|l| {
                units
                    .file_package
                    .get(&l.span.file)
                    .is_none_or(|&p| units.packages[p].show_warnings)
            })
    });
    diagnostics.sort_by_key(|d| sort_key(d, &order));
    for d in &mut diagnostics {
        resolve_spans(d, &sources);
    }
    CompileOutput {
        module: bytes_out,
        diagnostics,
        sources,
        stages,
        is_unit,
        is_test,
        coverage,
        files: units
            .files
            .iter()
            .copied()
            .filter(|f| !units.stdlib_files.contains(f))
            .filter(|f| {
                units
                    .file_package
                    .get(f)
                    .is_none_or(|&p| units.packages[p].editable)
            })
            .collect(),
    }
}

/// The warnings on the documentation comments of the units `fronts` (`docs/spec/doc-comments.md`
/// 7).
fn check_doc_comments(
    fronts: &[&Front],
    units: &Units<'_>,
    state: &sema::ModuleState,
    sources: &SourceMap,
    sink: &mut DiagnosticSink,
) {
    // A name may be missing because of an error
    let has_errors = sink.has_errors();
    for front in fronts {
        let bytes = &sources.get(front.file).bytes;
        let broken = front.invalid_utf8
            || sink.iter().any(|d| {
                d.is_error()
                    && matches!(d.stage, Stage::Lexer | Stage::Directives | Stage::Parser)
                    && d.primary
                        .as_ref()
                        .is_some_and(|p| p.span.file == front.file)
            });
        if broken || !bytes.windows(3).any(|w| w == b"///") {
            continue;
        }
        let Some(unit) = crate::doc::unit_of(front.file, &front.root, sources) else {
            continue;
        };
        // The units it uses, directly or through others
        let mut seen: Vec<usize> = Vec::new();
        let used = |file: FileId| {
            let found = units.found.get(&file).into_iter().flatten();
            found.filter_map(|(_, f)| match f {
                Found::Unit(i) => Some(*i),
                Found::Broken => None,
            })
        };
        let mut next: Vec<usize> = used(front.file).collect();
        // Every file sees `System` without a `uses`
        next.extend(units.stdlib_by_name.get("system"));
        while let Some(i) = next.pop() {
            if !seen.contains(&i) {
                seen.push(i);
                next.extend(units.unit_dependencies(i));
            }
        }
        let analyzed: Vec<usize> = (0..state.units.len())
            .filter(|&k| {
                state.units[k].file == front.file
                    || seen.iter().any(|&i| units.entries[i].iface == Some(k))
            })
            .collect();
        let is_exception = |name: &str| {
            has_errors
                || state.declares_exception(front.file, &analyzed, name)
                // A type of the standard library in a part no code asks for was not analyzed
                || seen.iter().any(|&i| units.unread_part_declares(i, name))
                || units.unread_system_type(name)
        };
        crate::doc::check::check(&unit, front.file, bytes, &is_exception, sink);
    }
}

/// Where E3400 of a module too large points (`docs/spec/diagnostics.md` 4.8): the name in the
/// program's header, or else the first token that is not trivia (a script's first statement).
fn module_anchor(root: &SyntaxNode) -> TextRange {
    let tokens = |n: &SyntaxNode| {
        n.descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .collect::<Vec<_>>()
    };
    if let Some(header) = root
        .descendants()
        .find(|n| n.kind() == SyntaxKind::PROGRAM_HEADER)
        && let Some(name) = tokens(&header)
            .into_iter()
            .find(|t| t.kind() == SyntaxKind::IDENT)
    {
        return name.text_range();
    }
    tokens(root)
        .into_iter()
        .find(|t| !t.kind().is_trivia())
        .map_or_else(|| TextRange::empty(0.into()), |t| t.text_range())
}

/// The input of the analysis of a visited unit: the same for its declarations and for its bodies
/// analyzed later (`sema::analyze`, `sema::analyze_deferred`).
fn unit_input<'a>(
    e: &'a UnitEntry,
    uses: &'a [sema::UsesResolution],
    sources: &'a SourceMap,
    script_name: &'a str,
    has_root: bool,
    script_dependencies: &'a [String],
) -> sema::SemaInput<'a> {
    let fr = e.front.as_ref().expect("a visited unit was parsed");
    sema::SemaInput {
        file: fr.file,
        root: &fr.root,
        bytes: &sources.get(fr.file).bytes,
        directives: &fr.dir,
        script_name,
        uses,
        has_root,
        // A dependency's units look up names through their own package's dependencies.
        script_dependencies: if e.package.is_none() {
            script_dependencies
        } else {
            &[]
        },
        from_tests: e.in_tests,
        stdlib: e.stdlib.is_some(),
        extension: e.ext.map(|x| x.fingerprint),
        internal_extension: e.internal_extension,
        test: None,
        program_unit: e.program.as_ref().map(|_| e.name.as_str()),
    }
}

/// Adds to `table` the parts of `System` the parts of the standard library ask for in `asks`
/// (see [`TestSet::system_uses`]): an ask in the body of a routine counts for the part that
/// declares the routine, and one in the declarations of a file for its own file.
fn add_system_uses(units: &Units<'_>, asks: &[sema::SystemAsk], table: &mut SystemUsesTable) {
    let Some(system) = puy_stdlib::find("System") else {
        return;
    };
    for ask in asks {
        let Some(e) = units
            .entries
            .iter()
            .find(|e| e.front.as_ref().is_some_and(|f| f.file == ask.file))
        else {
            continue;
        };
        let Some(u) = e.stdlib else { continue };
        let part = ask.at.and_then(|at| {
            let mut end = 0u32;
            u.pieces_with(|k| e.parts[k as usize])
                .find(|p| {
                    end += p.end - p.start;
                    u32::from(at.start()) < end
                })
                .map(|p| p.part)
        });
        let name = match part {
            Some(k) if k != puy_stdlib::NO_PART => u.parts[k as usize].name.to_string(),
            _ => u.name.to_string(),
        };
        let Some(k) = puy_stdlib::system_part(&ask.name) else {
            continue;
        };
        let used = system.parts[k as usize].name;
        let used = used.strip_prefix("System/").unwrap_or(used);
        if name == system.parts[k as usize].name {
            continue;
        }
        table.entry(name).or_default().insert(used.to_string());
    }
}

/// The parts of `System` in `parts` and the parts whose names they write (`TInstant` writes
/// `TTimeSpan`): `System` is analysed as one file, so a part it reads must come with the parts
/// it names, as the parts of the other units do.
/// Adds to the names `written` the names the parts of `System` that `written` names (and the
/// parts those write) write: every file sees `System`, so a type of it written in a file brings
/// the names of its declarations (`TInstant.ToDateTime` writes `TDateTime`, whose helper is in a
/// part of `System.SysUtils`; `docs/spec/collections.md` 1.2).
fn add_system_refs(written: &mut HashSet<String>) {
    let Some(system) = puy_stdlib::find("System") else {
        return;
    };
    let named: Vec<u32> = (0..system.parts.len())
        .filter(|&k| system.parts[k].names.iter().any(|n| written.contains(*n)))
        .map(|k| u32::try_from(k).expect("System has fewer than 2^32 parts"))
        .collect();
    for k in with_referenced_system_parts(named) {
        written.extend(system.parts[k as usize].refs.iter().map(|r| r.to_string()));
    }
}

/// With the parts of `System` the parts in `parts` use besides the names they write
/// ([`puy_stdlib::SystemUses`]).
fn with_referenced_system_parts(mut parts: Vec<u32>) -> Vec<u32> {
    let Some(system) = puy_stdlib::find("System") else {
        return parts;
    };
    let mut i = 0;
    while i < parts.len() {
        let refs = system.parts[parts[i] as usize].refs;
        for (k, part) in system.parts.iter().enumerate() {
            let k = u32::try_from(k).expect("System has fewer than 2^32 parts");
            if !parts.contains(&k) && part.names.iter().any(|n| refs.contains(n)) {
                parts.push(k);
            }
        }
        for &k in puy_stdlib::system_parts_used(system, parts[i]) {
            if !parts.contains(&k) {
                parts.push(k);
            }
        }
        i += 1;
    }
    parts
}

fn resolutions_for(units: &Units<'_>, file: FileId) -> Vec<sema::UsesResolution> {
    units
        .found
        .get(&file)
        .map(|v| {
            v.iter()
                .map(|(range, f)| sema::UsesResolution {
                    range: *range,
                    target: match f {
                        Found::Unit(i) => match units.entries[*i].iface {
                            Some(k) => sema::UsesTarget::Unit(k),
                            None => sema::UsesTarget::Broken,
                        },
                        Found::Broken => sema::UsesTarget::Broken,
                    },
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The path of a file of the standard library in diagnostics and stack traces
/// (`docs/spec/collections.md` 1.2): `rel` is relative to the directory of the units.
fn stdlib_path(rel: &str) -> String {
    format!("<stdlib>/{rel}")
}

/// The path of the unit of an extension in diagnostics and stack traces
/// (`docs/spec/extensions.md` 1).
fn ext_path(unit: &str) -> String {
    format!("<ext>/{unit}.pas")
}

/// Adds the identifiers written in a file to `out`, as [`puy_stdlib::Part::names`] writes them:
/// lowercase, with `<` after one followed by `<` (`TArray<Byte>`). Words that are keywords are
/// added too (`docs/spec/collections.md` 1.2). The name of an attribute is added with
/// `Attribute` appended as well (the last part of a qualified name), as it may name the class
/// `XAttribute` (`docs/spec/attributes.md` 2).
fn add_identifiers(root: &SyntaxNode, out: &mut HashSet<String>) {
    each_identifier(root, |key, _| {
        out.insert(key);
    });
    for attr in root.descendants().filter_map(ast::Attribute::cast) {
        let last = attr.name().and_then(|q| {
            q.syntax()
                .descendants_with_tokens()
                .filter_map(|e| e.into_token())
                .filter(|t| t.kind() == SyntaxKind::IDENT)
                .last()
        });
        if let Some(key) = last.and_then(|t| identifier_key(t.text())) {
            out.insert(key + "attribute");
        }
    }
}

/// The key of an identifier token as parts are looked up by (`docs/spec/collections.md` 1.2):
/// lowercase, without a leading `&`. `None` if the token is not an identifier.
fn identifier_key(text: &str) -> Option<String> {
    let text = text.strip_prefix('&').unwrap_or(text);
    (text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
    .then(|| text.to_ascii_lowercase())
}

/// Calls `f` with the key of each identifier written in a file ([`add_identifiers`]) and the
/// position of the identifier, in order.
fn each_identifier(root: &SyntaxNode, mut f: impl FnMut(String, TextSize)) {
    let mut last: Option<(String, TextSize)> = None;
    for t in root
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
    {
        if t.kind().is_trivia() {
            continue;
        }
        if let Some((mut name, at)) = last.take() {
            if t.kind() == SyntaxKind::LT {
                name.push('<');
            }
            f(name, at);
        }
        if let Some(key) = identifier_key(t.text()) {
            last = Some((key, t.text_range().start()));
        }
    }
    if let Some((name, at)) = last {
        f(name, at);
    }
}

/// Moves the spans of the diagnostics in a joined file to the files they came from
/// ([`SourceMap::resolve`]).
fn resolve_spans(d: &mut Diagnostic, sources: &SourceMap) {
    for l in d.primary.iter_mut().chain(d.secondary.iter_mut()) {
        l.span = sources.resolve(l.span);
    }
    for e in d.fixes.iter_mut().flat_map(|f| f.edits.iter_mut()) {
        let s = sources.resolve(Span::new(e.file, e.range));
        (e.file, e.range) = (s.file, s.range);
    }
}

/// For each file, its rank in file order and, for an included file, the position of the `{$I}`
/// in the file it belongs to (`docs/spec/units.md` 8.1).
fn file_order(files: &[FileId], fronts: &[&Front]) -> HashMap<FileId, (u32, Option<TextSize>)> {
    let mut out = HashMap::new();
    for (rank, f) in files.iter().enumerate() {
        out.insert(*f, (rank as u32, None));
        if let Some(fr) = fronts.iter().find(|fr| fr.file == *f) {
            for (inc, pos) in &fr.dir.include_positions {
                out.insert(*inc, (rank as u32, Some(*pos)));
            }
        }
    }
    out
}

/// The ordering key of a diagnostic (`docs/spec/diagnostics.md` chapter 3, `docs/spec/units.md`
/// 8.1): file order, the position (an included file's diagnostics at its `{$I}`), stage, code.
#[allow(clippy::type_complexity)]
fn sort_key(
    d: &Diagnostic,
    order: &HashMap<FileId, (u32, Option<TextSize>)>,
) -> (u32, u32, u32, u32, Stage, Option<Code>) {
    match &d.primary {
        Some(l) => {
            let pos: u32 = l.span.range.start().into();
            match order.get(&l.span.file) {
                Some((rank, None)) => (rank + 1, pos, 0, 0, d.stage, d.code),
                Some((rank, Some(at))) => (rank + 1, (*at).into(), 1, pos, d.stage, d.code),
                // Files outside the order (`puy.toml`) come last
                None => (u32::MAX, l.span.file.0, 0, pos, d.stage, d.code),
            }
        }
        None => (0, 0, 0, 0, d.stage, d.code),
    }
}

/// Applies the `{$WARN}` state (OFF removes, ERROR promotes) and adds the `disable with` `notes`.
fn apply_warn_states(sink: &mut DiagnosticSink, fronts: &[&Front]) {
    let mut kept: Vec<Diagnostic> = Vec::new();
    for mut d in std::mem::take(sink).into_vec() {
        let Some(code @ Code::W(_)) = d.code else {
            kept.push(d);
            continue;
        };
        if !matches!(d.severity, Severity::Warning | Severity::Note) {
            kept.push(d);
            continue;
        }
        // The switch table is looked up by position in the file the warning belongs to (a warning
        // inside an included file uses the state at the including `{$I}`; `directives.md` chapter 5).
        // A warning in a file that is not a source (`puy.toml`) has the state of `[warnings]`,
        // which `{$WARN}` does not change
        let mut outside = false;
        let state = match &d.primary {
            Some(p) => {
                let f = p.span.file;
                if let Some(fr) = fronts.iter().find(|fr| fr.file == f) {
                    fr.dir.switches.at(p.span.range.start()).warn_state(code)
                } else if let Some((fr, pos)) = fronts.iter().find_map(|fr| {
                    fr.dir
                        .include_positions
                        .iter()
                        .find(|(i, _)| *i == f)
                        .map(|(_, pos)| (fr, *pos))
                }) {
                    fr.dir.switches.at(pos).warn_state(code)
                } else {
                    outside = true;
                    fronts[0].dir.switches.at(0.into()).warn_state(code)
                }
            }
            None => fronts[0].dir.switches.at(0.into()).warn_state(code),
        };
        match state {
            WarnState::Off => continue,
            WarnState::Error => {
                d.severity = Severity::Error;
            }
            WarnState::On => {
                // A warning outside the sources says itself how to turn it off in `[warnings]`;
                // so do the CLI's warnings on `resources` (W0039 on the inline metadata at the
                // start of the source, before any `{$WARN}`; W0037 on the files of `overrides/`,
                // without a place) and on the translations (W0045, without a place when a file
                // cannot be read)
                let cli = d.stage == Stage::Driver && matches!(d.code, Some(Code::W(37 | 39 | 45)));
                if let Some(name) = codes::warning_name(code)
                    && !outside
                    && !cli
                {
                    d.notes.push(format!("disable with `{{$WARN {name} OFF}}`"));
                }
            }
        }
        kept.push(d);
    }
    sink.extend_raw(kept);
}

/// The options of the crate's tests: those of a runtime, which registers the standard library's
/// extensions (`docs/design/extensions.md` 3.12).
#[cfg(test)]
pub(crate) fn test_options() -> CompileOptions {
    CompileOptions {
        extensions: puy_stdlib_ext::extensions(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A script's program name is its file name without the extension, when that is an
    // identifier; a name that is not (a keyword, a hyphen, a leading dot) gives none.
    #[test]
    fn script_name_from_the_file_name() {
        for (idx, (path, name)) in [
            ("hello.pas", Some("hello")),
            ("dir/sub/Main.pas", Some("Main")),
            ("dir\\win.pas", Some("win")),
            ("C:hello.pas", Some("hello")),
            ("noext", Some("noext")),
            ("a.b.pas", None),
            ("my-app.pas", None),
            ("begin.pas", None),
            (".pas", None),
            ("dir/", None),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(script_name_of(path).as_deref(), name, "{idx}");
        }
    }

    /// A unit of the standard library `S` kept in its own file and three included files, as
    /// `puy-stdlib` makes it, with `a` as the first included file (`TA`) and `TB.Create` in the
    /// section `vis`.
    fn split_unit(a: &'static str, vis: &str) -> puy_stdlib::Unit {
        const OWN: [&str; 3] = [
            "unit S;\ninterface\ntype\n",
            "{$I S/A.inc}\n{$I S/B.inc}\nimplementation\n",
            "{$I S/BI.inc}\nend.\n",
        ];
        let own: &'static str = Box::leak(OWN.concat().into_boxed_str());
        let files = Box::leak(Box::new([
            puy_stdlib::File {
                path: "S.pas",
                text: puy_stdlib::Text::Plain(own),
            },
            puy_stdlib::File {
                path: "S/A.inc",
                text: puy_stdlib::Text::Plain(a),
            },
            puy_stdlib::File {
                path: "S/B.inc",
                text: puy_stdlib::Text::Plain(Box::leak(
                    format!("  TB = class\n  {vis}\n    constructor Create;\n  end;\n")
                        .into_boxed_str(),
                )),
            },
            puy_stdlib::File {
                path: "S/BI.inc",
                text: puy_stdlib::Text::Plain("constructor TB.Create;\nbegin\nend;\n"),
            },
        ]));
        let whole = |file: u32| puy_stdlib::Piece {
            file,
            start: 0,
            end: files[file as usize].text().len() as u32,
            part: puy_stdlib::NO_PART,
        };
        // The own file without its `{$I}` lines
        let head = OWN[0].len() as u32;
        let a_line = "{$I S/A.inc}\n".len() as u32;
        let b_line = "{$I S/B.inc}\n".len() as u32;
        let impl_end = head + a_line + b_line + "implementation\n".len() as u32;
        let bi_line = "{$I S/BI.inc}\n".len() as u32;
        let pieces = Box::leak(Box::new([
            puy_stdlib::Piece {
                file: 0,
                start: 0,
                end: head,
                part: puy_stdlib::NO_PART,
            },
            whole(1),
            whole(2),
            puy_stdlib::Piece {
                file: 0,
                start: head + a_line + b_line,
                end: impl_end,
                part: puy_stdlib::NO_PART,
            },
            whole(3),
            puy_stdlib::Piece {
                file: 0,
                start: impl_end + bi_line,
                end: own.len() as u32,
                part: puy_stdlib::NO_PART,
            },
        ]));
        puy_stdlib::Unit {
            name: "S",
            files,
            pieces,
            parts: &[],
        }
    }

    // A unit of the standard library kept in several files shows each file's own path and lines
    // in diagnostics, so that a change to one file does not move the lines of another
    // (`docs/spec/collections.md` 1.2).
    #[test]
    fn included_stdlib_files_keep_their_own_lines_in_diagnostics() {
        let src = "program P;\nuses S;\nvar X: TB;\nbegin\n  X := TB.Create;\nend.\n";
        for (i, a) in [
            "  TA = class\n  end;\n",
            "  TA = class\n    // more\n  end;\n",
        ]
        .into_iter()
        .enumerate()
        {
            let out = compile_with_stdlib(
                "p.pas",
                src.as_bytes().to_vec(),
                &mut crate::source::MemorySourceProvider::new(),
                &CompileOptions::default(),
                &[split_unit(a, "private")],
            );
            let shown: Vec<String> = out
                .diagnostics
                .iter()
                .map(|d| crate::diagnostics::render::render_diagnostic(d, &out.sources))
                .collect();
            assert_eq!(
                shown,
                [
                    "error[E0743]: `Create` is private to `TB`\n  --> p.pas:5:8\n   |\n 5 |   X := TB.Create;\n   |        ^^^^^^^^^\n  ::: <stdlib>/S/B.inc:3:17\n 3 |     constructor Create;\n   |                 ------ declared here"
                ],
                "{i}"
            );
        }
    }

    // The line table of a function of an included file holds that file's lines, and the
    // function names the file past the units' (`docs/spec/bytecode.md` 3.2).
    #[test]
    fn included_stdlib_files_keep_their_own_lines_in_line_tables() {
        let src = "program P;\nuses S;\nbegin\n  TB.Create.Free;\nend.\n";
        let unit = split_unit("  TA = class\n  end;\n", "public");
        let out = compile_with_stdlib(
            "p.pas",
            src.as_bytes().to_vec(),
            &mut crate::source::MemorySourceProvider::new(),
            &CompileOptions::default(),
            &[unit],
        );
        let m = out.stages.module.expect("a module");
        let f = m
            .funcs
            .iter()
            .find(|f| f.name == "S.TB.Create")
            .expect("the constructor");
        assert_eq!(m.file_path(f.file), Some("<stdlib>/S/BI.inc"));
        assert_eq!(f.lines.first(), Some(&(0, 3)));
    }

    // A change to the `class var`s of a type of the standard library the program does not use
    // does not move the program's global variables (`docs/spec/units.md` 6.2, 8.3). A unit test,
    // as a dump case of a real unit of the standard library would change with every change to it.
    #[test]
    fn unused_stdlib_class_vars_do_not_move_globals() {
        let src = "program P;\nuses S;\nvar X: TB;\nbegin\n  X := TB.Create;\n  X.Free;\nend.\n";
        for (i, a) in [
            "  TA = class\n  end;\n",
            "  TA = class\n    class var F: Integer;\n  end;\n",
            "  TA = class\n    class var F: Integer;\n    class var G: string;\n  end;\n",
        ]
        .into_iter()
        .enumerate()
        {
            let out = compile_with_stdlib(
                "p.pas",
                src.as_bytes().to_vec(),
                &mut crate::source::MemorySourceProvider::new(),
                &CompileOptions::default(),
                &[split_unit(a, "public")],
            );
            let m = out.stages.module.expect("a module");
            let globals: Vec<&str> = m.globals.iter().map(|g| g.name.as_str()).collect();
            assert_eq!(globals, ["X"], "{i}");
        }
    }

    /// A unit of the standard library `D` whose record `TR` has methods whose bodies are wrong
    /// (`Bad*` give a string to an integer) or call each other (`Calls` calls `Chain`, which calls
    /// `BadLate`), and whose class `TC` has a virtual method with a wrong body.
    const PUT_OFF_STD: puy_stdlib::Unit = puy_stdlib::Unit {
        name: "D",
        files: &[puy_stdlib::File {
            path: "D.pas",
            text: puy_stdlib::Text::Plain(
                "unit D;
interface
type
  TR = record
    X: Integer;
    function Good: Integer;
    function BadUnused: Integer;
    function Calls: Integer;
    function Chain: Integer;
    function BadLate: Integer;
  end;
  TC = class
    function Virt: Integer; virtual;
    function BadStatic: Integer;
  end;
implementation
function TR.Good: Integer;
begin
  Result := X;
end;
function TR.BadUnused: Integer;
begin
  Result := 'unused';
end;
function TR.Calls: Integer;
begin
  Result := Chain;
end;
function TR.Chain: Integer;
begin
  Result := BadLate;
end;
function TR.BadLate: Integer;
begin
  Result := 'late';
end;
function TC.Virt: Integer;
begin
  Result := 'virtual';
end;
function TC.BadStatic: Integer;
begin
  Result := 'static';
end;
end.
",
            ),
        }],
        pieces: &[],
        parts: &[],
    };

    /// The errors of compiling `src` with [`PUT_OFF_STD`], as `line: message`.
    fn put_off_errors(src: &str) -> Vec<String> {
        let out = compile_with_stdlib(
            "p.pas",
            src.as_bytes().to_vec(),
            &mut crate::source::MemorySourceProvider::new(),
            &test_options(),
            &[PUT_OFF_STD],
        );
        out.diagnostics
            .iter()
            .filter(|d| d.is_error())
            .map(|d| {
                let line = d.primary.as_ref().map_or(0, |p| {
                    let f = out.sources.get(p.span.file);
                    f.bytes[..u32::from(p.span.range.start()) as usize]
                        .iter()
                        .filter(|b| **b == b'\n')
                        .count()
                        + 1
                });
                format!("{line}: {}", d.message)
            })
            .collect()
    }

    // The body of a method of a standard library type no analyzed body uses is not analyzed, nor
    // has it a function (`docs/spec/units.md` 6.1): its error does not show, nor does that of the
    // virtual method of a class the program does not reach.
    #[test]
    fn unused_stdlib_method_bodies_are_not_analyzed() {
        let src = "program P;\nuses D;\nvar R: TR;\nbegin\n  R.X := 1;\n  WriteLn(R.Good);\nend.\n";
        assert_eq!(put_off_errors(src), Vec::<String>::new());
    }

    // The virtual methods of a standard library class the program makes an instance of are
    // analyzed through its table, and not its static methods (`docs/spec/units.md` 6.1).
    #[test]
    fn virtual_method_bodies_of_a_created_stdlib_class_are_analyzed() {
        let src = "program P;\nuses D;\nvar C: TC;\nbegin\n  C := TC.Create;\nend.\n";
        assert_eq!(
            put_off_errors(src),
            vec!["39: type mismatch: expected `Integer`, found `string`".to_string()]
        );
    }

    // A class named only as a class reference or in `is` is reached too: an instance may be made
    // from the reference (`docs/spec/units.md` 6.1).
    #[test]
    fn virtual_method_bodies_of_a_named_stdlib_class_are_analyzed() {
        for (idx, stmt) in ["WriteLn(TC.ClassName)", "WriteLn(TObject.Create is TC)"]
            .iter()
            .enumerate()
        {
            let src = format!("program P;\nuses D;\nbegin\n  {stmt};\nend.\n");
            assert_eq!(
                put_off_errors(&src),
                vec!["39: type mismatch: expected `Integer`, found `string`".to_string()],
                "{idx}"
            );
        }
    }

    // A body analyzed late analyzes the bodies it uses in turn (`Calls` → `Chain` → `BadLate`);
    // the unused `BadUnused` and `BadStatic` stay unanalyzed (`docs/spec/units.md` 6.1).
    #[test]
    fn stdlib_method_bodies_used_by_late_bodies_are_analyzed() {
        let src = "program P;\nuses D;\nvar R: TR;\nbegin\n  WriteLn(R.Calls);\nend.\n";
        assert_eq!(
            put_off_errors(src),
            vec!["35: type mismatch: expected `Integer`, found `string`".to_string()]
        );
    }

    // A standard library type given as a type argument has all its method bodies analyzed: the
    // instantiations' bodies that may use them are made after the analysis
    // (`docs/spec/units.md` 6.1).
    #[test]
    fn stdlib_type_as_type_argument_analyzes_all_its_bodies() {
        let src = "program P;\nuses D;\ntype\n  TBox<T> = record\n    V: T;\n  end;\n\
                   var B: TBox<TR>;\nbegin\n  B.V.X := 1;\nend.\n";
        assert_eq!(
            put_off_errors(src),
            vec![
                "23: type mismatch: expected `Integer`, found `string`".to_string(),
                "35: type mismatch: expected `Integer`, found `string`".to_string(),
            ]
        );
    }

    // A standard library class whose `LessThan` gives the default order of its descendants
    // (`docs/spec/collections.md` 10.2): a user's descendant given as a type argument has the
    // ancestor's bodies analyzed, as `<cmp:…>`, made after the analysis, calls the ancestor's
    // operator (`docs/spec/units.md` 6.1).
    #[test]
    fn stdlib_ancestor_operators_of_type_arguments_are_analyzed() {
        const ORDER_STD: puy_stdlib::Unit = puy_stdlib::Unit {
            name: "O",
            files: &[puy_stdlib::File {
                path: "O.pas",
                text: puy_stdlib::Text::Plain(
                    "unit O;
interface
type
  TA = class(TRefObject)
    N: Integer;
    class operator LessThan(const A, B: TA): Boolean;
  end;
implementation
class operator TA.LessThan(const A, B: TA): Boolean;
begin
  Result := A.N < B.N;
end;
end.
",
                ),
            }],
            pieces: &[],
            parts: &[],
        };
        let src = "program P;\nuses O, System.Generics.Collections;\ntype\n  TMine = class(TA)\n  end;\n\
                   var\n  L: TList<TMine>;\n  M: TMine;\n  I: Integer;\nbegin\n  L := TList<TMine>.Create;\n\
                   for I := 3 downto 1 do\n  begin\n    M := TMine.Create;\n    M.N := I;\n    L.Add(M);\n  end;\n\
                   L.Sort;\n  for M in L do\n    Write(M.N);\n  WriteLn;\n  L.Free;\nend.\n";
        let out = compile_with_stdlib(
            "p.pas",
            src.as_bytes().to_vec(),
            &mut crate::source::MemorySourceProvider::new(),
            &test_options(),
            &[ORDER_STD],
        );
        let errors: Vec<&str> = out
            .diagnostics
            .iter()
            .filter(|d| d.is_error())
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(errors, Vec::<&str>::new());
        let m = out.stages.module.expect("a module");
        assert!(
            m.funcs.iter().any(|f| f.name == "O.TA.LessThan"),
            "the ancestor's operator has a function"
        );
    }

    // The path to the root keeps the passed directory and goes up past it with `../`
    // (`docs/spec/units.md` 8.2).
    /// The parts of the units of the standard library read by a compilation, by their names
    /// (`System/TStringHelper`), sorted.
    fn parts_read(out: &CompileOutput) -> Vec<String> {
        let mut parts: Vec<String> = Vec::new();
        for f in out.sources.files() {
            if let Some((dir, file)) = f
                .path
                .strip_prefix("<stdlib>/")
                .and_then(|rest| rest.rsplit_once('/'))
            {
                let part = format!("{dir}/{}", file.split('.').next().expect("a file name"));
                if !parts.contains(&part) {
                    parts.push(part);
                }
            }
        }
        parts.sort();
        parts
    }

    // The part of `System` written in Pascal is read only for the helper members and exports
    // a program uses (`docs/spec/stdlib/System/README.md`). The compiler's source list records
    // exactly which parts were read.
    #[test]
    fn system_part_read_only_when_asked_for() {
        let helper = "type TH = record helper for string\n  function Shout: string;\nend;\n\
                      function TH.Shout: string; begin Result := Self; end;\n";
        for (idx, (src, read)) in [
            ("var S := 'ab';\nWriteLn(S.Length);".to_string(), &[][..]),
            (format!("{helper}var S := 'ab';\nWriteLn(S.Shout);"), &[]),
            ("var I := 1;\nWriteLn(I.ToString);".to_string(), &[]),
            (
                "var S := 'ab';\nWriteLn(S.Trim);".to_string(),
                &["System/TStringHelper"],
            ),
            (
                "WriteLn(TStringHelper.Join(',', ['a']));".to_string(),
                &["System/TStringHelper"],
            ),
            (
                "var S := 'ab';\nWriteLn(S.GetChars(0));".to_string(),
                &["System/TStringHelper"],
            ),
            (
                "var I := 1;\nWriteLn(I.ToHexString);".to_string(),
                &["System/IntegerHelpers"],
            ),
            // A type of `System` reads its files where it is named, unless the program declares
            // its own, and with them the parts of the names they write (`TInstant`'s operators
            // write `TTimeSpan`; `docs/spec/stdlib/System/README.md` 2)
            (
                "WriteLn(TInstant.FromUnixSeconds(1).ToString);".to_string(),
                &["System/TInstant", "System/TTimeSpan"],
            ),
            // The distinct types of dates are built into the compiler: naming them reads no
            // part of `System` (`docs/spec/types.md` 8.4)
            (
                "var D: TDateTime := 1.5;\nvar E: System.TDate := D;\nWriteLn(D + E:0:1);"
                    .to_string(),
                &[],
            ),
            (
                "WriteLn(TTimeSpan.FromSeconds(1).ToString);".to_string(),
                &["System/TTimeSpan"],
            ),
            (
                "type TInstant = Integer;\nvar T: TInstant := 1;\nWriteLn(T);".to_string(),
                &[],
            ),
            (
                "ReportMemoryLeaksOnShutdown := True;".to_string(),
                &["System/ReportMemoryLeaksOnShutdown"],
            ),
            (
                "var ReportMemoryLeaksOnShutdown := True;\nWriteLn(ReportMemoryLeaksOnShutdown);"
                    .to_string(),
                &[],
            ),
            (
                "var S := 'ab';\nvar C := 'a';\nWriteLn(S.Trim, C.IsDigit);".to_string(),
                &["System/TCharHelper", "System/TStringHelper"],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let out = compile(
                "p.pas",
                src.into_bytes(),
                &mut crate::source::MemorySourceProvider::new(),
                &test_options(),
            );
            let system = out
                .sources
                .files()
                .iter()
                .any(|f| f.path == "<stdlib>/System.pas");
            assert_eq!(system, !read.is_empty(), "{idx}");
            assert_eq!(parts_read(&out), read, "{idx}");
        }
    }

    // A program whose units of the standard library ask for parts of `System` (`TInstant`,
    // `Int64.TryParse` in `System.JSON`, `C.IsDigit` in `System.Character`) is not analyzed
    // again for them: the table reads those parts from the start
    // (`docs/spec/stdlib/System/README.md` 2).
    #[test]
    fn stdlib_system_parts_read_before_the_analysis() {
        let src = "program P;\nuses Puy.Json;\ntype\n  TP = record\n    X: Integer;\n  end;\n\
                   var\n  P: TP;\nbegin\n  P.X := 1;\n  WriteLn(TJson.Serialize<TP>(P));\nend.\n";
        let reruns = Cell::new(0);
        let out = compile_inner(
            "p.pas",
            src.as_bytes().to_vec(),
            &mut crate::source::MemorySourceProvider::new(),
            &test_options(),
            &[],
            &TestSet {
                system_reruns: Some(&reruns),
                ..TestSet::default()
            },
        );
        assert!(out.module.is_some(), "{:?}", out.diagnostics);
        assert_eq!(reruns.get(), 0);
        let read = parts_read(&out);
        for part in [
            "System/IntegerHelpers",
            "System/TCharHelper",
            "System/TInstant",
        ] {
            assert!(read.iter().any(|p| p == part), "{part}");
        }
    }

    /// The public units of the standard library compiled together, every body analyzed, with
    /// what they ask `System` for ([`TestSet::system_uses`]).
    fn whole_stdlib() -> (CompileOutput, SystemUsesTable) {
        let names: Vec<&str> = puy_stdlib::UNITS
            .iter()
            .map(|u| u.name)
            // An internal unit is read through the unit that uses it (E2508 by name)
            .filter(|n| !n.eq_ignore_ascii_case("System") && !puy_stdlib::is_internal_name(n))
            .collect();
        let src = format!("program P;\nuses {};\nbegin\nend.\n", names.join(", "));
        let table = RefCell::new(SystemUsesTable::new());
        let out = compile_inner(
            "p.pas",
            src.into_bytes(),
            &mut crate::source::MemorySourceProvider::new(),
            &test_options(),
            &[],
            &TestSet {
                system_uses: Some(&table),
                ..TestSet::default()
            },
        );
        let errors: Vec<String> = out
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| format!("{:?} {}", d.code, d.message))
            .collect();
        assert_eq!(errors, Vec::<String>::new());
        (out, table.into_inner())
    }

    // No method of a `record helper` of the standard library writes `Self`, directly or through
    // another method: a nested routine may call one on a variable its enclosing routine uses as
    // a loop variable (`docs/spec/semantics.md` 4.9, `Sema::receiver_of`)
    #[test]
    fn stdlib_helpers_do_not_write_self() {
        use crate::sema::hir::{CallArg, Expr, ExprKind, Place, Routine, RoutineId, VarKind};
        use crate::sema::hirwalk::{HirVisit, walk_routine};
        use crate::sema::types::{Ty, TypeKind};

        /// The places of a method that start at its `Self`, and the methods called on one.
        struct Uses {
            this: usize,
            places: usize,
            calls: Vec<RoutineId>,
        }
        impl HirVisit for Uses {
            fn ty(&mut self, _t: &mut Ty) {}
            fn place(&mut self, p: &mut Place) {
                if matches!(p, Place::Var(v, _) if v.0 as usize == self.this) {
                    self.places += 1;
                }
            }
            fn expr(&mut self, e: &mut Expr) {
                if let ExprKind::Call { routine, args, .. } = &e.kind
                    && let Some(CallArg::Ref { place, .. }) = args.first()
                {
                    let mut root = place;
                    while let Place::Field { base, .. } | Place::Elem { base, .. } = root {
                        root = base;
                    }
                    if matches!(root, Place::Var(v, _) if v.0 as usize == self.this) {
                        self.calls.push(*routine);
                    }
                }
            }
        }

        /// The names of the methods called from `id` on its `Self` that write it another way
        /// than by calling a method on it.
        fn writers(routines: &[Routine], id: RoutineId, seen: &mut Vec<RoutineId>) -> Vec<String> {
            if seen.contains(&id) {
                return Vec::new();
            }
            seen.push(id);
            let mut r = routines[id.0 as usize].clone();
            // The callee of a place passed as a plain `var` argument has no `Self`
            let Some(this) = r.vars.iter().position(|v| v.kind == VarKind::RecordSelf) else {
                return vec![r.name];
            };
            let mut uses = Uses {
                this,
                places: 0,
                calls: Vec::new(),
            };
            walk_routine(&mut r, &mut uses);
            let mut out = Vec::new();
            if uses.places > uses.calls.len() || r.vars[this].written_by_nested.is_some() {
                out.push(r.name);
            }
            for c in uses.calls {
                out.extend(writers(routines, c, seen));
            }
            out
        }

        let (out, _) = whole_stdlib();
        let hir = out.stages.hir.expect("the standard library compiles");
        let mut checked = Vec::new();
        for def in &hir.types.defs {
            let TypeKind::Helper {
                is_class: false,
                methods,
                ..
            } = &def.kind
            else {
                continue;
            };
            let helper = def.name.as_deref().unwrap_or_default();
            for m in methods {
                let id = m
                    .routine
                    .unwrap_or_else(|| panic!("{helper}.{} has no routine", m.name));
                let routine = &hir.routines[id.0 as usize];
                // Its body is Rust, which this test cannot check
                assert!(!routine.native, "{helper}.{} is native", m.name);
                let vars = &routine.vars;
                if !vars.iter().any(|v| v.kind == VarKind::RecordSelf) {
                    continue;
                }
                let name = format!("{helper}.{}", m.name);
                let found = writers(&hir.routines, id, &mut Vec::new());
                assert_eq!(found, Vec::<String>::new(), "{name}");
                checked.push(name);
            }
        }
        for method in [
            "TStringHelper.ToUpper",
            "TIntegerHelper.ToHexString",
            "TDateTimeHelper.ToString",
            "TInstantZoneHelper.ToLocal",
        ] {
            assert!(checked.iter().any(|c| c == method), "{method}: {checked:?}");
        }
    }

    // The table of the parts of `System` each part of the standard library uses
    // (`puy-stdlib/system-uses.txt`) is what the analysis of all of them asks for, every body
    // analyzed (`docs/spec/stdlib/System/README.md` 2). `PUY_UPDATE_GOLDEN=1` writes it again.
    #[test]
    fn system_uses_table() {
        let (_, table) = whole_stdlib();
        // Embedded, as the tests also run where files cannot be read (`wasm32-wasip2`)
        // The line ends are compared as `\n` (a checkout on Windows may write `\r\n`)
        let old = include_str!("../../puy-stdlib/system-uses.txt").replace("\r\n", "\n");
        let head: String = old
            .lines()
            .take_while(|l| l.starts_with("//"))
            .map(|l| format!("{l}\n"))
            .collect();
        let mut new = head;
        for (part, used) in table {
            let used: Vec<String> = used.into_iter().collect();
            new.push_str(&format!("{part}: {}\n", used.join(" ")));
        }
        if std::env::var_os("PUY_UPDATE_GOLDEN").is_some() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../puy-stdlib/system-uses.txt");
            std::fs::write(path, &new).expect("the table can be written");
        } else {
            assert_eq!(
                old, new,
                "system-uses.txt is not what the analysis asks for: run \
                 `PUY_UPDATE_GOLDEN=1 cargo test -p puy-core system_uses_table`"
            );
        }
    }

    // A unit of the standard library reads only the parts whose names the program writes, and
    // the parts those write (`docs/spec/collections.md` 1.2): not for a name of the built-in
    // table (`IntToStr`), a name the unit's extension declares too (`CreateDir` in
    // `System.SysUtils.Native`), or `TArray<T>` (the dynamic array, not the class `TArray`). The
    // routines of dates read neither the helper of `TDateTime` nor `TTimeSpan`, though their part
    // writes `TDateTime`; a program that writes `TDateTime` reads the helper and with it
    // `TTimeSpan`.
    #[test]
    fn stdlib_parts_read_only_for_names_used() {
        for (idx, (uses, body, read)) in [
            ("System.SysUtils", "WriteLn(IntToStr(1));", &[][..]),
            (
                "System.SysUtils",
                "WriteLn(DateToStr(EncodeDate(2026, 1, 2)));",
                &["System.SysUtils/DateTime"],
            ),
            (
                "System.SysUtils",
                "var D: TDateTime; begin D := 1; WriteLn(D);",
                &[
                    "System.SysUtils/DateTime",
                    "System.SysUtils/TDateTimeHelper",
                    "System/TTimeSpan",
                ],
            ),
            (
                "System.SysUtils",
                "WriteLn(Length(TEncoding.UTF8.GetBytes('a')));",
                &["System.SysUtils/TEncoding"],
            ),
            (
                "System.SysUtils",
                "WriteLn(ExtractFileName('a/b'));",
                &["System.SysUtils/Files", "System.SysUtils/TOSVersion"],
            ),
            ("System.Generics.Collections", "WriteLn(1);", &[]),
            (
                "System.Generics.Collections",
                "var A: TArray<Integer>; begin WriteLn(Length(A));",
                &[],
            ),
            (
                "System.Generics.Collections",
                "var D: TDictionary<Integer, Integer>; begin D := nil; WriteLn(D = nil);",
                &[
                    "System.Generics.Collections/Common",
                    "System.Generics.Collections/Dictionary",
                ],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let body = if body.starts_with("var ") {
                format!("{body}\nend.\n")
            } else {
                format!("begin\n  {body}\nend.\n")
            };
            let src = format!("program P;\nuses {uses};\n{body}");
            let out = compile(
                "p.pas",
                src.into_bytes(),
                &mut crate::source::MemorySourceProvider::new(),
                &test_options(),
            );
            let errors: Vec<&Diagnostic> = out
                .diagnostics
                .iter()
                .filter(|d| d.severity == crate::diagnostics::Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{idx}: {errors:?}");
            assert_eq!(parts_read(&out), read, "{idx}");
        }
    }

    // The table of the members of the helpers of `System`, which the build of `puy-stdlib` makes
    // from the source line by line, lists every method, property and constant the analysis finds
    // in them: a member missing from the table could not be reached.
    #[test]
    fn system_helper_table_matches_the_analysis() {
        // A use of one member of each helper and of each other export reads every file of `System`
        let src: String = puy_stdlib::SYSTEM_HELPER_MEMBERS
            .iter()
            .map(|h| format!("WriteLn({}.{});\n", h.helper, h.members[0]))
            .chain(
                puy_stdlib::SYSTEM_EXPORTS
                    .iter()
                    .map(|(name, _)| format!("WriteLn(SizeOf({name}));\n")),
            )
            .collect();
        let out = compile(
            "p.pas",
            src.into_bytes(),
            &mut crate::source::MemorySourceProvider::new(),
            &test_options(),
        );
        let system = puy_stdlib::find("System").expect("the unit System");
        assert_eq!(parts_read(&out).len(), system.parts.len());
        let types = &out
            .stages
            .hir
            .as_ref()
            .expect("the program was analyzed")
            .types;
        for h in puy_stdlib::SYSTEM_HELPER_MEMBERS {
            let id = (0..types.defs.len() as u32)
                .map(crate::sema::types::TypeId)
                .find(|&id| types.get(id).name.as_deref() == Some(h.helper))
                .expect("a helper of the table is a built-in helper");
            let mut found: Vec<&str> = types
                .class_methods(id)
                .iter()
                .map(|m| m.name.as_str())
                .chain(types.class_properties(id).iter().map(|p| p.name.as_str()))
                .chain(
                    types
                        .class_statics(id)
                        .iter()
                        .filter(|s| matches!(s.kind, crate::sema::types::StaticKind::Const(..)))
                        .map(|s| s.name.as_str()),
                )
                .collect();
            found.sort_unstable();
            found.dedup();
            let mut table: Vec<&str> = h.members.to_vec();
            table.sort_unstable();
            assert_eq!(found, table, "{}", h.helper);
        }
    }

    // The names of the parts of the units of the standard library, which the build of
    // `puy-stdlib` reads from the sources line by line, are the names the parser finds declared
    // at the top level of each part's files: a name missing from the table would leave a part
    // unread where a program uses it (`docs/spec/collections.md` 1.2). The public index for E0700
    // similarly follows the parser, with `<` keys for generic declarations and no scoped enum
    // values or implementation names.
    #[test]
    fn part_names_match_the_parser() {
        use SyntaxKind::*;
        fn idents(n: &SyntaxNode) -> impl Iterator<Item = String> + '_ {
            n.children_with_tokens()
                .filter_map(|e| e.into_token())
                .filter(|t| t.kind() == IDENT)
                .map(|t| t.text().to_ascii_lowercase())
        }
        // The first identifier after the keyword `for` (the type a helper is for)
        fn helper_target(helper: &SyntaxNode) -> Option<String> {
            helper
                .descendants_with_tokens()
                .filter_map(|e| e.into_token())
                .skip_while(|t| t.kind() != FOR_KW)
                .find(|t| t.kind() == IDENT)
                .map(|t| t.text().to_ascii_lowercase())
        }
        let fronts: Vec<_> = puy_stdlib::UNITS
            .iter()
            .map(|unit| {
                let mut sources = SourceMap::new();
                let file = sources.add(SourceFile::new(
                    unit.name,
                    unit.source().into_owned().into_bytes(),
                ));
                let mut sink = DiagnosticSink::new();
                let fr = front(
                    file,
                    &mut sources,
                    &mut crate::source::MemorySourceProvider::new(),
                    &BuildConfig::default(),
                    &mut sink,
                );
                assert!(!sink.has_errors(), "{}", unit.name);
                fr
            })
            .collect();
        // The distinct types of all units, `(name, the type it is declared from)`: a part that
        // declares a helper outside `System` is read for the names of the type the helper is for
        // and of the distinct types declared from it (`docs/spec/collections.md` 1.2); the
        // compiler declares `TDate` and `TTime` from `TDateTime` (`docs/spec/types.md` 8.4)
        let [date, others @ ..] = puy_stdlib::DATE_TYPE_NAMES;
        let mut distinct: Vec<(String, String)> = others
            .iter()
            .map(|n| (n.to_ascii_lowercase(), date.to_ascii_lowercase()))
            .collect();
        for fr in &fronts {
            for t in fr.root.descendants().filter(|n| n.kind() == TYPE_DECL) {
                let Some(d) = t.children().find(|n| n.kind() == DISTINCT_TYPE) else {
                    continue;
                };
                let base = d
                    .descendants_with_tokens()
                    .filter_map(|e| e.into_token())
                    .find(|t| t.kind() == IDENT)
                    .expect("a base type");
                distinct.push((
                    idents(&t).next().expect("a type name"),
                    base.text().to_ascii_lowercase(),
                ));
            }
        }
        for (unit, fr) in puy_stdlib::UNITS.iter().zip(&fronts) {
            // The part of each byte of the joined source
            let mut ends: Vec<(u32, u32)> = Vec::new();
            let mut at = 0;
            for p in unit.pieces {
                at += p.end - p.start;
                ends.push((at, p.part));
            }
            let part_at = |pos: u32| {
                ends.iter()
                    .find(|(end, _)| pos < *end)
                    .map(|(_, k)| *k)
                    .expect("a position in the source")
            };
            let mut found: Vec<Vec<String>> = vec![Vec::new(); unit.parts.len()];
            // The types of the helpers each part declares, which the other parts of the unit do
            // not read it by (`docs/spec/collections.md` 1.2)
            let mut helper_types: Vec<Vec<String>> = vec![Vec::new(); unit.parts.len()];
            let mut public = std::collections::BTreeSet::new();
            let sections = fr
                .root
                .descendants()
                .filter(|n| matches!(n.kind(), INTERFACE_SECTION | IMPLEMENTATION_SECTION));
            for (is_public, decl) in sections.flat_map(|s| {
                let is_public = s.kind() == INTERFACE_SECTION;
                s.children().map(move |decl| (is_public, decl))
            }) {
                let mut targets_here: Vec<String> = Vec::new();
                let mut keys: Vec<String> = Vec::new();
                let both = |n: String, keys: &mut Vec<String>| {
                    keys.push(format!("{n}<"));
                    keys.push(n);
                };
                match decl.kind() {
                    TYPE_SECTION => {
                        for t in decl.children().filter(|n| n.kind() == TYPE_DECL) {
                            let name = idents(&t).next().expect("a type name");
                            let generic = t.children().any(|n| n.kind() == TYPE_PARAMS);
                            if is_public {
                                let key = if generic {
                                    format!("{name}<")
                                } else {
                                    name.clone()
                                };
                                public.insert(key);
                            }
                            if generic {
                                both(name, &mut keys);
                            } else {
                                keys.push(name);
                            }
                            let target = t
                                .children()
                                .find(|n| n.kind() == HELPER_TYPE)
                                .and_then(|h| helper_target(&h))
                                .filter(|_| !unit.name.eq_ignore_ascii_case("System"));
                            if let Some(target) = target {
                                let mut targets = vec![target];
                                let mut i = 0;
                                while i < targets.len() {
                                    for (name, base) in &distinct {
                                        if *base == targets[i] && !targets.contains(name) {
                                            targets.push(name.clone());
                                        }
                                    }
                                    i += 1;
                                }
                                targets_here.extend(targets.iter().cloned());
                                keys.extend(targets);
                            }
                            for e in t.children().filter(|n| n.kind() == ENUM_TYPE) {
                                for v in e.children().filter(|n| n.kind() == ENUM_VALUE) {
                                    both(idents(&v).next().expect("a value"), &mut keys);
                                }
                            }
                        }
                    }
                    CONST_SECTION | VAR_SECTION => {
                        for d in decl.children() {
                            let names: Vec<String> = idents(&d)
                                .chain(
                                    d.children()
                                        .filter(|n| n.kind() == IDENT_LIST)
                                        .flat_map(|l| idents(&l).collect::<Vec<_>>()),
                                )
                                .collect();
                            for n in names {
                                if is_public {
                                    public.insert(n.clone());
                                }
                                both(n, &mut keys);
                            }
                        }
                    }
                    ROUTINE_HEADER_DECL | ROUTINE_DECL => {
                        let header = decl
                            .children()
                            .find(|n| n.kind() == ROUTINE_HEADER)
                            .expect("a routine header");
                        let q = header
                            .children()
                            .find(|n| n.kind() == QUALIFIED_NAME)
                            .expect("a routine name");
                        let names: Vec<String> = idents(&q).collect();
                        if let [name] = names.as_slice() {
                            if is_public {
                                public.insert(name.clone());
                                if q.children().any(|n| n.kind() == TYPE_PARAMS) {
                                    public.insert(format!("{name}<"));
                                }
                            }
                            both(name.clone(), &mut keys);
                        }
                    }
                    _ => {}
                }
                // The unit's own file is always read (a unit without parts has no pieces)
                if unit.parts.is_empty() {
                    continue;
                }
                let k = part_at(decl.text_range().start().into());
                if k == puy_stdlib::NO_PART {
                    continue;
                }
                for key in keys {
                    if !found[k as usize].contains(&key) {
                        found[k as usize].push(key);
                    }
                }
                helper_types[k as usize].extend(targets_here);
            }
            let exports: std::collections::BTreeSet<_> = puy_stdlib::PUBLIC_EXPORTS
                .iter()
                .filter(|(_, units)| units.contains(&unit.name))
                .map(|(name, _)| (*name).to_owned())
                .collect();
            assert_eq!(public, exports, "{}: public names", unit.name);
            if unit.parts.is_empty() {
                continue;
            }
            // A helper's type the part also declares itself is not left out of the refs
            for (k, types) in helper_types.iter_mut().enumerate() {
                let declared: Vec<&String> =
                    found[k].iter().filter(|n| !types.contains(n)).collect();
                types.retain(|t| !declared.contains(&t));
            }
            for (part, mut found) in unit.parts.iter().zip(found) {
                let mut table: Vec<String> = part.names.iter().map(|n| n.to_string()).collect();
                found.sort();
                table.sort();
                assert_eq!(table, found, "{}", part.name);
            }
            // The refs are the names of the other parts (of any unit) that the identifiers of
            // each part's files write, read as the driver reads a program's
            let mut written: Vec<HashSet<String>> = vec![HashSet::new(); unit.parts.len()];
            each_identifier(&fr.root, |key, at| {
                let k = part_at(at.into());
                if k != puy_stdlib::NO_PART {
                    written[k as usize].insert(key);
                }
            });
            // The refs do not add `Attribute` to an attribute's name as the driver does, so an
            // attribute in a part is written with it (`docs/spec/collections.md` 1.2)
            for attr in fr.root.descendants().filter_map(ast::Attribute::cast) {
                let Some(q) = attr.name() else { continue };
                let at: u32 = q.syntax().text_range().start().into();
                if part_at(at) != puy_stdlib::NO_PART {
                    let text = q.text();
                    assert!(
                        text.to_ascii_lowercase().ends_with("attribute"),
                        "{}: attribute `{text}` in a part is written with `Attribute`",
                        unit.name
                    );
                }
            }
            for (k, part) in unit.parts.iter().enumerate() {
                let mut expected: Vec<&str> = Vec::new();
                for other in puy_stdlib::UNITS.iter().flat_map(|u| u.parts) {
                    let own = std::ptr::eq(other, part);
                    let sibling = unit.parts.iter().position(|p| std::ptr::eq(p, other));
                    for &n in other.names {
                        if sibling.is_some_and(|l| helper_types[l].iter().any(|t| t == n)) {
                            continue;
                        }
                        if !own && written[k].contains(n) && !expected.contains(&n) {
                            expected.push(n);
                        }
                    }
                }
                let mut table: Vec<&str> = part.refs.to_vec();
                expected.sort_unstable();
                table.sort_unstable();
                assert_eq!(table, expected, "refs of {}", part.name);
            }
        }
    }

    #[test]
    fn root_prefix_examples() {
        assert_eq!(root_prefix("tools/gen.pas", 1), "");
        assert_eq!(root_prefix("../app/bin/main.pas", 1), "../app/");
        assert_eq!(root_prefix("gen.pas", 1), "../");
        assert_eq!(root_prefix("main.pas", 0), "");
        assert_eq!(root_prefix("a/b/c.pas", 3), "../");
    }

    // Unit names come from the path under `src/`; tests and non-identifiers are not units
    // (`docs/spec/units.md` 2.2).
    #[test]
    fn unit_names_from_paths() {
        assert_eq!(
            unit_name_of("MyApp/Models.User.pas").as_deref(),
            Some("MyApp.Models.User")
        );
        assert_eq!(unit_name_of("my-notes.pas"), None);
        assert_eq!(unit_name_of("Calc_Test.pas"), None);
        assert_eq!(unit_name_of("begin.pas"), None);
        assert_eq!(unit_name_of("A.pp"), None);
    }

    // The place E2509 suggests: the prefix as folders, then the name without the leading parts
    // it shares with the prefix (`docs/spec/packages.md` 3.2).
    #[test]
    fn prefix_places() {
        for (name, place) in [
            ("Helpers", "src/Acme/Json/Helpers.pas"),
            ("Models.User", "src/Acme/Json/Models.User.pas"),
            ("Acme.JsonX.Extra", "src/Acme/Json/JsonX.Extra.pas"),
            ("acme.Other", "src/Acme/Json/Other.pas"),
            ("Acme", "src/Acme/Json.pas"),
        ] {
            assert_eq!(super::prefix_place("Acme.Json", name), place, "{name}");
        }
    }

    /// Lists `src/Bad.pas` but cannot read it (a case file cannot be unreadable).
    struct Unreadable;

    impl SourceProvider for Unreadable {
        fn read(&mut self, _path: &str) -> Result<Vec<u8>, puy_host::HostError> {
            Err(puy_host::HostError::new(
                puy_host::HostErrorKind::PermissionDenied,
                "denied",
            ))
        }
        fn list(&mut self, _dir: &str) -> Result<Vec<String>, puy_host::HostError> {
            Ok(vec!["Bad.pas".into()])
        }
    }

    // A unit that cannot be read is E2500 once, at its first item, and its names are the error
    // type (no E0700; `docs/spec/units.md` 3.4).
    #[test]
    fn unreadable_unit_reported_once() {
        let src = "program P;\nuses Bad;\nbegin\n  WriteLn(FromBad);\nend.\n";
        let opts = CompileOptions {
            package: Some(PackageRoot {
                levels: 0,
                file: Some("main.pas".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let out = compile("main.pas", src.as_bytes().to_vec(), &mut Unreadable, &opts);
        let texts: Vec<String> = out
            .diagnostics
            .iter()
            .map(|d| format!("{} {}", d.code.unwrap(), d.message))
            .collect();
        assert_eq!(
            texts,
            ["E2500 cannot read unit `Bad`: permission denied"],
            "{texts:?}"
        );
    }

    /// Serves `src/A.pas` and lists `src/Bad.pas`, which cannot be read.
    struct BadAfterA;

    impl SourceProvider for BadAfterA {
        fn read(&mut self, path: &str) -> Result<Vec<u8>, puy_host::HostError> {
            match path {
                "src/A.pas" => {
                    Ok(b"unit A;\ninterface\nuses Bad;\nimplementation\nend.\n".to_vec())
                }
                _ => Err(puy_host::HostError::new(
                    puy_host::HostErrorKind::PermissionDenied,
                    "denied",
                )),
            }
        }
        fn list(&mut self, _dir: &str) -> Result<Vec<String>, puy_host::HostError> {
            Ok(vec!["A.pas".into(), "Bad.pas".into()])
        }
    }

    // The E2500 of an unreadable unit goes to its first item in file order (the passed file
    // first), not to the item that was read first (`docs/spec/units.md` 3.4, 8.1).
    #[test]
    fn unreadable_unit_reported_at_first_item_in_file_order() {
        let src = "program P;\nuses A, Bad;\nbegin\nend.\n";
        let opts = CompileOptions {
            package: Some(PackageRoot {
                levels: 0,
                file: Some("main.pas".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let out = compile("main.pas", src.as_bytes().to_vec(), &mut BadAfterA, &opts);
        let at: Vec<(String, String)> = out
            .diagnostics
            .iter()
            .map(|d| {
                let p = d.primary.as_ref().expect("a primary");
                (
                    out.sources.get(p.span.file).path.clone(),
                    String::from_utf8_lossy(out.sources.get(p.span.file).text(p.span.range))
                        .into_owned(),
                )
            })
            .collect();
        assert_eq!(at, [("main.pas".to_string(), "Bad".to_string())], "{at:?}");
    }

    // `.` parts are dropped and `..` cancels the part before it (`docs/spec/units.md` 2.3).
    #[test]
    fn normalized_paths() {
        assert_eq!(normalize_path("./src/../src/A.pas"), "src/A.pas");
        assert_eq!(normalize_path("..\\x/./A.pas"), "../x/A.pas");
    }

    // Every exception class of the standard library has only fields that can be passed between
    // isolates (`docs/spec/isolates.md` 4.2): a program naming each of them gets the mark on all
    // of them, the built-in ones included, in its module.
    #[test]
    fn stdlib_exception_classes_are_transferable() {
        let mut names: Vec<String> = Vec::new();
        for unit in puy_stdlib::UNITS {
            for line in unit.source().lines() {
                let t = line.trim_start();
                let Some((name, _)) = t.split_once(" = class(") else {
                    continue;
                };
                if name.starts_with('E') && name.chars().all(|c| c.is_ascii_alphanumeric()) {
                    names.push(name.to_string());
                }
            }
        }
        names.sort();
        names.dedup();
        assert!(names.len() > 10, "{names:?}");
        let units: Vec<&str> = puy_stdlib::UNITS
            .iter()
            .map(|u| u.name)
            // An internal unit cannot be used by name (E2508)
            .filter(|n| *n != "System" && !puy_stdlib::is_internal_name(n))
            .collect();
        let mut src = format!(
            "program P;\nuses {};\nvar T: PTypeInfo;\nbegin\n",
            units.join(", ")
        );
        for n in &names {
            src.push_str(&format!("  T := TypeInfo({n});\n"));
        }
        src.push_str("  WriteLn(T <> nil);\nend.\n");
        let out = compile(
            "p.pas",
            src.into_bytes(),
            &mut crate::source::MemorySourceProvider::new(),
            &test_options(),
        );
        assert!(
            out.diagnostics.iter().all(|d| !d.is_error()),
            "{:?}",
            out.diagnostics
        );
        let types = &out.stages.hir.as_ref().expect("analyzed").types;
        let mut seen = Vec::new();
        for i in 0..types.defs.len() as u32 {
            let id = crate::sema::types::TypeId(i);
            if types.is_exception_class(id) {
                let name = types.get(id).name.clone().unwrap_or_default();
                assert!(
                    crate::sema::transferable::transferable_exception(types, id),
                    "{name}"
                );
                seen.push(name);
            }
        }
        for n in &names {
            assert!(seen.contains(n), "{n} was not analyzed");
        }
        let module = crate::bytecode::Module::decode(
            out.module.as_deref().expect("a module"),
            crate::VERSION,
        )
        .expect("a valid module");
        let mut marked = 0;
        for i in 0..module.types.len() as u32 + crate::bytecode::FIRST_TYPE_INDEX {
            let Some(t) = module.type_entry(i) else {
                continue;
            };
            if t.kind == crate::bytecode::TYPE_CLASS
                && module.class_descends(i, crate::bytecode::exc::EXCEPTION)
            {
                assert_ne!(
                    t.flags & crate::bytecode::CLASS_TRANSFERABLE,
                    0,
                    "{}",
                    t.name
                );
                marked += 1;
            }
        }
        assert!(marked >= names.len(), "{marked}");
    }
}
