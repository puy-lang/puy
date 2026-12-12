//! The settings of the user that apply to every package: `config.toml` in `PUY_HOME` and the
//! environment variables (requirements §9.8; `docs/spec/packages.md` 6.1, 6.8).
//!
//! `config.toml` holds `[sources]` like `puy.toml`, and `[cache]` (`docs/spec/packages.md` 6.9).
//! `PUY_SOURCE_<NAME>` replaces where a named source is, and `PUY_OFFLINE=1` keeps the commands
//! off the network.

use crate::manifest::{NamedSource, SourceLocation, http_url};
use std::path::PathBuf;
use std::sync::OnceLock;

/// What `config.toml` says.
#[derive(Debug, Default)]
pub struct UserConfig {
    /// The path of `config.toml` as shown in the errors (`None` without a home directory)
    pub shown: Option<String>,
    /// `[sources]`, the paths made absolute
    pub sources: Vec<NamedSource>,
    pub default_source: Option<String>,
    /// `cache.max-age`: the days after which an unused entry of the cache is removed (0: never)
    pub max_age: Option<u64>,
    /// What is wrong in it, in English (reported by `deps` as E2513)
    pub errors: Vec<String>,
}

/// The directory of puy's own files as given (`PUY_HOME`, else `.puy` in the home directory;
/// requirements §9.8).
pub fn puy_home_as_given() -> Option<PathBuf> {
    match std::env::var_os("PUY_HOME").filter(|h| !h.is_empty()) {
        Some(h) => Some(h.into()),
        None => {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .filter(|h| !h.is_empty())?;
            Some(PathBuf::from(home).join(".puy"))
        }
    }
}

/// The directory of puy's own files, absolute (a relative `PUY_HOME` is from the working
/// directory).
pub fn puy_home() -> Option<PathBuf> {
    let dir = puy_home_as_given()?;
    if dir.is_absolute() {
        Some(dir)
    } else {
        Some(std::env::current_dir().ok()?.join(dir))
    }
}

/// The user's `config.toml`, read once.
pub fn user() -> &'static UserConfig {
    static USER: OnceLock<UserConfig> = OnceLock::new();
    USER.get_or_init(|| match (puy_home_as_given(), puy_home()) {
        (Some(given), Some(home)) => read(&given, &home),
        _ => UserConfig::default(),
    })
}

/// Reads `config.toml` in `home` (shown from `given`): none is the same as an empty one.
fn read(given: &std::path::Path, home: &std::path::Path) -> UserConfig {
    let path = home.join("config.toml");
    let shown = crate::deps::join(&given.to_string_lossy(), "config.toml");
    let mut config = UserConfig {
        shown: Some(shown),
        ..UserConfig::default()
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return config,
        Err(e) => {
            config.errors.push(format!(
                "cannot read it: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            ));
            return config;
        }
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        config.errors.push("it is not valid UTF-8".to_string());
        return config;
    };
    parse(text, &home.to_string_lossy(), &mut config);
    config
}

/// Reads the text of `config.toml` whose directory is `dir` into `config`.
fn parse(text: &str, dir: &str, config: &mut UserConfig) {
    use puy_toml::Value;
    let root = match puy_toml::parse(text) {
        Ok(root) => root,
        Err(e) => {
            config.errors.push(format!("invalid TOML: {}", e.message));
            return;
        }
    };
    for (key, item) in root.iter() {
        if key == "cache" {
            cache(&item.value, config);
            continue;
        }
        if key != "sources" {
            config.errors.push(format!("unknown key `{key}`"));
            continue;
        }
        let Value::Table(t) = &item.value else {
            config.errors.push("`sources` must be a table".to_string());
            continue;
        };
        for (name, item) in t.iter() {
            if name == "default" {
                match &item.value {
                    Value::String(s) => config.default_source = Some(s.clone()),
                    _ => config
                        .errors
                        .push("`sources.default` must be a string".to_string()),
                }
                continue;
            }
            match source(name, &item.value, dir) {
                Ok(location) => config.sources.push(NamedSource {
                    name: name.to_string(),
                    location,
                }),
                Err(why) => config.errors.push(why),
            }
        }
    }
    if let Some(d) = &config.default_source
        && !config.sources.iter().any(|s| &s.name == d)
    {
        config
            .errors
            .push(format!("unknown source `{d}` in `sources.default`"));
        config.default_source = None;
    }
}

/// `[cache]` of `config.toml` (`docs/spec/packages.md` 6.9).
fn cache(value: &puy_toml::Value, config: &mut UserConfig) {
    use puy_toml::Value;
    let Value::Table(t) = value else {
        config.errors.push("`cache` must be a table".to_string());
        return;
    };
    for (key, item) in t.iter() {
        if key != "max-age" {
            config
                .errors
                .push(format!("unknown key `{key}` in `cache`"));
            continue;
        }
        match &item.value {
            Value::Integer(n) if *n >= 0 => config.max_age = Some(*n as u64),
            _ => config
                .errors
                .push("`cache.max-age` must be a whole number of days (0 or more)".to_string()),
        }
    }
}

/// A source of `[sources]` in `config.toml`: a table with `path` or `url`.
fn source(name: &str, value: &puy_toml::Value, dir: &str) -> Result<SourceLocation, String> {
    use puy_toml::Value;
    let shown = format!("`sources.{name}`");
    let Value::Table(t) = value else {
        return Err(format!("{shown} must be a table"));
    };
    let mut location = None;
    for (key, item) in t.iter() {
        let Value::String(s) = &item.value else {
            return Err(format!("`{key}` of {shown} must be a string"));
        };
        let l = match key {
            "path" => SourceLocation::Path(crate::deps::join(dir, s)),
            "url" => SourceLocation::Url(http_url(s).ok_or_else(|| {
                format!("`url` of {shown} must start with `http://` or `https://`")
            })?),
            _ => return Err(format!("unknown key `{key}` in {shown}")),
        };
        if location.replace(l).is_some() {
            return Err(format!("{shown} has both `path` and `url`"));
        }
    }
    location.ok_or_else(|| format!("{shown} needs `path` or `url`"))
}

/// The environment variable that replaces where the source `name` is: `PUY_SOURCE_` and the
/// name in ASCII capitals with `-` as `_` (`team-mirror` is `PUY_SOURCE_TEAM_MIRROR`).
pub fn source_variable(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c == '-' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect();
    format!("PUY_SOURCE_{name}")
}

/// Where `PUY_SOURCE_<NAME>` puts the source `name`, if it is set: a URL of `http://` or
/// `https://` is an HTTP index, anything else the directory of a local repository (from the
/// working directory). `None` when it is not set or empty.
pub fn source_override(name: &str) -> Option<SourceLocation> {
    let value = std::env::var(source_variable(name)).ok()?;
    if value.is_empty() {
        return None;
    }
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return http_url(&value).map(SourceLocation::Url);
    }
    let cwd = std::env::current_dir().ok()?;
    Some(SourceLocation::Path(crate::deps::join(
        &cwd.to_string_lossy(),
        &value,
    )))
}

/// `PUY_OFFLINE`: anything but empty and `0` keeps the commands off the network
/// (`docs/spec/packages.md` 6.8).
pub fn offline_by_environment() -> bool {
    std::env::var_os("PUY_OFFLINE").is_some_and(|v| !v.is_empty() && v != "0")
}

#[cfg(test)]
mod tests {
    use super::{UserConfig, parse, source_variable};
    use crate::manifest::SourceLocation;

    // The sources of `config.toml`: paths from its directory, URLs ending with `/`.
    #[test]
    fn sources_of_config() {
        let mut c = UserConfig::default();
        parse(
            "[sources]\nteam = { url = \"https://example.com/puy\" }\nlocal = { path = \"repo\" }\ndefault = \"team\"\n",
            "/home/u/.puy",
            &mut c,
        );
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        assert_eq!(c.default_source.as_deref(), Some("team"));
        assert_eq!(
            c.sources[0].location,
            SourceLocation::Url("https://example.com/puy/".into())
        );
        assert_eq!(
            c.sources[1].location,
            SourceLocation::Path("/home/u/.puy/repo".into())
        );
    }

    // The errors of `config.toml` say what is wrong.
    #[test]
    fn errors_of_config() {
        for (text, why) in [
            ("caches = 1\n", "unknown key `caches`"),
            ("cache = 1\n", "`cache` must be a table"),
            ("[cache]\nmaxage = 1\n", "unknown key `maxage` in `cache`"),
            (
                "[cache]\nmax-age = -1\n",
                "`cache.max-age` must be a whole number of days (0 or more)",
            ),
            (
                "[cache]\nmax-age = \"90\"\n",
                "`cache.max-age` must be a whole number of days (0 or more)",
            ),
            ("[sources]\na = 1\n", "`sources.a` must be a table"),
            (
                "[sources]\na = { url = \"ftp://x\" }\n",
                "`url` of `sources.a` must start with `http://` or `https://`",
            ),
            (
                "[sources]\na = { path = \"x\", url = \"http://x\" }\n",
                "`sources.a` has both `path` and `url`",
            ),
            ("[sources]\na = {}\n", "`sources.a` needs `path` or `url`"),
            (
                "[sources]\ndefault = \"b\"\n",
                "unknown source `b` in `sources.default`",
            ),
        ] {
            let mut c = UserConfig::default();
            parse(text, "/h", &mut c);
            assert_eq!(c.errors, vec![why.to_string()], "{text}");
        }
    }

    // `cache.max-age` gives the days, 0 included.
    #[test]
    fn max_age_of_config() {
        for (text, days) in [
            ("[cache]\nmax-age = 30\n", Some(30)),
            ("[cache]\nmax-age = 0\n", Some(0)),
            ("", None),
        ] {
            let mut c = UserConfig::default();
            parse(text, "/h", &mut c);
            assert!(c.errors.is_empty(), "{text}: {:?}", c.errors);
            assert_eq!(c.max_age, days, "{text}");
        }
    }

    // The names of the environment variables of the sources.
    #[test]
    fn source_variables() {
        assert_eq!(source_variable("team-mirror"), "PUY_SOURCE_TEAM_MIRROR");
        assert_eq!(source_variable("local"), "PUY_SOURCE_LOCAL");
    }
}
