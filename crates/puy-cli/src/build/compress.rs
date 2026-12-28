//! Finds and checks the native unpacking stub for `puy build --compress` (`docs/spec/build.md` 7).

use std::path::{Path, PathBuf};

use puy_core::diagnostics::Diagnostic;

use super::error;
use crate::prebuilt::link::Linking;

/// The file name of the stub on this computer.
pub fn stub_file() -> String {
    format!("puy-stub{}", std::env::consts::EXE_SUFFIX)
}

/// The stub to make compressed executables for `target` from (`docs/spec/build.md` 7.1):
/// `puy-stub` next to `puy`, else in `$PUY_HOME/toolchains/<version>/<target>/` (fetched with the
/// runtime when it is not there), with a matching version and target. A stub of another target
/// cannot be run: its archive vouches for it (8.6).
///
/// `wanted` is the runtime it starts on Linux, whose toolchain has it too.
pub fn find_stub(
    target: &str,
    wanted: Option<(Linking, bool)>,
    offline: bool,
) -> Result<(PathBuf, Vec<u8>), Box<Diagnostic>> {
    let (target, located) = super::locate_linked("puy-stub", target, wanted, offline, |file| {
        error(format!(
            "cannot find the stub `{file}` next to `puy` or in the toolchains of `PUY_HOME`"
        ))
        .with_note(
            "a release archive of puy has `puy-stub` next to `puy`; \
                 `cargo install puy-stub` installs it next to a `puy` installed with Cargo",
        )
    })?;
    let super::Located { path, runs_here } = located;
    if runs_here {
        check_stub(&path, &target)?;
    }
    let bytes = std::fs::read(&path).map_err(|e| {
        Box::new(error(format!(
            "cannot read the stub `{}`: {}",
            path.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        )))
    })?;
    Ok((path, bytes))
}

/// Checks the stub's version and target with `--describe`.
fn check_stub(path: &Path, target: &str) -> Result<(), Box<Diagnostic>> {
    let shown = path.display();
    let out = std::process::Command::new(path)
        .arg("--describe")
        .output()
        .map_err(|e| {
            Box::new(error(format!(
                "cannot run the stub `{shown}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            )))
        })?;
    let text = String::from_utf8_lossy(&out.stdout);
    let description = crate::json::parse(text.trim())
        .ok()
        .filter(|_| out.status.success());
    let field = |name: &str| description.as_ref()?.get(name)?.as_str();
    let (Some(version), Some(described)) = (field("version"), field("target")) else {
        return Err(Box::new(error(format!(
            "cannot run the stub `{shown}`: it does not describe itself"
        ))));
    };
    super::check_tool_version_and_target(path, "stub", version, described, target)
}
