//! The path of the running executable, also when it was started from a copy or a mount that has no
//! path of its own (`docs/design/linux-containers.md` 3.3): whoever started it then names it in
//! [`VAR`].

use std::path::PathBuf;
use std::sync::OnceLock;

/// The environment variable with the path of the executable. Internal to the runtime: it counts
/// only for a process whose own link to its executable names no file, and [`claim`] removes it.
pub const VAR: &str = "PUY_EXECUTABLE";

static CLAIMED: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Takes the path in [`VAR`] and removes the variable, so that neither the program nor its
/// children see it. Called first in `main`, while the process has one thread.
pub fn claim() {
    CLAIMED.get_or_init(|| {
        let named = std::env::var_os(VAR)?;
        // SAFETY: the process has no other thread yet, so nothing reads the environment meanwhile.
        unsafe { std::env::remove_var(VAR) };
        has_no_path().then(|| named.into())
    });
}

/// The running executable: the path [`claim`] took, else what the system says.
pub fn current_exe() -> std::io::Result<PathBuf> {
    match CLAIMED.get() {
        Some(Some(path)) => Ok(path.clone()),
        _ => std::env::current_exe(),
    }
}

/// Whether the system has no path for the executable: the root of a detached mount shows as `/`.
fn has_no_path() -> bool {
    cfg!(target_os = "linux")
        && std::env::current_exe()
            .is_ok_and(|exe| exe.as_os_str() == "/" || exe.to_string_lossy().starts_with("/memfd:"))
}
