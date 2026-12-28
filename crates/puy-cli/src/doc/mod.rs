//! `puy doc` and `puy api-dump` (`docs/spec/doc-comments.md` 4): the declarations of units with
//! their documentation comments, as Markdown or JSON.

mod builtin;
mod lifetime;
mod render;

use puy_core::diagnostics::json::JsonWriter;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::doc::{Decl, Kind, Reader};
use puy_core::driver::{UnitPrefix, root_prefix, unit_name_of};
use puy_core::sema::builtins;
use puy_core::source::SourceProvider;

use crate::args::{Format, Options};
use crate::deps::PackageProvider;
use crate::manifest;
use lifetime::{Lifetimes, Package};
use render::{Json, Origin, Shown, decl_markdown, unit_markdown};

/// A unit that can be read.
#[derive(Clone)]
struct Candidate {
    name: String,
    origin: Origin,
    source: Source,
}

#[derive(Clone)]
enum Source {
    /// The path of its file and the root of its package
    File { path: String, root: String },
    /// A source in this `puy`
    Text(std::borrow::Cow<'static, str>),
}

impl Candidate {
    fn stdlib(unit: &puy_stdlib::Unit) -> Candidate {
        Candidate {
            name: unit.name.to_string(),
            origin: Origin::StandardLibrary,
            source: Source::Text(unit.documented_source().into()),
        }
    }

    /// `None` when it has errors (kept by `reader`), or is not a unit.
    fn read(&self, reader: &mut Reader, provider: &mut dyn SourceProvider) -> Option<Shown> {
        let (path, bytes, root) = match &self.source {
            Source::File { path, root } => match provider.read(path) {
                Ok(bytes) => (path.clone(), bytes, Some(root.clone())),
                Err(e) => {
                    cannot_read(path, &e, reader);
                    return None;
                }
            },
            Source::Text(text) => (format!("<{}>", self.name), text.as_bytes().to_vec(), None),
        };
        let mut unit = reader.read(&path, bytes, root, provider)?;
        if self.origin == Origin::StandardLibrary && self.name == "System" {
            builtin::add_members(&mut unit);
        }
        Some(Shown {
            name: self.name.clone(),
            origin: self.origin.clone(),
            unit,
        })
    }
}

/// Records F0002 for a file or a folder of a package.
fn cannot_read(path: &str, e: &puy_host::HostError, reader: &mut Reader) {
    reader.failed.push(path.to_string());
    reader.errors.push(Diagnostic::new(
        Code::F(2),
        Severity::Error,
        format!("cannot read `{path}`: {}", e.fixed_text()),
        Stage::Driver,
    ));
}

/// The units under `src/` of the package at `root`, in name order: with `prefix`, only those
/// other packages see (`docs/spec/packages.md` 3.2).
fn units_of(
    root: &str,
    origin: &Origin,
    prefix: Option<&UnitPrefix>,
    reader: &mut Reader,
    provider: &mut dyn SourceProvider,
) -> Vec<Candidate> {
    let dir = format!("{root}src");
    let files = provider.list(&dir).unwrap_or_else(|e| {
        // A package may have no `src/`
        if e.kind != puy_host::HostErrorKind::NotFound {
            cannot_read(&dir, &e, reader);
        }
        Vec::new()
    });
    let mut out: Vec<Candidate> = files
        .into_iter()
        .map(|f| f.replace('\\', "/"))
        .filter_map(|f| {
            let name = unit_name_of(&f)?;
            prefix.is_none_or(|p| p.covers(&name)).then(|| Candidate {
                name,
                origin: origin.clone(),
                source: Source::File {
                    path: format!("{root}src/{f}"),
                    root: root.to_string(),
                },
            })
        })
        .collect();
    out.sort_by_cached_key(|c| c.name.to_ascii_lowercase());
    out
}

/// What was found: a unit, with the declarations asked for and the path of the type each is in
/// (`None`: the whole unit).
struct Found {
    shown: Shown,
    decls: Option<Vec<(String, Decl)>>,
    /// For a type built into the compiler, what the Markdown says of it before the declarations
    intro: Option<String>,
}

/// `puy doc <name>`.
pub fn doc(name: &str, opts: &Options) -> u8 {
    let Some(parts) = name_parts(name) else {
        eprintln!(
            "{}",
            crate::args::usage_text(Some("doc"), &format!("`{name}` is not a name"))
        );
        return 2;
    };
    let mut reader = Reader::new(opts.defines.clone());
    let mut provider = PackageProvider::default();
    let mut found = Vec::new();
    // The members called `name`, when that is all that is given
    let mut members = Vec::new();
    if let Some((unit, n)) = named_library_unit(&parts) {
        let mut lifetimes = Lifetimes::new(&opts.defines, Vec::new(), crate::runtime::extensions());
        found.extend(find_in(
            &unit,
            &parts[n..],
            &mut reader,
            &mut provider,
            &mut lifetimes,
        ));
        if found.is_empty() && unit.name == "System" {
            let path = &parts[n..];
            found = builtin::find(path, &mut reader, &mut provider, &mut lifetimes);
        }
    } else {
        let (mut units, mut lifetimes) = match visible_units(opts, &mut reader, &mut provider) {
            Ok(visible) => visible,
            Err(code) => return code,
        };
        let named = (1..=parts.len()).rev().find_map(|n| {
            let unit = parts[..n].join(".");
            let i = units
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(&unit))?;
            Some((i, n))
        });
        if let Some((i, n)) = named {
            found.extend(find_in(
                &units[i],
                &parts[n..],
                &mut reader,
                &mut provider,
                &mut lifetimes,
            ));
        }
        if found.is_empty() && (named.is_none() || reader.errors.is_empty()) {
            units.extend(library_units_declaring(&parts[0]));
            for unit in &units {
                let Some(shown) = unit.read(&mut reader, &mut provider) else {
                    continue;
                };
                if let [member] = &parts[..] {
                    members_named(&shown, member, &mut members);
                }
                found.extend(select(shown, unit, &parts, &mut provider, &mut lifetimes));
            }
            found.extend(builtin::find(
                &parts,
                &mut reader,
                &mut provider,
                &mut lifetimes,
            ));
        }
        // The table of the standard library lists no values of enumerations
        if found.is_empty() && parts.len() == 1 && !is_built_in(&parts) {
            for unit in library_units() {
                let Some(shown) = unit.read(&mut reader, &mut provider) else {
                    continue;
                };
                members_named(&shown, &parts[0], &mut members);
                found.extend(select(shown, &unit, &parts, &mut provider, &mut lifetimes));
            }
        }
    }
    if found.is_empty() {
        let not_found = |reader: &mut Reader, provider: &mut PackageProvider| {
            not_found(name, &parts, &members, reader, provider)
        };
        // A unit with errors may be the one that declares it
        if !reader.errors.is_empty() {
            crate::output::emit_diagnostics(&reader.errors, &reader.sources, opts, false, None);
            if opts.format == Format::Text {
                eprint!("{}", not_found(&mut reader, &mut provider));
            }
            return 1;
        }
        eprint!("{}", not_found(&mut reader, &mut provider));
        return 2;
    }
    if opts.format == Format::Text {
        for path in &reader.failed {
            eprintln!("note: `{path}` has errors and was not searched");
        }
    }
    let text = match opts.format {
        Format::Json => found_json(&found, &reader),
        Format::Text => found
            .iter()
            .flat_map(|f| {
                let shown: Vec<String> = match &f.decls {
                    None => vec![unit_markdown(&f.shown, 1)],
                    Some(decls) => decls
                        .chunk_by(is_plain_overload)
                        .map(|chunk| {
                            let decls: Vec<&Decl> = chunk.iter().map(|(_, d)| d).collect();
                            decl_markdown(&f.shown, &chunk[0].0, &decls, 1)
                        })
                        .collect(),
                };
                f.intro.clone().into_iter().chain(shown)
            })
            .collect::<Vec<_>>()
            .join("\n"),
    };
    crate::output::write_stdout(&text);
    0
}

/// `puy api-dump`: every unit of the package, or of each member at the root of a workspace.
pub fn api_dump(opts: &Options) -> u8 {
    let (Some(loaded), Some(root)) = (
        manifest::load_package(),
        manifest::find_package_root("<eval>"),
    ) else {
        eprintln!(
            "{}",
            crate::args::usage_text(Some("api-dump"), "no package (`puy.toml`) was found")
        );
        return 2;
    };
    let mut packages = vec![(root_prefix("", root.levels), loaded)];
    // The root of a workspace is no package (`docs/spec/packages.md` 8.3)
    if packages[0].1.at_workspace_root() && !has_errors(&packages[0].1.diagnostics) {
        let (_, loaded) = packages.remove(0);
        let ws = loaded.workspace.expect("at the root of a workspace");
        for i in 0..ws.members.len() {
            let root = ws.member_root(i);
            if let Some(member) = manifest::load_package_at(&root) {
                packages.push((root, member));
            }
        }
    }
    for (_, loaded) in &packages {
        if has_errors(&loaded.diagnostics) {
            let sources = crate::source_map(&loaded.files);
            crate::output::emit_diagnostics(&loaded.diagnostics, &sources, opts, false, None);
            return 1;
        }
    }
    let mut reader = Reader::new(opts.defines.clone());
    let mut provider = PackageProvider::default();
    // The dependencies are not read: nothing is said of the classes with an ancestor there
    let members = packages
        .iter()
        .map(|(root, loaded)| (root.clone(), loaded.unit_prefix()));
    let mut lifetimes = Lifetimes::new(
        &opts.defines,
        Package::members(members.collect()),
        crate::runtime::extensions(),
    );
    let mut dumped = Vec::new();
    for (root, loaded) in &packages {
        let package = loaded.manifest.as_ref().and_then(|m| m.package.as_ref());
        let name = package.map(|p| p.name.clone()).unwrap_or_default();
        let version = package
            .and_then(|p| p.version.as_ref())
            .map(ToString::to_string);
        let units: Vec<Shown> = units_of(
            root,
            &Origin::Package(Some(name.clone())),
            None,
            &mut reader,
            &mut provider,
        )
        .iter()
        .filter_map(|c| {
            let mut shown = c.read(&mut reader, &mut provider)?;
            lifetimes.annotate(&c.name, &c.source, &mut shown.unit, &mut provider);
            Some(shown)
        })
        .collect();
        dumped.push((name, version, units));
    }
    if !reader.errors.is_empty() {
        crate::output::emit_diagnostics(&reader.errors, &reader.sources, opts, false, None);
        return 1;
    }
    let text = match opts.format {
        Format::Json => {
            let mut json = Json {
                w: JsonWriter::new(),
                sources: &reader.sources,
            };
            json.w.begin_object();
            json.w.field_string("schema", "puy.api/1");
            json.w.field_array("packages");
            for (name, version, units) in &dumped {
                json.w.begin_object();
                json.w.field_string("name", name);
                json.w.field_opt_string("version", version.as_deref());
                json.w.field_array("units");
                for u in units {
                    json.unit(u, &whole(u));
                }
                json.w.end_array().end_field();
                json.w.end_object();
            }
            json.w.end_array().end_field();
            json.w.end_object();
            json.w.finish() + "\n"
        }
        Format::Text => {
            let mut parts = Vec::new();
            for (name, version, units) in &dumped {
                parts.push(match version {
                    Some(v) => format!("# {name} {v}\n"),
                    None => format!("# {name}\n"),
                });
                parts.extend(units.iter().map(|u| unit_markdown(u, 2)));
            }
            parts.join("\n")
        }
    };
    crate::output::write_stdout(&text);
    0
}

fn has_errors(diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(Diagnostic::is_error)
}

/// Whether `puy doc <name>` is answered by the standard library alone, without the custom `puy`
/// of the project (`docs/spec/doc-comments.md` 4.1).
#[cfg(not(target_os = "wasi"))]
pub fn names_library_unit(name: &str) -> bool {
    name_parts(name).is_some_and(|parts| named_library_unit(&parts).is_some())
}

/// The longest unit of the standard library that the name starts with, and how many parts it
/// has. No other unit can have its name (`docs/spec/units.md` 2.2).
fn named_library_unit(parts: &[String]) -> Option<(Candidate, usize)> {
    (1..=parts.len()).rev().find_map(|n| {
        let name = parts[..n].join(".");
        let unit = match puy_stdlib::find(&name) {
            Some(u) if !puy_stdlib::is_internal_name(u.name) => Candidate::stdlib(u),
            _ => rust_library_units().find(|u| u.name.eq_ignore_ascii_case(&name))?,
        };
        Some((unit, n))
    })
}

/// The units of the standard library written in Rust that a program can use
/// (`Puy.IO.OSHandle`).
fn rust_library_units() -> impl Iterator<Item = Candidate> {
    let extensions = crate::runtime::extensions();
    let units: Vec<Candidate> = extensions
        .iter()
        .filter(|e| extensions.is_internal(e.unit) && !puy_stdlib::is_internal_name(e.unit))
        .map(|e| Candidate {
            name: e.unit.to_string(),
            origin: Origin::StandardLibrary,
            source: Source::Text(e.source.into()),
        })
        .collect();
    units.into_iter()
}

/// The parts of a name between its `.`, without type arguments (`TList<T>.Add`). `None` when it
/// is not a name.
fn name_parts(name: &str) -> Option<Vec<String>> {
    let mut depth = 0usize;
    let mut plain = String::new();
    for c in name.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.checked_sub(1)?,
            c if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let parts: Vec<String> = plain
        .split('.')
        .map(|p| puy_core::syntax::ident_name(p.trim()).to_string())
        .collect();
    let is_name = |p: &String| {
        p.starts_with(|c: char| c == '_' || c.is_alphabetic())
            && p.chars().all(|c| c == '_' || c.is_alphanumeric())
    };
    (depth == 0 && parts.iter().all(is_name)).then_some(parts)
}

/// The units a file of the package sees besides those of the standard library: its own, those of
/// its direct dependencies (which are prepared as for `puy check`) and those of the extensions.
/// With them, what finds the lifetimes of their classes.
/// `Err` with the exit code when the manifest or the dependencies have errors.
fn visible_units(
    opts: &Options,
    reader: &mut Reader,
    provider: &mut PackageProvider,
) -> Result<(Vec<Candidate>, Lifetimes), u8> {
    let loaded = manifest::load_for_file("<eval>", b"");
    let name = loaded
        .manifest
        .as_ref()
        .and_then(|m| m.package.as_ref())
        .map(|p| p.name.clone());
    let failed = |diagnostics, files| {
        crate::Unprepared { diagnostics, files }.emit("<eval>", b"", opts, false)
    };
    let crate::Compilation {
        options,
        provider: dependencies,
        ..
    } = crate::compile_options_with("<eval>", b"", None, loaded, opts)
        .map_err(|u| failed(u.diagnostics, u.files))?;
    *provider = dependencies;
    if has_errors(&options.extra_diagnostics) {
        return Err(failed(options.extra_diagnostics, options.extra_files));
    }
    let mut out = Vec::new();
    let mut packages = Vec::new();
    if let Some(p) = &options.package {
        let root = root_prefix("", p.levels);
        packages = Package::with_dependencies(&root, p);
        if !p.script {
            out.extend(units_of(
                &root,
                &Origin::Package(name),
                None,
                reader,
                provider,
            ));
        }
        for &i in &p.dependencies {
            let d = &p.packages[i];
            let origin = Origin::Dependency(d.prefix.package.clone());
            out.extend(units_of(
                &d.root,
                &origin,
                Some(&d.prefix),
                reader,
                provider,
            ));
        }
    }
    let extensions = options.extensions;
    out.extend(
        extensions
            .iter()
            .filter(|e| !extensions.is_internal(e.unit))
            .map(|e| Candidate {
                name: e.unit.to_string(),
                origin: Origin::Extension,
                source: Source::Text(e.source.into()),
            }),
    );
    Ok((out, Lifetimes::new(&opts.defines, packages, extensions)))
}

/// The units of the standard library a program can use.
fn library_units() -> impl Iterator<Item = Candidate> {
    puy_stdlib::UNITS
        .iter()
        .filter(|u| !puy_stdlib::is_internal_name(u.name))
        .map(Candidate::stdlib)
        .chain(rust_library_units())
}

/// The units of the standard library that declare `name`, generic or not.
fn library_units_declaring(name: &str) -> Vec<Candidate> {
    let lower = name.to_ascii_lowercase();
    let mut names: Vec<&str> = puy_stdlib::units_exporting(&lower).to_vec();
    names.extend(puy_stdlib::units_exporting(&format!("{lower}<")));
    if puy_stdlib::system_part(&lower).is_some() || puy_stdlib::system_type_part(&lower).is_some() {
        names.push("System");
    }
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .filter_map(puy_stdlib::find)
        .map(Candidate::stdlib)
        .chain(rust_library_units())
        .collect()
}

/// The unit when `path` is empty, else what it declares under that path.
fn find_in(
    unit: &Candidate,
    path: &[String],
    reader: &mut Reader,
    provider: &mut dyn SourceProvider,
    lifetimes: &mut Lifetimes,
) -> Option<Found> {
    let shown = unit.read(reader, provider)?;
    select(shown, unit, path, provider, lifetimes)
}

/// The same from the unit already read.
fn select(
    mut shown: Shown,
    unit: &Candidate,
    path: &[String],
    provider: &mut dyn SourceProvider,
    lifetimes: &mut Lifetimes,
) -> Option<Found> {
    let find = |shown: &Shown| {
        let mut decls = Vec::new();
        find_decls(&shown.unit.decls, path, "", &mut decls);
        decls
    };
    // The lifetimes are only looked for in the units that have the declaration
    if !path.is_empty() && find(&shown).is_empty() {
        return None;
    }
    lifetimes.annotate(&unit.name, &unit.source, &mut shown.unit, provider);
    let decls = (!path.is_empty()).then(|| find(&shown));
    Some(Found {
        shown,
        decls,
        intro: None,
    })
}

/// Adds the names, as `puy doc` takes them, of the members of the types of a unit called `name`.
fn members_named(shown: &Shown, name: &str, out: &mut Vec<String>) {
    fn visit(d: &Decl, parents: &str, name: &str, out: &mut Vec<String>) {
        for m in d.members.iter().filter(|m| !m.is_private()) {
            for n in m.names.iter().filter(|n| n.eq_ignore_ascii_case(name)) {
                let path = format!("{parents}.{n}");
                // Once for the overloads, and for a unit read twice
                if !out.contains(&path) {
                    out.push(path);
                }
            }
            if m.kind == Kind::Type {
                visit(m, &format!("{parents}.{}", m.names[0]), name, out);
            }
        }
    }
    for d in shown.unit.decls.iter().filter(|d| d.kind == Kind::Type) {
        visit(d, builtin::type_of_helper(shown, d), name, out);
    }
}

/// The note with the members a name alone may stand for.
fn members_note(members: &[String]) -> String {
    const SHOWN: usize = 10;
    if members.is_empty() {
        return String::new();
    }
    let names: Vec<String> = members
        .iter()
        .take(SHOWN)
        .map(|m| format!("`{m}`"))
        .collect();
    let more = match members.len().saturating_sub(SHOWN) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!(
        "  = note: a member is looked up with its type: {}{more}\n",
        names.join(", ")
    )
}

/// Adds the declarations among `decls` (those of the type `parents`, or of the unit) under the
/// path.
fn find_decls(decls: &[Decl], path: &[String], parents: &str, out: &mut Vec<(String, Decl)>) {
    let Some((name, rest)) = path.split_first() else {
        return;
    };
    let visible = || decls.iter().filter(|d| !d.is_private());
    if rest.is_empty() {
        let mut found: Vec<&Decl> = visible().filter(|d| d.has_name(name)).collect();
        // A value of an enumeration is named without its type: the type shows it
        if found.is_empty() {
            let has_value = |m: &Decl| m.kind == Kind::EnumValue && m.has_name(name);
            found.extend(visible().filter(|d| d.members.iter().any(has_value)));
        }
        out.extend(found.into_iter().map(|d| (parents.to_string(), d.clone())));
        return;
    }
    for d in visible().filter(|d| d.has_name(name)) {
        let parents = match parents {
            "" => d.names.join(", "),
            p => format!("{p}.{}", d.names.join(", ")),
        };
        find_decls(&d.members, rest, &parents, out);
    }
}

/// Whether two declarations found are overloads without comments, which are shown together.
fn is_plain_overload((in_a, a): &(String, Decl), (in_b, b): &(String, Decl)) -> bool {
    let plain = |d: &Decl| d.doc.is_none() && d.end.is_none();
    let same_name = |a: &Decl, b: &Decl| b.names.iter().all(|n| a.has_name(n));
    a.kind != Kind::Type && in_a == in_b && same_name(a, b) && plain(a) && plain(b)
}

/// The declarations of a whole unit.
fn whole(shown: &Shown) -> Vec<(String, &Decl)> {
    let decls = shown.unit.decls.iter();
    decls.map(|d| (String::new(), d)).collect()
}

/// `puy.doc/1`.
fn found_json(found: &[Found], reader: &Reader) -> String {
    let mut json = Json {
        w: JsonWriter::new(),
        sources: &reader.sources,
    };
    json.w.begin_object();
    json.w.field_string("schema", "puy.doc/1");
    json.w.field_array("units");
    for f in found {
        match &f.decls {
            None => json.unit(&f.shown, &whole(&f.shown)),
            Some(decls) => {
                let decls: Vec<(String, &Decl)> =
                    decls.iter().map(|(p, d)| (p.clone(), d)).collect();
                json.unit(&f.shown, &decls);
            }
        }
    }
    json.w.end_array().end_field();
    json.w.end_object();
    json.w.finish() + "\n"
}

/// Whether the name is one of `System` or `System.SysUtils` that the compiler declares itself, not
/// a source.
fn is_built_in(parts: &[String]) -> bool {
    let (name, unit) = parts.split_last().expect("a name has a part");
    let unit = unit.join(".").to_ascii_lowercase();
    let system = matches!(unit.as_str(), "" | "system")
        && builtins::system_names().any(|n| n.eq_ignore_ascii_case(name));
    let sysutils = matches!(unit.as_str(), "" | "system.sysutils")
        && builtins::lookup_sysutils(&name.to_ascii_lowercase()).is_some();
    system || sysutils
}

/// The error for a name that nothing has, with what is known about it. `members`: the members
/// the name alone may stand for.
fn not_found(
    name: &str,
    parts: &[String],
    members: &[String],
    reader: &mut Reader,
    provider: &mut dyn SourceProvider,
) -> String {
    let mut out = format!("error: no unit or declaration named `{name}` was found\n");
    if is_built_in(parts) {
        out.push_str(&format!(
            "  = note: `{}` is built into the compiler, which has no declaration of it to show\n",
            parts[parts.len() - 1]
        ));
        return out;
    }
    // `TFoo.Bar`, alone or after the unit
    for from in 0..parts.len() {
        for u in puy_stdlib::unavailable(&parts[from..].join(".")) {
            if from == 0 || parts[..from].join(".").eq_ignore_ascii_case(u.unit) {
                out.push_str(&format!(
                    "  = note: `{}` of `{}` is not provided; use {} instead\n",
                    u.name, u.unit, u.instead
                ));
            }
        }
    }
    if let Some(note) = builtin::no_member(parts) {
        out.push_str(&note);
    }
    // A member that an ancestor may declare
    if let [ty, _] = parts {
        for c in library_units_declaring(ty) {
            let Some(shown) = c.read(reader, provider) else {
                continue;
            };
            for d in shown.unit.decls.iter().filter(|d| d.has_name(ty)) {
                let Some(info) = d.type_info.as_ref().filter(|i| !i.parents.is_empty()) else {
                    continue;
                };
                let parents: Vec<String> = info.parents.iter().map(|p| format!("`{p}`")).collect();
                out.push_str(&format!(
                    "  = note: `{}` of `{}` inherits from {}; try the name of the member there\n",
                    d.names.join(", "),
                    shown.name,
                    parents.join(", ")
                ));
            }
        }
    }
    out.push_str(&members_note(members));
    out
}

#[cfg(test)]
mod tests {
    use super::name_parts;

    // Type arguments and the `&` of an escaped name are left out; what is not a name is refused.
    #[test]
    fn names_are_split() {
        let parts = |n| name_parts(n).map(|p| p.join("|"));
        assert_eq!(
            parts("System.TList<TPair<K, V>>.&Type").as_deref(),
            Some("System|TList|Type")
        );
        for bad in ["", "A..B", "1A", "TList<T", "TList>", "a-b"] {
            assert_eq!(parts(bad), None, "{bad}");
        }
    }
}
