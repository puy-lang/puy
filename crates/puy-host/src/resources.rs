//! The files a program reads with `Puy.Resources` (`docs/spec/build.md` chapter 5): embedded in
//! the module (section 7 of `.puyc`) or, for `puy run`, read from the disk.

use crate::HostError;

/// The package number of the units without a package (the standard library and the extensions;
/// `docs/spec/bytecode.md` 3.2): they have no files.
pub const NO_PACKAGE: u32 = u32::MAX;

/// What a name of the files of a package is ([`Resources::info`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceInfo {
    /// A directory: some file is under it (the root `""` always is one).
    pub directory: bool,
    /// The size of the contents of a file in bytes (0 for a directory), as the program reads
    /// them (decompressed when the file is kept as gzip).
    pub size: u64,
    /// When a file on the disk was last modified, in nanoseconds since the UNIX epoch (`None`
    /// for an embedded file and for a directory).
    pub modified: Option<i64>,
    /// The SHA-256 of the contents of an embedded file (`None` on the disk and for a directory).
    pub digest: Option<[u8; 32]>,
    /// For an embedded file kept only as gzip (`docs/spec/build.md` 5.5): the gzip bytes it is
    /// kept as, which [`Resources::read`] gives. `None` for a file kept as it is.
    pub gzip: Option<ResourceGzip>,
}

/// The gzip bytes an embedded file is kept as ([`ResourceInfo::gzip`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceGzip {
    /// Their size in bytes.
    pub size: u64,
    /// Their SHA-256.
    pub digest: [u8; 32],
}

/// A package that writes `[translations]` ([`Resources::translations`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageTranslations {
    /// Its number.
    pub package: u32,
    /// Its name (`@acme/ui`; empty when it has none).
    pub name: String,
    /// The folder of its translations, from its root with `/`.
    pub dir: String,
}

/// The files of the packages a program reads (`docs/spec/build.md` 5.2). The names are checked
/// by [`check_name`] before they are asked for (the root of a package is `""`).
pub trait Resources: Send + Sync {
    /// The number of the package named `name` (`@acme/tz`), if its files can be read.
    fn package(&self, name: &str) -> Option<u32>;
    /// What `name` is among the files of `package`: `None` when it is no file and no directory
    /// with a file under it.
    fn info(&self, package: u32, name: &str) -> Result<Option<ResourceInfo>, HostError>;
    /// The bytes of the file `name` of `package` as they are kept (`None` when it is not one of
    /// its files): the gzip bytes when [`ResourceInfo::gzip`] says so, else the contents.
    fn read(&self, package: u32, name: &str) -> Result<Option<Vec<u8>>, HostError>;
    /// The names of the files of `package` under the directory `dir` (`""`: all), at any depth,
    /// in the order of their bytes.
    fn list(&self, package: u32, dir: &str) -> Result<Vec<String>, HostError>;
    /// What to add to the message of a name that was not found, when there is something to tell
    /// (`puy run`: the file is on the disk, but `resources` does not name it).
    fn missing_note(&self, package: u32, name: &str) -> Option<String> {
        let _ = (package, name);
        None
    }
    /// The packages that write `[translations]` (`docs/spec/packages.md` 10.4), by package
    /// number: the translations of each are its files with the extension `.po` directly in its
    /// folder, registered when the program starts.
    fn translations(&self) -> Vec<PackageTranslations> {
        Vec::new()
    }
}

impl std::fmt::Debug for dyn Resources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Resources")
    }
}

/// Why `name` cannot be a name of the files of a package (`docs/spec/build.md` 5.2), or `None`:
/// parts separated by `/`, none of them empty, `.` or `..`, and no `\`. The empty name is the
/// root (a directory).
pub fn check_name(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return None;
    }
    if name.contains('\\') {
        Some("use `/` between the parts of the name")
    } else if name.starts_with('/') {
        Some("it must be a name from the root of the package, not an absolute path")
    } else if name
        .split('/')
        .any(|p| p.is_empty() || p == "." || p == "..")
    {
        Some("a part of the name is empty, `.` or `..`")
    } else if name.contains('\0') {
        Some("it contains #0")
    } else {
        None
    }
}

/// Whether the file `name` is under the directory `dir` (`""`: the root).
pub fn is_under(name: &str, dir: &str) -> bool {
    dir.is_empty()
        || name
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::{check_name, is_under};

    // Names are paths from the root of the package with `/`, without empty, `.` or `..` parts.
    #[test]
    fn names() {
        for (name, wrong) in [
            ("", false),
            ("a.txt", false),
            ("templates/page.html", false),
            (".well-known/x", false),
            ("/a", true),
            ("a/", true),
            ("a//b", true),
            ("./a", true),
            ("a/../b", true),
            ("a\\b", true),
            ("a\0b", true),
        ] {
            assert_eq!(check_name(name).is_some(), wrong, "{name:?}");
        }
    }

    // A file is under a directory when the directory and a `/` start its name.
    #[test]
    fn under() {
        assert!(is_under("a/b.txt", ""));
        assert!(is_under("a/b.txt", "a"));
        assert!(!is_under("ab/c.txt", "a"));
        assert!(!is_under("a", "a"));
    }
}
