//! `puy extensions` (`docs/spec/build.md` 6.6): the extension units of this `puy`, each with the
//! crate it comes from and the capabilities it declares. In a project with `[extensions]` the
//! custom `puy` answers it (`custom::delegate`), so the application's crates are listed. The units
//! of the prebuilt extensions (6.9) are listed too.

use puy_core::diagnostics::Diagnostic;
use puy_core::diagnostics::json::JsonWriter;

use crate::args::{Format, Options};
use crate::manifest::{ExtensionCrate, ExtensionSource, GitRef};

/// The lock file of the extension crates, at the root of the project (`docs/spec/build.md` 6.2).
pub const LOCK_FILE: &str = "puy-extensions.lock";

/// An extension unit as listed.
struct Listed {
    unit: String,
    origin: Origin,
    capabilities: Vec<String>,
}

/// What an extension unit is of.
enum Origin {
    StandardLibrary,
    /// A crate, with its version from the lock file
    Crate(ExtensionCrate, Option<String>),
    /// A prebuilt extension
    Prebuilt {
        name: String,
        version: String,
        /// As written in `puy.toml`
        path: String,
        targets: Vec<String>,
    },
}

pub fn list(opts: &Options) -> u8 {
    let project = crate::manifest::project_extensions("<eval>");
    let lock = project
        .as_ref()
        .and_then(|(root, _)| std::fs::read_to_string(root.join(LOCK_FILE)).ok());
    let mut listed: Vec<Listed> = crate::runtime::extensions()
        .iter()
        .map(|ext| {
            let origin = match crate::runtime::extension_crate(ext.unit) {
                None => Origin::StandardLibrary,
                Some(name) => {
                    let declared = project
                        .as_ref()
                        .and_then(|(_, crates)| crates.iter().find(|c| c.name == name).cloned())
                        .unwrap_or_else(|| ExtensionCrate {
                            name: name.to_string(),
                            version: None,
                            source: ExtensionSource::Registry,
                            features: Vec::new(),
                        });
                    let version = lock.as_deref().and_then(|l| locked_version(l, name));
                    Origin::Crate(declared, version)
                }
            };
            Listed {
                unit: ext.unit.to_string(),
                origin,
                capabilities: ext.capabilities.iter().map(|c| c.to_string()).collect(),
            }
        })
        .collect();
    match prebuilt() {
        Ok(units) => listed.extend(units),
        Err((diagnostics, files)) => {
            let sources = crate::source_map(&files);
            crate::output::emit_diagnostics(&diagnostics, &sources, opts, false, None);
            return 1;
        }
    }
    // The application's first (its crates, then the prebuilt ones), each in the order registered
    listed.sort_by_key(|l| match l.origin {
        Origin::Crate(..) => 0,
        Origin::Prebuilt { .. } => 1,
        Origin::StandardLibrary => 2,
    });
    if opts.format == Format::Json {
        println!("{}", json(&listed));
    } else {
        print!("{}", text(&listed));
    }
    0
}

/// Diagnostics, with the files they point into.
type Errors = (Vec<Diagnostic>, Vec<(String, Vec<u8>)>);

/// The units of the prebuilt extensions of the project of the working directory (none with errors
/// in `puy.toml`, as the crates).
fn prebuilt() -> Result<Vec<Listed>, Errors> {
    let Some(loaded) = crate::manifest::load_package() else {
        return Ok(Vec::new());
    };
    if loaded.diagnostics.iter().any(Diagnostic::is_error) {
        return Ok(Vec::new());
    }
    let (root, declared) = match (&loaded.workspace, &loaded.manifest) {
        (Some(ws), _) => (ws.root.clone(), &ws.table.prebuilt),
        (None, Some(m)) => {
            let levels = crate::manifest::find_package_root("<eval>").map_or(0, |r| r.levels);
            (puy_core::driver::root_prefix("", levels), &m.prebuilt)
        }
        (None, None) => return Ok(Vec::new()),
    };
    let found = crate::prebuilt::load(&root, declared).map_err(|d| (d, loaded.files))?;
    Ok(found
        .iter()
        .flat_map(|p| {
            p.package.units().map(|(unit, capabilities)| Listed {
                unit: unit.to_string(),
                origin: Origin::Prebuilt {
                    name: p.declared.name.clone(),
                    version: p.package.version.to_string(),
                    path: p.declared.path.clone(),
                    targets: p.package.targets().map(str::to_string).collect(),
                },
                capabilities: capabilities.to_vec(),
            })
        })
        .collect())
}

/// The version of the package `name` in the Cargo lock file `lock`: the one the custom `puy`
/// depends on (`name 1.2.3` in its `dependencies` when the lock file has two versions), else the
/// only one.
fn locked_version(lock: &str, name: &str) -> Option<String> {
    let root = puy_toml::parse(lock).ok()?;
    let puy_toml::Value::Array(packages) = &root.get("package")?.value else {
        return None;
    };
    let tables: Vec<&puy_toml::Table> = packages
        .items()
        .iter()
        .filter_map(|p| match &p.value {
            puy_toml::Value::Table(t) => Some(t),
            _ => None,
        })
        .collect();
    let field = |t: &puy_toml::Table, k: &str| match t.get(k).map(|i| &i.value) {
        Some(puy_toml::Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let named: Vec<String> = tables
        .iter()
        .filter(|t| field(t, "name").as_deref() == Some(name))
        .filter_map(|t| field(t, "version"))
        .collect();
    if let [only] = &named[..] {
        return Some(only.clone());
    }
    let custom = tables
        .iter()
        .find(|t| field(t, "name").as_deref() == Some("puy-custom"))?;
    let puy_toml::Value::Array(deps) = &custom.get("dependencies")?.value else {
        return None;
    };
    deps.items().iter().find_map(|d| match &d.value {
        puy_toml::Value::String(s) => {
            let mut parts = s.split(' ');
            (parts.next() == Some(name))
                .then(|| parts.next().map(str::to_string))
                .flatten()
        }
        _ => None,
    })
}

/// Where a crate comes from, as the text shows it.
fn source_text(c: &ExtensionCrate) -> String {
    match &c.source {
        ExtensionSource::Registry => "crates.io".to_string(),
        ExtensionSource::Path(p) => format!("path `{p}`"),
        ExtensionSource::Git { url, reference } => match reference {
            GitRef::Head => format!("git `{url}`"),
            GitRef::Tag(t) => format!("git `{url}` tag `{t}`"),
            GitRef::Rev(r) => format!("git `{url}` rev `{r}`"),
            GitRef::Branch(b) => format!("git `{url}` branch `{b}`"),
        },
    }
}

/// The text: a heading and a line for each unit, in columns.
fn text(listed: &[Listed]) -> String {
    let rows: Vec<[String; 3]> = listed
        .iter()
        .map(|l| {
            let origin = match &l.origin {
                Origin::Crate(c, version) => match version {
                    Some(v) => format!("{} {v} ({})", c.name, source_text(c)),
                    None => format!("{} ({})", c.name, source_text(c)),
                },
                Origin::Prebuilt {
                    name,
                    version,
                    path,
                    ..
                } => format!("{name} {version} (prebuilt `{path}`)"),
                Origin::StandardLibrary => "standard library (through puy-host)".to_string(),
            };
            let capabilities = if l.capabilities.is_empty() {
                "-".to_string()
            } else {
                l.capabilities.join(", ")
            };
            [l.unit.to_string(), origin, capabilities]
        })
        .collect();
    let heading = ["unit", "crate", "capabilities"].map(str::to_string);
    let width = |i: usize| {
        rows.iter()
            .chain([&heading])
            .map(|r| r[i].chars().count())
            .max()
            .unwrap_or(0)
    };
    let (w0, w1) = (width(0), width(1));
    let mut out = String::new();
    for r in std::iter::once(&heading).chain(&rows) {
        out.push_str(&format!("{:<w0$}  {:<w1$}  {}\n", r[0], r[1], r[2]));
    }
    out
}

/// `puy.extensions/1`.
fn json(listed: &[Listed]) -> String {
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.extensions/1");
    w.field_array("extensions");
    for l in listed {
        w.begin_object();
        w.field_string("unit", &l.unit);
        match &l.origin {
            Origin::StandardLibrary => {
                w.field_null("crate");
            }
            Origin::Prebuilt {
                name,
                version,
                path,
                targets,
            } => {
                w.field_object("crate");
                w.field_string("name", name);
                w.field_string("version", version);
                w.field_string("source", "prebuilt");
                w.field_string("prebuilt", path);
                w.field_array("targets");
                for t in targets {
                    w.string(t);
                }
                w.end_array().end_field();
                w.end_object().end_field();
            }
            Origin::Crate(c, version) => {
                w.field_object("crate");
                w.field_string("name", &c.name);
                w.field_opt_string("version", version.as_deref());
                match &c.source {
                    ExtensionSource::Registry => {
                        w.field_string("source", "crates.io");
                    }
                    ExtensionSource::Path(p) => {
                        w.field_string("source", "path");
                        w.field_string("path", p);
                    }
                    ExtensionSource::Git { url, reference } => {
                        w.field_string("source", "git");
                        w.field_string("git", url);
                        match reference {
                            GitRef::Head => {}
                            GitRef::Tag(t) => {
                                w.field_string("tag", t);
                            }
                            GitRef::Rev(r) => {
                                w.field_string("rev", r);
                            }
                            GitRef::Branch(b) => {
                                w.field_string("branch", b);
                            }
                        }
                    }
                }
                w.end_object().end_field();
            }
        }
        w.field_array("capabilities");
        for c in &l.capabilities {
            w.string(c);
        }
        w.end_array().end_field();
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::locked_version;

    // With two versions of a crate in the lock file, the one the custom puy depends on is shown;
    // with one, that one.
    #[test]
    fn locked_version_of_the_custom_puy() {
        let lock = r#"
[[package]]
name = "greet"
version = "0.1.0"

[[package]]
name = "greet"
version = "0.2.0"

[[package]]
name = "puy-custom"
version = "0.0.0"
dependencies = ["greet 0.2.0", "zip"]

[[package]]
name = "zip"
version = "1.0.0"
"#;
        assert_eq!(locked_version(lock, "greet").as_deref(), Some("0.2.0"));
        assert_eq!(locked_version(lock, "zip").as_deref(), Some("1.0.0"));
        assert_eq!(locked_version(lock, "tar"), None);
    }
}
