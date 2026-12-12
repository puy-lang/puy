//! The compressed executables of `puy build --compress` (`docs/spec/build.md` 7): the stub
//! `puy-stub` with a bundle attached in the place of the program (the runtime compressed with
//! Zstandard, its length and SHA-256, and the `.puyc`), which the stub unpacks when it starts.

use std::path::{Path, PathBuf};

use puy_core::diagnostics::Diagnostic;

use super::error;
use crate::runtime::payload::bundle;

/// The bundle of `runtime` (the bytes of the runtime the stub unpacks) and `puyc`, or why the
/// runtime cannot be compressed.
pub fn bundle(runtime: &[u8], puyc: &[u8]) -> Result<Vec<u8>, String> {
    let packed = shiguredo_zstd::encoder::encode(runtime).map_err(|e| format!("{e:?}"))?;
    let digest: [u8; 32] = ring::digest::digest(&ring::digest::SHA256, runtime)
        .as_ref()
        .try_into()
        .expect("SHA-256 has 32 bytes");
    Ok(bundle::write(&packed, runtime.len() as u64, digest, puyc))
}

/// The file name of the stub on this computer.
pub fn stub_file() -> String {
    format!("puy-stub{}", std::env::consts::EXE_SUFFIX)
}

/// The stub to make compressed executables for `target` from (`docs/spec/build.md` 7.1):
/// `puy-stub` next to `puy`, else in `$PUY_HOME/toolchains/<version>/<target>/`, with a matching
/// version and target.
pub fn find_stub(target: &str) -> Result<(PathBuf, Vec<u8>), Box<Diagnostic>> {
    let file = stub_file();
    let Some(path) = super::locate_tool(&file, target) else {
        return Err(Box::new(
            error(format!(
                "cannot find the stub `{file}` next to `puy` or in the toolchains of `PUY_HOME`"
            ))
            .with_note(
                "a release archive of puy has `puy-stub` next to `puy`; \
                 `cargo install puy-stub` installs it next to a `puy` installed with Cargo",
            ),
        ));
    };
    check_stub(&path)?;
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
fn check_stub(path: &Path) -> Result<(), Box<Diagnostic>> {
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
    let (Some(version), Some(target)) = (field("version"), field("target")) else {
        return Err(Box::new(error(format!(
            "cannot run the stub `{shown}`: it does not describe itself"
        ))));
    };
    super::check_tool_version_and_target(path, "stub", version, target)
}
