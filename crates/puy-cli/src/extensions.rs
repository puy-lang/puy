//! `puy extensions` (`docs/spec/build.md` 6.6): the extension units of this `puy`, each with the
//! crate it comes from and the capabilities it declares. In a project with `[extensions]` the
//! custom `puy` answers it (`custom::delegate`), so the application's crates are listed.

use puy_core::diagnostics::json::JsonWriter;

use crate::args::{Format, Options};
use crate::manifest::{ExtensionCrate, ExtensionSource, GitRef};

/// The lock file of the extension crates, at the root of the project (`docs/spec/build.md` 6.2).
pub const LOCK_FILE: &str = "puy-extensions.lock";

/// An extension unit as listed.
struct Listed {
    unit: &'static str,
    /// Its crate (`None`: the standard library's), with its version from the lock file
    origin: Option<(ExtensionCrate, Option<String>)>,
    capabilities: &'static [&'static str],
}

pub fn list(opts: &Options) -> u8 {
    let project = crate::manifest::project_extensions("<eval>");
    let lock = project
        .as_ref()
        .and_then(|(root, _)| std::fs::read_to_string(root.join(LOCK_FILE)).ok());
    let mut listed: Vec<Listed> = crate::runtime::extensions()
        .iter()
        .map(|ext| {
            let origin = crate::runtime::extension_crate(ext.unit).map(|name| {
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
                (declared, version)
            });
            Listed {
                unit: ext.unit,
                origin,
                capabilities: ext.capabilities,
            }
        })
        .collect();
    // The application's crates first, each in the order registered
    listed.sort_by_key(|l| l.origin.is_none());
    if opts.format == Format::Json {
        println!("{}", json(&listed));
    } else {
        print!("{}", text(&listed));
    }
    0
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
                Some((c, version)) => match version {
                    Some(v) => format!("{} {v} ({})", c.name, source_text(c)),
                    None => format!("{} ({})", c.name, source_text(c)),
                },
                None => "standard library (through puy-host)".to_string(),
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
        w.field_string("unit", l.unit);
        match &l.origin {
            None => {
                w.field_null("crate");
            }
            Some((c, version)) => {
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
        for c in l.capabilities {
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
