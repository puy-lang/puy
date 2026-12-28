//! Prebuilt extensions (`docs/spec/build.md` 6.9): the packages (`.puyext`) that `[extensions]`
//! names with `prebuilt`. A package holds the declarations of the units, which the compiler reads
//! in place of the shared libraries, and a library for each target. Nothing of a library is run
//! here; [`pack`](mod@pack) makes the packages.

mod cached;
pub mod link;
#[cfg(not(target_os = "wasi"))]
pub mod pack;
#[cfg(not(target_os = "wasi"))]
pub mod start;

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[cfg(any(test, not(target_os = "wasi")))]
use puy_core::diagnostics::json::json_string;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::ext::{Extension, ExtensionSet, fingerprint};
use puy_core::package::EDITIONS;
use puy_toml::{Table, Value};

use crate::archive::{Archive, safe_path, sha256_hex};
use crate::manifest::{PrebuiltExtension, Version, is_crate_name};

/// The hidden command that describes the shared library that follows
/// (`args::Command::DescribeExtension`).
pub const DESCRIBE_COMMAND: &str = "__describe-extension";

/// The extension of the file name of a package.
const EXTENSION: &str = "puyext";

/// Whether an input of `puy extensions pack` is a package, by its name: the others are libraries.
pub fn is_package(input: &str) -> bool {
    Path::new(input).extension().is_some_and(|e| e == EXTENSION)
}

/// The file at the root of a package that describes it.
const DESCRIPTION: &str = "extension.toml";

/// The form of a package this puy reads and writes (`format` of [`DESCRIPTION`]).
const FORMAT: i64 = 1;

/// The most bytes the files of a package may hold: it has a library for each target.
const MAX_BYTES: usize = 512 * 1024 * 1024;

/// The targets a package can have a library for.
const TARGETS: &[&str] = &[
    "linux-x64-gnu",
    "linux-x64-musl",
    "linux-arm64-gnu",
    "linux-arm64-musl",
    "macos-x64",
    "macos-arm64",
    "windows-x64",
    "windows-arm64",
];

/// The files of a package, by their path in it.
type Files = BTreeMap<String, Vec<u8>>;

/// What [`DESCRIPTION`] says of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: Version,
    /// The edition the declarations are written in
    edition: String,
    /// The version of the C ABI of the libraries, and the function tables they use with the
    /// revision of each (`docs/spec/c-abi.md` 1)
    abi: u32,
    tables: Vec<(String, u32)>,
    units: Vec<Unit>,
    libraries: Vec<Library>,
}

/// A unit of an extension, as a package has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Unit {
    name: String,
    fingerprint: u64,
    functions: Vec<String>,
    classes: Vec<String>,
    capabilities: Vec<String>,
    /// Its declarations: the file `units/<name>.pas`
    source: String,
}

/// The shared library of one target.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Library {
    target: String,
    /// Its path in the package
    file: String,
    size: u64,
    sha256: String,
    /// The lowest version of glibc it runs with, for the targets of glibc
    glibc: Option<(u16, u16)>,
}

/// A prebuilt extension of the project, read.
#[derive(Debug, Clone)]
pub struct Prebuilt {
    pub declared: PrebuiltExtension,
    /// Its path from the working directory, for the messages
    pub shown: String,
    pub package: Package,
    /// The SHA-256 of the package; `None` for an unpacked folder, which is not recorded in the
    /// lock file
    pub sha256: Option<String>,
    /// Its units for the compiler: the declarations, without the functions
    units: Vec<&'static Extension>,
}

/// An E2517 with `message`.
pub fn e2517(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Code::E(2517), Severity::Error, message, Stage::Driver)
}

/// The path of the declarations of a unit in a package.
fn unit_file(unit: &str) -> String {
    format!("units/{unit}.pas")
}

/// Whether `name` is the name of a unit, which also names a file: identifiers with `.` between
/// them.
fn is_unit_name(name: &str) -> bool {
    name.split('.').all(|part| {
        part.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && part.chars().all(|c| c.is_alphanumeric() || c == '_')
    })
}

impl Package {
    /// The targets it has a library for.
    pub fn targets(&self) -> impl Iterator<Item = &str> {
        self.libraries.iter().map(|l| l.target.as_str())
    }

    /// Puts its lists in name order, so that the order of the registrations and of the inputs of
    /// `puy extensions pack` makes no difference.
    #[cfg(not(target_os = "wasi"))]
    fn sort(&mut self) {
        self.tables.sort();
        self.units.sort_by(|a, b| a.name.cmp(&b.name));
        for u in &mut self.units {
            for list in [&mut u.functions, &mut u.classes, &mut u.capabilities] {
                list.sort();
            }
        }
        self.libraries.sort_by(|a, b| a.target.cmp(&b.target));
    }

    /// Its units, each with the capabilities it declares.
    pub fn units(&self) -> impl Iterator<Item = (&str, &[String])> {
        self.units
            .iter()
            .map(|u| (u.name.as_str(), u.capabilities.as_slice()))
    }

    /// Whether it has a library for `target` of `puy build`: for Linux, either one's libc.
    fn has_library(&self, target: &str) -> bool {
        self.targets().any(|t| {
            t.strip_prefix(target)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        })
    }

    /// The text of [`DESCRIPTION`].
    #[cfg(any(test, not(target_os = "wasi")))]
    fn description(&self) -> String {
        let list = |items: &[String]| {
            let items: Vec<String> = items.iter().map(|s| json_string(s)).collect();
            format!("[{}]", items.join(", "))
        };
        let mut out = format!(
            "# This file is generated by `puy extensions pack`. Do not edit it by hand.\n\
             format = {FORMAT}\n\
             name = {}\n\
             version = {}\n\
             edition = {}\n\
             abi = {}\n",
            json_string(&self.name),
            json_string(&self.version.to_string()),
            json_string(&self.edition),
            self.abi,
        );
        for (name, revision) in &self.tables {
            out.push_str(&format!(
                "\n[[table]]\nname = {}\nrevision = {revision}\n",
                json_string(name)
            ));
        }
        for u in &self.units {
            out.push_str(&format!(
                "\n[[unit]]\nname = {}\nfingerprint = \"{:016x}\"\nfunctions = {}\nclasses = {}\n\
                 capabilities = {}\n",
                json_string(&u.name),
                u.fingerprint,
                list(&u.functions),
                list(&u.classes),
                list(&u.capabilities),
            ));
        }
        for l in &self.libraries {
            out.push_str(&format!(
                "\n[[library]]\ntarget = {}\nfile = {}\nsize = {}\nsha256 = {}\n",
                json_string(&l.target),
                json_string(&l.file),
                l.size,
                json_string(&l.sha256),
            ));
            if let Some((major, minor)) = l.glibc {
                out.push_str(&format!("glibc = \"{major}.{minor}\"\n"));
            }
        }
        out
    }

    /// Reads and checks the package of `files`: that the declarations and the libraries are those
    /// [`DESCRIPTION`] was written for. The error is what is wrong. Files it does not name are left
    /// alone, but for declarations.
    fn from_files(files: &Files) -> Result<Package, String> {
        let package = Package::from_declarations(files)?;
        for l in &package.libraries {
            let file = &l.file;
            let bytes = files.get(file).ok_or(format!("it has no `{file}`"))?;
            if bytes.len() as u64 != l.size || sha256_hex(bytes) != l.sha256 {
                return Err(format!(
                    "`{file}` is not the library `{DESCRIPTION}` was written for"
                ));
            }
        }
        Ok(package)
    }

    /// [`Package::from_files`] without a look at the libraries.
    fn from_declarations(files: &Files) -> Result<Package, String> {
        let text = files
            .get(DESCRIPTION)
            .ok_or_else(|| format!("it has no `{DESCRIPTION}`"))?;
        let mut package = Package::parse(text)?;
        for u in &mut package.units {
            let file = unit_file(&u.name);
            let bytes = files.get(&file).ok_or(format!("it has no `{file}`"))?;
            u.source = String::from_utf8(bytes.clone())
                .map_err(|_| format!("`{file}` is not valid UTF-8"))?;
            if fingerprint(&u.source) != u.fingerprint {
                return Err(format!(
                    "the declarations in `{file}` are not those the libraries were built with"
                ));
            }
        }
        if let Some(extra) = files
            .keys()
            .filter(|f| f.starts_with("units/"))
            .find(|f| !package.units.iter().any(|u| unit_file(&u.name) == **f))
        {
            return Err(format!("`{extra}` is not of a unit in `{DESCRIPTION}`"));
        }
        Ok(package)
    }

    /// Reads [`DESCRIPTION`]; the declarations are read by the caller.
    fn parse(bytes: &[u8]) -> Result<Package, String> {
        let wrong = |why: String| format!("`{DESCRIPTION}`: {why}");
        let text = std::str::from_utf8(bytes).map_err(|_| wrong("it is not valid UTF-8".into()))?;
        let root = puy_toml::parse(text).map_err(|e| wrong(e.message.to_string()))?;
        let format = integer::<i64>(&root, "format").map_err(wrong)?;
        // A form of a later puy: nothing else of it is read
        if format != FORMAT {
            return Err(format!(
                "its format is {format}, which this puy does not know"
            ));
        }
        Package::parse_tables(&root).map_err(wrong)
    }

    fn parse_tables(root: &Table) -> Result<Package, String> {
        let name = string(root, "name")?;
        if !is_crate_name(&name) {
            return Err(format!("invalid `name` `{name}`"));
        }
        let version = string(root, "version")?;
        let version =
            Version::parse(&version).ok_or_else(|| format!("invalid `version` `{version}`"))?;
        let edition = string(root, "edition")?;
        if !EDITIONS.contains(&edition.as_str()) {
            return Err(format!("this puy does not know the edition `{edition}`"));
        }
        let tables = tables(root, "table")?
            .into_iter()
            .map(|t| Ok((string(t, "name")?, integer(t, "revision")?)))
            .collect::<Result<_, String>>()?;
        let mut units: Vec<Unit> = Vec::new();
        for t in self::tables(root, "unit")? {
            let name = string(t, "name")?;
            if !is_unit_name(&name) {
                return Err(format!("invalid unit name `{name}`"));
            }
            if units.iter().any(|u| u.name.eq_ignore_ascii_case(&name)) {
                return Err(format!("the unit `{name}` is there twice"));
            }
            let capabilities = strings(t, "capabilities")?;
            // They are shown to the user, who decides by them
            if capabilities.iter().any(|c| c.contains(char::is_control)) {
                return Err(format!("invalid `capabilities` of `{name}`"));
            }
            units.push(Unit {
                fingerprint: hex64(&string(t, "fingerprint")?)
                    .ok_or_else(|| format!("invalid `fingerprint` of `{name}`"))?,
                functions: strings(t, "functions")?,
                classes: strings(t, "classes")?,
                capabilities,
                source: String::new(),
                name,
            });
        }
        let mut libraries: Vec<Library> = Vec::new();
        for t in self::tables(root, "library")? {
            let target = string(t, "target")?;
            if !TARGETS.contains(&target.as_str()) {
                return Err(format!("unknown `target` `{target}`"));
            }
            if libraries.iter().any(|l| l.target == target) {
                return Err(format!("the target `{target}` is there twice"));
            }
            let file = string(t, "file")?;
            let in_place = file
                .strip_prefix(&format!("lib/{target}/"))
                .is_some_and(|name| !name.contains('/'));
            if !in_place || !safe_path(&file) {
                return Err(format!("invalid `file` `{file}`"));
            }
            libraries.push(Library {
                file,
                size: integer(t, "size")?,
                sha256: string(t, "sha256")?,
                glibc: t
                    .get("glibc")
                    .map(|_| {
                        let text = string(t, "glibc")?;
                        parse_glibc(&text).ok_or_else(|| format!("invalid `glibc` `{text}`"))
                    })
                    .transpose()?,
                target,
            });
        }
        for (key, none) in [
            ("unit", units.is_empty()),
            ("library", libraries.is_empty()),
        ] {
            if none {
                return Err(format!("it has no `{key}`"));
            }
        }
        Ok(Package {
            name,
            version,
            edition,
            abi: integer(root, "abi")?,
            tables,
            units,
            libraries,
        })
    }

    /// What the libraries need of a runtime that the one of this puy does not have
    /// (`docs/spec/c-abi.md` 1): before 1.0, only the same version and revisions are loaded.
    #[cfg(all(not(target_family = "wasm"), target_pointer_width = "64"))]
    fn unmet_abi(&self) -> Option<String> {
        use crate::runtime::c_abi::{abi_version, table_revision};
        let ours = abi_version();
        if self.abi != ours {
            return Some(format!(
                "version {} of the ABI of extensions, and this puy has version {ours}",
                self.abi
            ));
        }
        self.tables
            .iter()
            .find_map(|(name, revision)| match table_revision(name) {
                None => Some(format!(
                    "the function table `{name}`, which this puy does not have"
                )),
                Some(ours) if ours != *revision => Some(format!(
                    "revision {revision} of the function table `{name}`, and this puy has \
                     revision {ours}"
                )),
                Some(_) => None,
            })
    }

    /// WASI loads no libraries: there is no ABI to compare with.
    #[cfg(not(all(not(target_family = "wasm"), target_pointer_width = "64")))]
    fn unmet_abi(&self) -> Option<String> {
        None
    }

    /// Its units as extensions for the compiler, which reads the declarations and the
    /// fingerprint. They stay for the process, as every extension does.
    fn extensions(&self) -> Vec<&'static Extension> {
        self.units
            .iter()
            .map(|u| {
                let capabilities: Vec<&'static str> =
                    u.capabilities.iter().map(|c| &*c.clone().leak()).collect();
                &*Box::leak(Box::new(Extension {
                    unit: u.name.clone().leak(),
                    source: u.source.clone().leak(),
                    fingerprint: u.fingerprint,
                    functions: &[],
                    classes: &[],
                    capabilities: capabilities.leak(),
                }))
            })
            .collect()
    }
}

/// A version of glibc (`2.34`); a third number does not count.
fn parse_glibc(text: &str) -> Option<(u16, u16)> {
    let numbers: Vec<u16> = text
        .split('.')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    match numbers[..] {
        [major, minor] | [major, minor, _] => Some((major, minor)),
        _ => None,
    }
}

fn string(t: &Table, key: &str) -> Result<String, String> {
    match t.get(key).map(|i| &i.value) {
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(format!("`{key}` must be a string")),
    }
}

fn integer<T: TryFrom<i64>>(t: &Table, key: &str) -> Result<T, String> {
    match t.get(key).map(|i| &i.value) {
        Some(Value::Integer(n)) => T::try_from(*n).ok(),
        _ => None,
    }
    .ok_or_else(|| format!("`{key}` must be a whole number"))
}

fn strings(t: &Table, key: &str) -> Result<Vec<String>, String> {
    let wrong = || format!("`{key}` must be an array of strings");
    let Some(Value::Array(a)) = t.get(key).map(|i| &i.value) else {
        return Err(wrong());
    };
    a.items()
        .iter()
        .map(|i| match &i.value {
            Value::String(s) => Ok(s.clone()),
            _ => Err(wrong()),
        })
        .collect()
}

fn tables<'t>(t: &'t Table, key: &str) -> Result<Vec<&'t Table>, String> {
    let wrong = || format!("`{key}` must be an array of tables");
    match t.get(key).map(|i| &i.value) {
        None => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .items()
            .iter()
            .map(|i| match &i.value {
                Value::Table(t) => Ok(t),
                _ => Err(wrong()),
            })
            .collect(),
        Some(_) => Err(wrong()),
    }
}

/// A fingerprint as it is written: 16 hexadecimal digits.
fn hex64(text: &str) -> Option<u64> {
    (text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u64::from_str_radix(text, 16).ok())
        .flatten()
}

fn cannot_read(shown: &str, e: &std::io::Error) -> String {
    format!(
        "cannot read the extension `{shown}`: {}",
        puy_host::HostError::from_io(e).fixed_text()
    )
}

/// Reads the package at `path` (`shown` in the messages), an archive or its unpacked folder: what
/// it is, its files, and the SHA-256 of the archive. The error is the message of an E2517.
fn read(path: &Path, shown: &str) -> Result<(Package, Files, Option<String>), String> {
    if path.is_dir() {
        let files = read_folder(path, shown)?;
        let package = Package::from_files(&files).map_err(|why| invalid(shown, &why))?;
        return Ok((package, files, None));
    }
    let bytes = read_archive(path, shown)?;
    let (package, files) = unpack(&bytes, shown)?;
    Ok((package, files, Some(sha256_hex(&bytes))))
}

/// [`read`] without the files, for the compiler, which needs no library: an archive that was
/// checked before is not unpacked again, but its declarations are taken from `cache`, by the
/// SHA-256 of the archive as it is now.
fn read_declarations(
    path: &Path,
    shown: &str,
    cache: Option<&Path>,
) -> Result<(Package, Option<String>), String> {
    let Some(cache) = cache.filter(|_| !path.is_dir()) else {
        return read(path, shown).map(|(package, _, sha256)| (package, sha256));
    };
    let bytes = read_archive(path, shown)?;
    let sha256 = sha256_hex(&bytes);
    let entry = cached::Entry::new(cache, &sha256);
    if let Some(package) = entry.lookup() {
        return Ok((package, Some(sha256)));
    }
    let (package, files) = unpack(&bytes, shown)?;
    entry.store(&package, files);
    Ok((package, Some(sha256)))
}

fn invalid(shown: &str, why: &str) -> String {
    format!("invalid extension `{shown}`: {why}")
}

/// The bytes of the archive at `path`.
fn read_archive(path: &Path, shown: &str) -> Result<Vec<u8>, String> {
    // Reading a pipe would wait
    if std::fs::metadata(path).is_ok_and(|m| !m.is_file()) {
        return Err(format!(
            "cannot read the extension `{shown}`: not a regular file"
        ));
    }
    std::fs::read(path).map_err(|e| cannot_read(shown, &e))
}

/// The package of the archive `bytes`, checked, and its files.
fn unpack(bytes: &[u8], shown: &str) -> Result<(Package, Files), String> {
    let archive = Archive::read_limited(bytes, MAX_BYTES).map_err(|why| invalid(shown, &why))?;
    let package = Package::from_files(&archive.files).map_err(|why| invalid(shown, &why))?;
    Ok((package, archive.files))
}

/// The files of the unpacked package `dir` that its description names, as far as they are there
/// ([`Package::from_files`] says which are missing).
fn read_folder(dir: &Path, shown: &str) -> Result<Files, String> {
    let read = |file: &str| {
        std::fs::read(dir.join(file)).map_err(|e| cannot_read(&format!("{shown}/{file}"), &e))
    };
    let description = read(DESCRIPTION)?;
    let mut files = Files::new();
    // What is wrong with the description is said when the files are checked
    if let Ok(p) = Package::parse(&description) {
        let units = p.units.iter().map(|u| unit_file(&u.name));
        for file in units.chain(p.libraries.iter().map(|l| l.file.clone())) {
            let bytes = read(&file)?;
            files.insert(file, bytes);
        }
    }
    // The other files in `units/` are only named, to be refused as in an archive
    for entry in std::fs::read_dir(dir.join("units"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let file = format!("units/{}", entry.file_name().to_string_lossy());
        files.entry(file).or_default();
    }
    files.insert(DESCRIPTION.to_string(), description);
    Ok(files)
}

/// Why the units of `name` cannot be registered with those of `set` (whose owners among the
/// prebuilt extensions are `owners`), as [`ExtensionSet::add_crates`] says it for a crate.
fn conflict(
    name: &str,
    units: &[&'static Extension],
    set: &ExtensionSet,
    owners: &[(&'static str, String)],
) -> Option<String> {
    units.iter().find_map(|e| {
        let is = |unit: &str| unit.eq_ignore_ascii_case(e.unit);
        let other = if let Some((_, owner)) = owners.iter().find(|(unit, _)| is(unit)) {
            format!("the extension `{owner}` has it too")
        } else if let Some(owner) = crate::runtime::extension_crate(e.unit) {
            format!("the extension crate `{owner}` registers it too")
        } else if set.find(e.unit).is_some() || puy_stdlib::find(e.unit).is_some() {
            "the standard library has a unit of that name".to_string()
        } else {
            return None;
        };
        Some(format!(
            "the extension `{name}` has the unit `{}`, and {other}",
            e.unit
        ))
    })
}

/// Reads the prebuilt extensions `declared` of the project at `root` (from the working directory,
/// `""` or ending with `/`), in the order written. The errors are E2517 at their names.
pub fn load(root: &str, declared: &[PrebuiltExtension]) -> Result<Vec<Prebuilt>, Vec<Diagnostic>> {
    let set = crate::runtime::linked_extensions();
    let cache = cached::dir();
    let mut owners = Vec::new();
    let mut out = Vec::new();
    let mut diagnostics = Vec::new();
    for d in declared {
        let mut shown = crate::deps::join(root, &d.path);
        if shown.is_empty() {
            shown.push('.');
        }
        let found = read_declarations(Path::new(&shown), &shown, cache.as_deref());
        let found = found.and_then(|(package, sha256)| {
            if package.name != d.name {
                return Err(format!(
                    "the extension in `{shown}` is `{}`, not `{}`",
                    package.name, d.name
                ));
            }
            if let Some(what) = package.unmet_abi() {
                return Err(format!("the extension `{shown}` needs {what}"));
            }
            let units = package.extensions();
            match conflict(&d.name, &units, &set, &owners) {
                Some(why) => Err(why),
                None => Ok((package, sha256, units)),
            }
        });
        match found {
            Ok((package, sha256, units)) => {
                owners.extend(units.iter().map(|e| (e.unit, d.name.clone())));
                out.push(Prebuilt {
                    declared: d.clone(),
                    shown,
                    package,
                    sha256,
                    units,
                });
            }
            Err(message) => diagnostics.push(e2517(message).with_primary(d.span, "")),
        }
    }
    if diagnostics.is_empty() {
        Ok(out)
    } else {
        Err(diagnostics)
    }
}

/// The extensions the compiler finds units in: those linked into this puy, then the prebuilt ones.
pub fn extension_set(prebuilt: &[Prebuilt]) -> ExtensionSet {
    let mut set = crate::runtime::linked_extensions();
    for e in prebuilt.iter().flat_map(|p| &p.units) {
        set.add(e);
    }
    set
}

/// The prebuilt extensions whose units are among `units`, those a program was compiled with.
fn used<'p>(prebuilt: &'p [Prebuilt], units: &[&str]) -> impl Iterator<Item = &'p Prebuilt> {
    let used: HashSet<String> = units.iter().map(|u| u.to_ascii_lowercase()).collect();
    prebuilt.iter().filter(move |p| {
        p.units
            .iter()
            .any(|e| used.contains(&e.unit.to_ascii_lowercase()))
    })
}

/// The target `puy run` and `puy test` run programs for: this computer's.
pub fn host_target() -> Option<&'static str> {
    #[cfg(target_os = "wasi")]
    return Some("wasi");
    #[cfg(not(target_os = "wasi"))]
    crate::build::host_target()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "unit Demo.A;\ninterface\nimplementation\nend.\n";

    /// A package of one unit, with libraries for `targets`, and its files.
    pub(super) fn package(targets: &[&str]) -> (Package, Files) {
        let mut files = Files::new();
        files.insert(unit_file("Demo.A"), SOURCE.as_bytes().to_vec());
        let libraries = targets.iter().map(|target| {
            let file = format!("lib/{target}/demo");
            files.insert(file.clone(), target.as_bytes().to_vec());
            Library {
                target: target.to_string(),
                file,
                size: target.len() as u64,
                sha256: sha256_hex(target.as_bytes()),
                glibc: target.ends_with("gnu").then_some((2, 17)),
            }
        });
        let package = Package {
            libraries: libraries.collect(),
            name: "demo".to_string(),
            version: Version::parse("1.2.0").expect("a version"),
            edition: "2027".to_string(),
            abi: 0,
            tables: vec![("core".to_string(), 7)],
            units: vec![Unit {
                name: "Demo.A".to_string(),
                fingerprint: fingerprint(SOURCE),
                functions: vec!["F".to_string(), "TC.Next".to_string()],
                classes: vec!["TC".to_string()],
                capabilities: vec!["net".to_string()],
                source: SOURCE.to_string(),
            }],
        };
        let description = package.description().into_bytes();
        files.insert(DESCRIPTION.to_string(), description);
        (package, files)
    }

    // The description written for a package reads back as the same package.
    #[test]
    fn description_round_trip() {
        let (package, files) = package(&["linux-x64-gnu", "windows-arm64"]);
        assert_eq!(Package::from_files(&files), Ok(package));
    }

    // A package whose files are not those its description was written for is refused, with what is
    // wrong: this is what keeps the compiler from declarations the library does not have.
    #[test]
    fn files_that_do_not_fit_are_refused() {
        let text = |files: &Files| String::from_utf8(files[DESCRIPTION].clone()).expect("text");
        let edit = |from: &'static str, to: &'static str| {
            move |files: &mut Files| {
                let changed = text(files).replacen(from, to, 1);
                assert_ne!(changed, text(files), "{from}");
                files.insert(DESCRIPTION.to_string(), changed.into_bytes());
            }
        };
        type Change = Box<dyn Fn(&mut Files)>;
        let cases: Vec<(Change, &str)> = vec![
            (
                Box::new(|f| drop(f.remove(DESCRIPTION))),
                "it has no `extension.toml`",
            ),
            (
                Box::new(|f| drop(f.insert("units/Demo.A.pas".into(), b"unit Demo.A;".to_vec()))),
                "the declarations in `units/Demo.A.pas` are not those the libraries were built with",
            ),
            (
                Box::new(|f| drop(f.insert("units/Demo.B.pas".into(), Vec::new()))),
                "`units/Demo.B.pas` is not of a unit in `extension.toml`",
            ),
            (
                Box::new(|f| drop(f.insert("lib/macos-x64/demo".into(), b"macos-x65".to_vec()))),
                "`lib/macos-x64/demo` is not the library `extension.toml` was written for",
            ),
            (
                Box::new(|f| drop(f.remove("lib/macos-x64/demo"))),
                "it has no `lib/macos-x64/demo`",
            ),
            (
                Box::new(edit("format = 1", "format = 2")),
                "its format is 2, which this puy does not know",
            ),
            (
                Box::new(edit("\"2027\"", "\"2030\"")),
                "`extension.toml`: this puy does not know the edition `2030`",
            ),
            (
                Box::new(edit("\"Demo.A\"", "\"../A\"")),
                "`extension.toml`: invalid unit name `../A`",
            ),
            (
                Box::new(edit("\"lib/macos-x64/demo\"", "\"lib/macos-x64/../x\"")),
                "`extension.toml`: invalid `file` `lib/macos-x64/../x`",
            ),
            (
                Box::new(edit("\"macos-x64\"", "\"plan9-x64\"")),
                "`extension.toml`: unknown `target` `plan9-x64`",
            ),
            (
                Box::new(edit("[\"net\"]", "[\"\\u001b[2J\"]")),
                "`extension.toml`: invalid `capabilities` of `Demo.A`",
            ),
            (
                Box::new(edit("sha256 = ", "glibc = \"new\"\nsha256 = ")),
                "`extension.toml`: invalid `glibc` `new`",
            ),
            (
                Box::new(edit("size = 9", "size = -9")),
                "`extension.toml`: `size` must be a whole number",
            ),
        ];
        for (change, why) in cases {
            let (_, mut files) = package(&["macos-x64"]);
            change(&mut files);
            assert_eq!(Package::from_files(&files), Err(why.to_string()));
        }
    }

    // A package whose library is not the one of its description never gets into the cache: it is
    // refused each time it is read, and not taken for a checked one the second time.
    #[test]
    fn refused_package_is_not_cached() {
        let dir = std::env::temp_dir().join(format!("puy-prebuilt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        let (_, mut files) = package(&["macos-x64"]);
        files.insert("lib/macos-x64/demo".into(), b"macos-x65".to_vec());
        let path = dir.join("demo.puyext");
        let bytes = Archive { files }.write().expect("an archive");
        std::fs::write(&path, bytes).expect("written");
        let cache = dir.join("cache");
        for time in 1..=2 {
            assert_eq!(
                read_declarations(&path, "demo.puyext", Some(&cache)),
                Err(
                    "invalid extension `demo.puyext`: `lib/macos-x64/demo` is not the library \
                     `extension.toml` was written for"
                        .to_string()
                ),
                "{time}"
            );
        }
        assert!(!cache.exists());
        std::fs::remove_dir_all(&dir).expect("removed");
    }

    // A target of `puy build` for Linux is met by a library for either libc, and a target is not
    // met by one whose name it only starts.
    #[test]
    fn libraries_for_a_target() {
        let (p, _) = package(&["linux-x64-musl", "windows-arm64"]);
        for (target, has) in [
            ("linux-x64", true),
            ("linux-x64-musl", true),
            ("linux-x64-gnu", false),
            ("linux-arm64", false),
            ("windows-arm64", true),
            ("windows-arm", false),
        ] {
            assert_eq!(p.has_library(target), has, "{target}");
        }
    }
}
