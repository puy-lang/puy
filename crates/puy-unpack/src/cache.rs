//! The cache of unpacked files (`docs/spec/build.md` 7.4): on Windows and macOS, and on Linux
//! where the memory cannot be used. Each is a file named by its SHA-256, checked (length and
//! SHA-256) before every use and unpacked again when it differs. The one that uses a file makes
//! its time of change new at most once a day, and then removes the files of the folder unused for
//! 90 days.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::Content;

/// How long a file of the cache stays unused before it is removed.
const UNUSED: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// How old the time of change of the file in use gets before it is made new.
const REFRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// The environment variable that moves the folder of the cache.
pub const FOLDER_VAR: &str = if cfg!(windows) {
    "LOCALAPPDATA"
} else if cfg!(target_os = "macos") {
    "HOME"
} else {
    "XDG_CACHE_HOME"
};

/// The folder of the cache: `%LOCALAPPDATA%\puy\unpacked` on Windows,
/// `~/Library/Caches/puy/unpacked` on macOS, `$XDG_CACHE_HOME/puy/unpacked` (or
/// `~/.cache/puy/unpacked`) elsewhere. The error is why there is none for `what`.
pub fn dir(what: &str) -> Result<PathBuf, String> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let home = |folder: &str| var("HOME").map(|h| PathBuf::from(h).join(folder));
    let (base, name) = if cfg!(windows) {
        (var("LOCALAPPDATA").map(PathBuf::from), "LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        (home("Library/Caches"), "HOME")
    } else {
        let xdg = var("XDG_CACHE_HOME").map(PathBuf::from);
        (xdg.or_else(|| home(".cache")), "HOME")
    };
    base.map(|b| b.join("puy").join("unpacked"))
        .ok_or_else(|| format!("there is no folder to unpack {what} into (`{name}` is not set)"))
}

/// Why a file is not in the cache.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure<E> {
    /// Its content cannot be had: what the caller's function said
    Content(E),
    /// It cannot be written, and why
    Write(String),
}

/// The file of `content` in the cache folder `dir`, with the ending `suffix` of its name: the one
/// already there when its length and SHA-256 are right, else what `unpack` gives, written there.
pub fn file<E>(
    dir: &Path,
    content: &Content,
    suffix: &str,
    unpack: impl FnOnce() -> Result<Vec<u8>, E>,
) -> Result<PathBuf, Failure<E>> {
    let name = format!("{}{suffix}", puy_host::hex(&content.sha256));
    let path = dir.join(&name);
    if verified(&path, content) {
        refresh(dir, &path);
        return Ok(path);
    }
    let bytes = unpack().map_err(Failure::Content)?;
    let cannot = |what: &Path, e: std::io::Error| {
        Failure::Write(format!(
            "cannot write `{}`: {}",
            what.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        ))
    };
    std::fs::create_dir_all(dir).map_err(|e| cannot(dir, e))?;
    // Written whole under another name, then renamed: a file cut short is never used
    let temp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    write_executable(&temp, &bytes).map_err(|e| cannot(&temp, e))?;
    let path = match std::fs::rename(&temp, &path) {
        Ok(()) => path,
        // Windows does not replace a file in use: mostly another process put the same there first
        // and uses it, and then it is used and ours goes
        Err(_) if verified(&path, content) => {
            let _ = std::fs::remove_file(&temp);
            path
        }
        // Else the new one is used under its own name, and goes away with the unused files
        Err(_) => temp,
    };
    refresh(dir, &path);
    Ok(path)
}

/// Whether the file `path` has `content`.
fn verified(path: &Path, content: &Content) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == content.len)
        && std::fs::read(path).is_ok_and(|b| Content::of(&b) == *content)
}

/// Writes `bytes` to the new file `path`, which the owner can run.
fn write_executable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Makes the time of change of `path` new when it is a day old, and then removes the files of
/// `dir` unused for 90 days. Failures are ignored: the cache only saves time.
fn refresh(dir: &Path, path: &Path) {
    let now = SystemTime::now();
    let age = |p: &Path| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
    };
    if age(path).is_none_or(|a| a < REFRESH) {
        return;
    }
    // Opened only to change its times: a runtime that runs cannot be opened to write
    let mut options = std::fs::File::options();
    #[cfg(unix)]
    options.read(true);
    // `FILE_WRITE_ATTRIBUTES`
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::access_mode(&mut options, 0x100);
    if let Ok(file) = options.open(path) {
        let _ = file.set_modified(now);
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        if p != path && age(&p).is_some_and(|a| a >= UNUSED) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNTIME: &[u8] = b"the runtime";

    /// The file of [`RUNTIME`] in `dir`; `unpacked`: whether it may have to be written.
    fn runtime(dir: &Path, unpacked: bool) -> PathBuf {
        file(dir, &Content::of(RUNTIME), ".exe", || {
            assert!(unpacked, "not unpacked again");
            Ok::<_, ()>(RUNTIME.to_vec())
        })
        .expect("in the cache")
    }

    /// An empty folder for one test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("puy-unpack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    // The file is written under the name of its SHA-256 the first time, taken from there the next
    // time without unpacking, and unpacked again when it has changed.
    #[test]
    fn unpacked_once_and_again_when_changed() {
        let dir = folder("cache");
        let path = runtime(&dir, true);
        let name = format!("{}.exe", puy_host::hex(&crate::sha256(RUNTIME)));
        assert_eq!(path, dir.join(&name));
        assert_eq!(std::fs::read(&path).unwrap(), RUNTIME);
        assert_eq!(runtime(&dir, false), path);
        std::fs::write(&path, b"the RUNTIME").unwrap();
        runtime(&dir, true);
        assert_eq!(std::fs::read(&path).unwrap(), RUNTIME);
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(&name)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // A file in use a day old gets a new time, and then the files unused for 90 days go.
    #[test]
    fn unused_files_are_removed() {
        let dir = folder("unused");
        let path = runtime(&dir, true);
        let (old, recent) = (dir.join("old"), dir.join("recent"));
        let now = SystemTime::now();
        let days = |n: u64| now - Duration::from_secs(n * 24 * 60 * 60);
        for (p, age) in [(&old, 91), (&recent, 89), (&path, 2)] {
            if !p.exists() {
                std::fs::write(p, b"x").unwrap();
            }
            let file = std::fs::File::options().write(true).open(p).unwrap();
            file.set_modified(days(age)).unwrap();
        }
        runtime(&dir, false);
        assert!(!old.exists());
        assert!(recent.exists());
        let changed = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert!(now.duration_since(changed).unwrap_or_default() < REFRESH);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
