//! `PUY_TZDATA`: a directory of TZif files (laid out as `/usr/share/zoneinfo`) that names the
//! time zones instead of the bundled data (`docs/design/apps.md` 4.3). Only the native runtime
//! reads it.

use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use puy_stdlib_ext::tz::ZoneFiles;

/// The environment variable of the directory.
pub const TZDATA_VAR: &str = "PUY_TZDATA";

/// The directory from the value of `PUY_TZDATA`, made absolute (the program may change the
/// current directory before it looks a zone up); `None` without the variable. A value that is
/// not a directory, or no file at all, is F0006.
pub fn tzdata_setting(value: Option<&OsStr>) -> Result<Option<PathBuf>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let path = Path::new(value);
    if value.is_empty() || !fs::metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(format!(
            "invalid runtime setting `{TZDATA_VAR}`: `{}` is not a directory",
            value.to_string_lossy()
        ));
    }
    let path = std::path::absolute(path).map_err(|e| {
        format!(
            "invalid runtime setting `{TZDATA_VAR}`: `{}`: {e}",
            value.to_string_lossy()
        )
    })?;
    Ok(Some(path))
}

/// Names the time zones of the process from the files of `root`.
pub fn install(root: PathBuf) {
    puy_stdlib_ext::tz::use_directory(Box::new(ZoneDirectory { root }));
}

/// The files of the directory of `PUY_TZDATA`.
struct ZoneDirectory {
    root: PathBuf,
}

impl ZoneDirectory {
    /// The path of the file `name`: its elements under the root, each a plain name (the zone
    /// data checked the name; this also turns away a drive or a root on Windows) that its
    /// directory holds with the same bytes, so that names stay case-sensitive where the file
    /// system is not (macOS, Windows).
    fn path(&self, name: &str) -> Option<PathBuf> {
        let mut path = self.root.clone();
        for element in name.split('/') {
            let mut components = Path::new(element).components();
            let (Some(Component::Normal(part)), None) = (components.next(), components.next())
            else {
                return None;
            };
            let exact = fs::read_dir(&path)
                .ok()?
                .flatten()
                .any(|entry| entry.file_name() == part);
            if !exact {
                return None;
            }
            path.push(part);
        }
        Some(path)
    }
}

impl ZoneFiles for ZoneDirectory {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.path(name)?;
        if !fs::metadata(&path).ok()?.is_file() {
            return None;
        }
        fs::read(path).ok()
    }

    fn tzif_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        walk(&self.root, "", &mut names);
        names
    }
}

/// Adds to `names` the TZif files under `dir`, whose names start with `prefix`. A directory that
/// is a link is not entered (the trees link back into themselves on some systems).
fn walk(dir: &Path, prefix: &str, names: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(file_name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let name = format!("{prefix}{file_name}");
        let path = entry.path();
        let Ok(link) = fs::symlink_metadata(&path) else {
            continue;
        };
        if link.is_dir() {
            if !(prefix.is_empty() && (file_name == "posix" || file_name == "right")) {
                walk(&path, &format!("{name}/"), names);
            }
        } else if fs::metadata(&path).is_ok_and(|m| m.is_file()) && starts_with_tzif(&path) {
            names.push(name);
        }
    }
}

fn starts_with_tzif(path: &Path) -> bool {
    let mut magic = [0; 4];
    fs::File::open(path).is_ok_and(|mut f| f.read_exact(&mut magic).is_ok()) && &magic == b"TZif"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of the temporary directory with the file `Asia/Tokyo`, removed when dropped.
    struct TempZones(PathBuf);

    impl TempZones {
        fn new(test: &str) -> TempZones {
            let root =
                std::env::temp_dir().join(format!("puy-tzdata-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("Asia")).expect("a temporary directory");
            fs::write(root.join("Asia").join("Tokyo"), b"TZif").expect("a temporary file");
            TempZones(root)
        }
    }

    impl Drop for TempZones {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // The elements of a name stay under the root; a name with an element that is not a plain
    // name (`.`, `..`, a root) has no path.
    #[test]
    fn paths_stay_under_the_root() {
        let zones = TempZones::new("paths");
        let dir = ZoneDirectory {
            root: zones.0.clone(),
        };
        assert_eq!(
            dir.path("Asia/Tokyo"),
            Some(zones.0.join("Asia").join("Tokyo"))
        );
        for name in [
            "../Asia/Tokyo",
            "Asia/../Asia/Tokyo",
            "Asia//Tokyo",
            "./Asia/Tokyo",
            "Asia/.",
            "",
        ] {
            assert_eq!(dir.path(name), None, "{name:?}");
        }
    }

    // A name differing from a file's only by case has no path, even on a file system that
    // ignores case (the names of the zones are case-sensitive).
    #[test]
    fn paths_are_case_sensitive() {
        let zones = TempZones::new("case");
        let dir = ZoneDirectory {
            root: zones.0.clone(),
        };
        for name in ["asia/Tokyo", "Asia/tokyo", "ASIA/TOKYO"] {
            assert_eq!(dir.path(name), None, "{name:?}");
            assert_eq!(dir.read(name), None, "{name:?}");
        }
        assert_eq!(dir.read("Asia/Tokyo").as_deref(), Some(&b"TZif"[..]));
    }

    // A value that is not a directory (a file, nothing, empty) is F0006; a directory is made
    // absolute.
    #[test]
    fn tzdata_must_be_a_directory() {
        assert_eq!(tzdata_setting(None), Ok(None));
        let here = tzdata_setting(Some(OsStr::new("."))).unwrap().unwrap();
        assert!(here.is_absolute(), "{}", here.display());
        for value in ["", "Cargo.toml", "no/such/dir"] {
            assert_eq!(
                tzdata_setting(Some(OsStr::new(value))),
                Err(format!(
                    "invalid runtime setting `PUY_TZDATA`: `{value}` is not a directory"
                )),
                "{value:?}"
            );
        }
    }
}
