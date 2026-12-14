//! The cache of unpacked runtimes (`docs/spec/build.md` 7.4): on Windows and macOS, and on Linux
//! where the memory cannot be run. Each runtime is a file named by its SHA-256, checked (length
//! and SHA-256) before every start and unpacked again when it differs. The stub that uses a file
//! makes its time of change new at most once a day, and then removes the files of the folder
//! unused for 90 days.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use puy_host::payload::bundle::Header;

use crate::{Attached, Failure};

/// How long a file of the cache stays unused before a stub removes it.
const UNUSED: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// How old the time of change of the file in use gets before the stub makes it new.
const REFRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// The folder of the cache: `%LOCALAPPDATA%\puy\unpacked` on Windows,
/// `~/Library/Caches/puy/unpacked` on macOS, `$XDG_CACHE_HOME/puy/unpacked` (or
/// `~/.cache/puy/unpacked`) elsewhere.
pub fn dir() -> Result<PathBuf, Failure> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| PathBuf::from(h).join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".cache")))
    };
    let Some(base) = base else {
        let name = if cfg!(windows) {
            "LOCALAPPDATA"
        } else {
            "HOME"
        };
        return Err(no_folder(format!(
            "there is no folder to unpack the runtime into (`{name}` is not set)"
        )));
    };
    Ok(base.join("puy").join("unpacked"))
}

/// The failure to start for `why`, when there is no folder of the cache or it cannot be written:
/// with the note that tells where to point it, or to build without compressing
/// (`docs/spec/build.md` 7.3).
fn no_folder(why: String) -> Failure {
    Failure::Start(why, vec![remedy("a writable folder")])
}

/// The failure to start for `why`, when the runtime in the cache cannot be run (a folder mounted
/// `noexec`, say): with the note that tells where to point the cache, or to build without
/// compressing (`docs/spec/build.md` 7.3).
pub fn cannot_run(why: String) -> Failure {
    Failure::Start(why, vec![remedy("a folder where programs can run")])
}

/// The note that tells to point the folder of the cache at `folder`, or to build without
/// compressing.
fn remedy(folder: &str) -> String {
    let var = if cfg!(windows) {
        "LOCALAPPDATA"
    } else if cfg!(target_os = "macos") {
        "HOME"
    } else {
        "XDG_CACHE_HOME"
    };
    format!("set `{var}` to {folder}, or build the executable without `--compress`")
}

/// The unpacked runtime of `attached` in the cache folder `dir`: the file already there when its
/// length and SHA-256 are right, else the runtime `unpack` gives, written there.
pub fn runtime(
    dir: &Path,
    attached: &Attached,
    unpack: impl FnOnce() -> Result<Vec<u8>, Failure>,
) -> Result<PathBuf, Failure> {
    let header = &attached.header;
    let name = format!(
        "{}{}",
        puy_host::payload::bundle::hex(&header.runtime_sha256),
        std::env::consts::EXE_SUFFIX
    );
    let path = dir.join(&name);
    if verified(&path, header) {
        refresh(dir, &path);
        return Ok(path);
    }
    let runtime = unpack()?;
    let cannot = |what: &Path, e: std::io::Error| {
        no_folder(format!(
            "cannot write `{}`: {}",
            what.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        ))
    };
    std::fs::create_dir_all(dir).map_err(|e| cannot(dir, e))?;
    // Written whole under another name, then renamed: a stub never starts a file cut short
    let temp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    write_executable(&temp, &runtime).map_err(|e| cannot(&temp, e))?;
    let path = match std::fs::rename(&temp, &path) {
        Ok(()) => path,
        // Windows does not replace a file that runs: mostly another stub put the same runtime
        // there first and runs it, and then it is used and ours goes
        Err(_) if verified(&path, header) => {
            let _ = std::fs::remove_file(&temp);
            path
        }
        // Else the new one runs under its own name, and goes away with the unused files
        Err(_) => temp,
    };
    refresh(dir, &path);
    Ok(path)
}

/// Whether the file `path` is the runtime of `header`: its length and SHA-256.
fn verified(path: &Path, header: &Header) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == header.runtime_len)
        && std::fs::read(path).is_ok_and(|b| crate::sha256(&b) == header.runtime_sha256)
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
    use std::borrow::Cow;

    /// A bundle whose runtime is `runtime` (its compressed form is not read by the cache).
    fn attached(runtime: &[u8]) -> Attached {
        Attached {
            header: Header {
                runtime_len: runtime.len() as u64,
                runtime_sha256: crate::sha256(runtime),
                packed: (0, 0),
                puyc: (0, 0),
            },
            packed: Cow::Borrowed(&[]),
            file: None,
        }
    }

    /// An empty folder for one test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("puy-stub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    // The runtime is written under the name of its SHA-256 the first time, taken from there the
    // next time without unpacking, and unpacked again when the file has changed.
    #[test]
    fn runtime_is_unpacked_once_and_again_when_changed() {
        let dir = folder("cache");
        let a = attached(b"the runtime");
        let name = format!(
            "{}{}",
            puy_host::payload::bundle::hex(&a.header.runtime_sha256),
            std::env::consts::EXE_SUFFIX
        );
        let path = runtime(&dir, &a, || Ok(b"the runtime".to_vec())).unwrap();
        assert_eq!(path, dir.join(&name));
        assert_eq!(std::fs::read(&path).unwrap(), b"the runtime");
        let again = runtime(&dir, &a, || panic!("not unpacked again")).unwrap();
        assert_eq!(again, path);
        std::fs::write(&path, b"the RUNTIME").unwrap();
        runtime(&dir, &a, || Ok(b"the runtime".to_vec())).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"the runtime");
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
        let a = attached(b"the runtime");
        let path = runtime(&dir, &a, || Ok(b"the runtime".to_vec())).unwrap();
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
        runtime(&dir, &a, || panic!("not unpacked again")).unwrap();
        assert!(!old.exists());
        assert!(recent.exists());
        let changed = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert!(now.duration_since(changed).unwrap_or_default() < REFRESH);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
