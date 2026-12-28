//! The size of the cache (`docs/spec/packages.md` 6.9, 9.9): what has not been used for a while
//! is removed automatically, and `puy cache clean` / `prune` / `info` remove and show it by hand.
//!
//! The cache is made of entries: a file (an archive) or a directory (a Git repository, the copy
//! of an HTTP index). When an entry is used, its modification time (for a directory, the time of
//! the file `.puy-used` in it) is set to now, at most once a day; an entry whose time is older
//! than the age given is removed. No file is shared between the entries, so that two puy running
//! at the same time never lose each other's records.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The file in a directory entry whose modification time is when the entry was last used.
const USED: &str = ".puy-used";

/// The file of the cache whose modification time is when it was last cleaned automatically.
const LAST_CLEAN: &str = "last-clean";

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The age after which an unused entry is removed when `config.toml` does not say.
pub const DEFAULT_MAX_AGE_DAYS: u64 = 90;

/// How the entries of a place of the cache are laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Each file is an entry
    Files,
    /// Each directory is an entry
    Dirs,
    /// Each file of each directory is an entry (`git/archives/<hash of the URL>/<commit>.tar.gz`)
    FilesInDirs,
}

/// A kind of entries, as `puy cache info` shows them, and where they are.
struct Kind {
    name: &'static str,
    places: &'static [(&'static str, Shape)],
}

/// The kinds, in the order shown (`docs/spec/packages.md` 6.9).
const KINDS: &[Kind] = &[
    Kind {
        name: "archives",
        places: &[("archives", Shape::Files)],
    },
    Kind {
        name: "git",
        places: &[
            ("git/db", Shape::Dirs),
            ("git/archives", Shape::FilesInDirs),
        ],
    },
    Kind {
        name: "index",
        places: &[("index", Shape::Dirs)],
    },
    Kind {
        name: "scripts",
        places: &[("scripts", Shape::Files)],
    },
    Kind {
        name: "build",
        places: &[("build", Shape::Dirs)],
    },
    // The custom `puy` of each application, Cargo's `target` of each version of puy
    // (`docs/spec/build.md` 6.5), and the declarations of the prebuilt extensions (6.9)
    Kind {
        name: "extensions",
        places: &[
            ("extensions", Shape::Dirs),
            ("cargo-target", Shape::Dirs),
            ("prebuilt", Shape::Files),
        ],
    },
];

/// The directory of the cache (`cache` in `PUY_HOME`), absolute.
pub fn dir() -> Option<PathBuf> {
    crate::config::puy_home().map(|h| h.join("cache"))
}

/// Records that the file `path` of the cache was used now (at most once a day).
pub fn touch(path: &Path) {
    let Ok(m) = std::fs::metadata(path) else {
        return;
    };
    if m.modified().is_ok_and(|t| age(t, SystemTime::now()) < DAY) {
        return;
    }
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Records that the directory `dir` of the cache was used now (at most once a day).
pub fn touch_dir(dir: &Path) {
    touch_in(dir, USED);
}

/// Records that the directory `dir` was used now (at most once a day), by the time of the file
/// `name` in it.
pub fn touch_in(dir: &Path, name: &str) {
    let used = dir.join(name);
    if used.exists() {
        touch(&used);
    } else if dir.is_dir() {
        // Made now, so its time is now
        let _ = std::fs::File::create(&used);
    }
}

/// How long ago `t` was (none when it is in the future).
pub fn age(t: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(t).unwrap_or_default()
}

/// An entry of the cache.
struct Entry {
    kind: usize,
    path: PathBuf,
    is_dir: bool,
}

impl Entry {
    /// When it was last used.
    fn used(&self) -> Option<SystemTime> {
        if self.is_dir
            && let Ok(t) = std::fs::metadata(self.path.join(USED)).and_then(|m| m.modified())
        {
            return Some(t);
        }
        std::fs::symlink_metadata(&self.path)
            .and_then(|m| m.modified())
            .ok()
    }

    /// The bytes of its files.
    fn bytes(&self) -> u64 {
        size(&self.path)
    }
}

/// The bytes of the files of `path` (a file, or a directory and everything in it; links are not
/// followed).
pub fn size(path: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !m.is_dir() {
        return m.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|e| size(&e.path())).sum())
        .unwrap_or(0)
}

/// The entries of the cache `cache`, by kind, in the order of their paths.
fn entries(cache: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    for (kind, k) in KINDS.iter().enumerate() {
        for (place, shape) in k.places {
            let dir = cache.join(place);
            let mut push = |path: PathBuf, is_dir: bool| {
                out.push(Entry { kind, path, is_dir });
            };
            for (path, is_dir) in children(&dir) {
                match shape {
                    Shape::Files | Shape::Dirs => push(path, is_dir),
                    Shape::FilesInDirs if is_dir => {
                        for (p, d) in children(&path) {
                            push(p, d);
                        }
                    }
                    // A file where a directory is expected: an entry all the same
                    Shape::FilesInDirs => push(path, false),
                }
            }
        }
    }
    out
}

/// What is in `dir` (with whether each is a directory), in the order of the paths.
fn children(dir: &Path) -> Vec<(PathBuf, bool)> {
    let mut out: Vec<(PathBuf, bool)> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| {
                    let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
                    (e.path(), is_dir)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// A number of entries and their bytes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Amount {
    pub items: u64,
    pub bytes: u64,
}

impl Amount {
    fn add(&mut self, bytes: u64) {
        self.items += 1;
        self.bytes += bytes;
    }
}

/// The entries of each kind (`puy cache info`): the names of the kinds and their amounts.
pub fn info(cache: &Path) -> Vec<(&'static str, Amount)> {
    let mut out: Vec<(&'static str, Amount)> =
        KINDS.iter().map(|k| (k.name, Amount::default())).collect();
    for e in entries(cache) {
        out[e.kind].1.add(e.bytes());
    }
    out
}

/// Removes the entries not used for `max_age` or more (all of them for zero): what was removed.
pub fn prune(cache: &Path, max_age: Duration, now: SystemTime) -> Amount {
    let mut removed = Amount::default();
    for e in entries(cache) {
        let old = max_age.is_zero() || e.used().is_none_or(|t| age(t, now) >= max_age);
        if !old {
            continue;
        }
        let bytes = e.bytes();
        if remove(&e) {
            removed.add(bytes);
        }
    }
    // The directories of the Git archives left empty (one still in use is not empty)
    for (dir, is_dir) in children(&cache.join("git").join("archives")) {
        if is_dir {
            let _ = std::fs::remove_dir(dir);
        }
    }
    removed
}

/// The name `remove` gives an entry named `name` before removing it: `<name>.del<number>`
/// ([`crate::temporary::process_number`]).
pub fn removed_name(name: &str) -> String {
    format!("{name}.del{}", crate::temporary::process_number())
}

/// Whether `name` is one `removed_name` gave.
pub fn is_removed_name(name: &str) -> bool {
    name.rsplit_once(".del")
        .is_some_and(|(_, pid)| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
}

/// Removes an entry: renamed first, so that no puy finds half of it under its name. An entry
/// that cannot be removed (a file still open on Windows) keeps the new name and its time, and is
/// removed by a later cleaning.
fn remove(e: &Entry) -> bool {
    let name = e
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let target = if is_removed_name(&name) {
        e.path.clone()
    } else {
        let gone = e.path.with_file_name(removed_name(&name));
        if std::fs::rename(&e.path, &gone).is_err() {
            return false;
        }
        gone
    };
    if e.is_dir {
        std::fs::remove_dir_all(&target).is_ok()
    } else {
        std::fs::remove_file(&target).is_ok()
    }
}

/// The automatic cleaning at the end of the commands that read the cache: at most once a day,
/// removes what has not been used for `cache.max-age` days of `config.toml` (90 when it does not
/// say; never for 0).
pub fn clean_automatically() {
    let Some(cache) = dir() else {
        return;
    };
    let user = crate::config::user();
    if !user.errors.is_empty() {
        return;
    }
    let days = user.max_age.unwrap_or(DEFAULT_MAX_AGE_DAYS);
    if days == 0 || !cache.is_dir() {
        return;
    }
    let now = SystemTime::now();
    let marker = cache.join(LAST_CLEAN);
    if let Ok(t) = std::fs::metadata(&marker).and_then(|m| m.modified())
        && now.duration_since(t).is_ok_and(|a| a < DAY)
    {
        return;
    }
    let Ok(f) = std::fs::File::create(&marker) else {
        return;
    };
    // Set explicitly: truncating an empty file need not change its time on every OS
    let _ = f.set_modified(now);
    prune(cache.as_path(), days_of(days), now);
}

/// `days` days.
pub fn days_of(days: u64) -> Duration {
    DAY.saturating_mul(u32::try_from(days).unwrap_or(u32::MAX))
}

/// A number of bytes as people read it: `512 B`, `1.5 KiB`, `20.0 MiB`.
pub fn shown_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// `puy cache clean` / `prune` / `info` (`docs/spec/packages.md` 9.9).
pub fn run(command: crate::args::CacheCommand, opts: &crate::args::Options) -> u8 {
    use crate::args::{CacheCommand, Format};
    use puy_core::diagnostics::json::json_string;
    let (Some(given), Some(cache)) = (crate::config::puy_home_as_given(), dir()) else {
        eprintln!(
            "error: the cache has no directory: there is no home directory\n  = note: set `PUY_HOME` to the directory for the cache of puy"
        );
        return 1;
    };
    let shown = crate::deps::join(&given.to_string_lossy(), "cache");
    // The days of `config.toml`, for the commands that use them
    let configured = || {
        let user = crate::config::user();
        match user.errors.first() {
            Some(why) => {
                let d = puy_core::diagnostics::Diagnostic::new(
                    puy_core::diagnostics::Code::E(2513),
                    puy_core::diagnostics::Severity::Error,
                    format!(
                        "invalid `{}`: {why}",
                        user.shown.clone().unwrap_or_default()
                    ),
                    puy_core::diagnostics::Stage::Driver,
                );
                crate::output::emit_standalone(&d, opts, opts.format == Format::Json);
                None
            }
            None => Some(user.max_age.unwrap_or(DEFAULT_MAX_AGE_DAYS)),
        }
    };
    let amount_json = |a: Amount| format!("{{\"items\":{},\"bytes\":{}}}", a.items, a.bytes);
    let items = |n: u64| format!("{n} item{}", if n == 1 { "" } else { "s" });
    let (name, removed) = match command {
        CacheCommand::Info => {
            let Some(days) = configured() else {
                return 1;
            };
            let kinds = info(&cache);
            let mut total = Amount::default();
            for (_, a) in &kinds {
                total.items += a.items;
                total.bytes += a.bytes;
            }
            match opts.format {
                Format::Json => {
                    let list: Vec<String> = kinds
                        .iter()
                        .map(|(k, a)| {
                            format!(
                                "{{\"kind\":{},\"items\":{},\"bytes\":{}}}",
                                json_string(k),
                                a.items,
                                a.bytes
                            )
                        })
                        .collect();
                    println!(
                        "{{\"schema\":\"puy.cache/1\",\"command\":\"info\",\"cache\":{},\"max_age\":{days},\"kinds\":[{}],\"total\":{}}}",
                        json_string(&shown),
                        list.join(","),
                        amount_json(total)
                    );
                }
                Format::Text => {
                    println!("cache `{shown}`");
                    for (k, a) in kinds.iter().chain([("total", total)].iter()) {
                        println!(
                            "  {k:<10}{:>11}{:>12}",
                            items(a.items),
                            shown_bytes(a.bytes)
                        );
                    }
                    if days == 0 {
                        println!("automatic cleaning is off (`cache.max-age = 0`)");
                    } else {
                        println!("what has not been used for {days} days is removed automatically");
                    }
                }
            }
            return 0;
        }
        CacheCommand::Clean => ("clean", prune(&cache, Duration::ZERO, SystemTime::now())),
        CacheCommand::Prune { max_age } => {
            let days = match max_age {
                Some(d) => d,
                None => match configured() {
                    Some(0) => DEFAULT_MAX_AGE_DAYS,
                    Some(d) => d,
                    None => return 1,
                },
            };
            ("prune", prune(&cache, days_of(days), SystemTime::now()))
        }
    };
    match opts.format {
        Format::Json => println!(
            "{{\"schema\":\"puy.cache/1\",\"command\":\"{name}\",\"cache\":{},\"removed\":{}}}",
            json_string(&shown),
            amount_json(removed)
        ),
        Format::Text => eprintln!(
            "removed {} ({}) from `{shown}`",
            items(removed.items),
            shown_bytes(removed.bytes)
        ),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    // The names `remove` gives are known again, and no other name is taken for one.
    #[test]
    fn removed_names() {
        assert!(is_removed_name(&removed_name("0aa1")));
        for name in ["0aa1", "a.delta", "a.del", "a.del12x"] {
            assert!(!is_removed_name(name), "{name}");
        }
    }

    // Sizes are shown in bytes below 1 KiB and with one decimal in the larger units.
    #[test]
    fn sizes_as_shown() {
        for (bytes, shown) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KiB"),
            (1536, "1.5 KiB"),
            (20 * 1024 * 1024, "20.0 MiB"),
            (3 * 1024 * 1024 * 1024, "3.0 GiB"),
        ] {
            assert_eq!(shown_bytes(bytes), shown, "{bytes}");
        }
    }
}
