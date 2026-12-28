//! The declarations of the packages checked before (`docs/spec/build.md` 6.9), in the cache of
//! puy: unpacking a package with its libraries, and hashing each of them, is slow, and the
//! compiler needs neither.
//!
//! An entry is the file `<the SHA-256 of the package>.tar.gz`: the description and the
//! declarations of the package, without its libraries. That it is there says that the libraries
//! of the package are those of its description. The caller hashes the package each time, so that
//! a package that changed has another entry.

use std::path::{Path, PathBuf};

use super::{DESCRIPTION, Files, MAX_BYTES, Package, unit_file};
use crate::archive::Archive;

/// The directory of the entries, of the kind `extensions` of the cache (`crate::cache`). `None`
/// without a home directory.
pub fn dir() -> Option<PathBuf> {
    crate::cache::dir().map(|c| c.join("prebuilt"))
}

/// The place in the cache of one package.
pub struct Entry {
    file: PathBuf,
}

impl Entry {
    pub fn new(dir: &Path, sha256: &str) -> Entry {
        Entry {
            file: dir.join(format!("{sha256}.tar.gz")),
        }
    }

    /// The package, when it is in the cache. A damaged entry (the checksum of gzip or the
    /// fingerprints do not fit) is as good as none: the package is read whole, and replaces it.
    pub fn lookup(&self) -> Option<Package> {
        let bytes = std::fs::read(&self.file).ok()?;
        let archive = Archive::read_limited(&bytes, MAX_BYTES).ok()?;
        let package = Package::from_declarations(&archive.files).ok()?;
        crate::cache::touch(&self.file);
        Some(package)
    }

    /// Stores `package`, which was read from `files` and checked with its libraries. A failure to
    /// write is not reported: the package is read whole again next time.
    pub fn store(&self, package: &Package, mut files: Files) {
        let units: Vec<String> = package.units.iter().map(|u| unit_file(&u.name)).collect();
        files.retain(|file, _| file == DESCRIPTION || units.contains(file));
        let Ok(bytes) = (Archive { files }).write() else {
            return;
        };
        if let Some(dir) = self.file.parent()
            && std::fs::create_dir_all(dir).is_ok()
        {
            let _ = crate::deps::write_atomically(&self.file, &bytes);
        }
    }
}
