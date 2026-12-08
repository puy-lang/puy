//! The zones of a directory of TZif files (`PUY_TZDATA`; `docs/design/apps.md` 4.3), in place
//! of the bundled data.
//!
//! The runtime that reads the setting gives the files through [`ZoneFiles`] (this crate does no
//! I/O). Each zone is read the first time it is looked up and kept for the process, whether it
//! was found or not.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::{Zone, tzif};

/// The files of a directory laid out as `/usr/share/zoneinfo` (the runtime implements it).
pub trait ZoneFiles: Send + Sync {
    /// The bytes of the file `name` (a relative path with `/` between its elements, which
    /// [`Directory`] has checked to stay in the directory), or `None` if there is no such file or
    /// it cannot be read.
    fn read(&self, name: &str) -> Option<Vec<u8>>;

    /// The names of the files under the directory whose first four bytes are `TZif`, outside the
    /// `posix/` and `right/` trees, as relative paths with `/` between their elements, in any
    /// order.
    fn tzif_names(&self) -> Vec<String>;
}

/// Why a name gives no zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupError {
    /// There is no zone of that name.
    NotFound,
    /// The file of that name in the directory of `PUY_TZDATA` is not a TZif file.
    InvalidFile,
}

/// A directory of TZif files and the zones read from it so far.
pub(super) struct Directory {
    files: Box<dyn ZoneFiles>,
    zones: Mutex<HashMap<String, Result<Zone, LookupError>>>,
    names: OnceLock<Vec<String>>,
    version: OnceLock<String>,
}

/// Whether `name` stays in the directory: no `..` element, no leading `/`, no `\` and no NUL
/// (`docs/design/apps.md` 4.3). Other names are not looked up at all.
pub(super) fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains(['\\', '\0'])
        && !name.split('/').any(|element| element == "..")
}

impl Directory {
    pub(super) fn new(files: Box<dyn ZoneFiles>) -> Directory {
        Directory {
            files,
            zones: Mutex::new(HashMap::new()),
            names: OnceLock::new(),
            version: OnceLock::new(),
        }
    }

    /// The zone of the file `name`, read the first time it is asked for.
    pub(super) fn zone(&self, name: &str) -> Result<Zone, LookupError> {
        if !is_safe_name(name) {
            return Err(LookupError::NotFound);
        }
        let mut zones = self.zones.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = zones.get(name) {
            return found.clone();
        }
        let found = match self.files.read(name) {
            None => Err(LookupError::NotFound),
            Some(bytes) => tzif::read(&bytes).ok_or(LookupError::InvalidFile),
        };
        zones.insert(name.to_string(), found.clone());
        found
    }

    /// The names of the TZif files, sorted by their bytes (listed the first time).
    pub(super) fn names(&self) -> &[String] {
        self.names.get_or_init(|| {
            let mut names = self.files.tzif_names();
            names.retain(|name| is_safe_name(name));
            names.sort_unstable();
            names.dedup();
            names
        })
    }

    /// The first line of `+VERSION`, or empty without the file.
    pub(super) fn version(&self) -> &str {
        self.version.get_or_init(|| {
            let bytes = self.files.read("+VERSION").unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            text.lines().next().unwrap_or_default().to_string()
        })
    }
}
