//! The notices to distribute with the outputs of `puy build` (`docs/spec/build.md` 8.2): the
//! license of Puy, its `NOTICE` and the notices of the third-party software in the runtime.
//!
//! A released `puy` holds those of the runtime next to it, each file compressed on its own by
//! `build.rs`. Those of the other targets are in the archives of their runtimes (8.5), as are
//! those of this computer's for a `puy` that Cargo installed.

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};

use crate::toolchain::Ensured;

/// The files, with their Zstandard data: empty in a `puy` that is not of a release.
static EMBEDDED: [(&str, &[u8]); 3] = [
    (
        "LICENSE",
        include_bytes!(concat!(env!("OUT_DIR"), "/LICENSE.zst")),
    ),
    (
        "NOTICE",
        include_bytes!(concat!(env!("OUT_DIR"), "/NOTICE.zst")),
    ),
    (
        "THIRD-PARTY-NOTICES",
        include_bytes!(concat!(env!("OUT_DIR"), "/THIRD-PARTY-NOTICES.zst")),
    ),
];

pub struct Notices {
    /// The files by name
    pub files: Vec<(String, Vec<u8>)>,
    /// They are the release's, but `puy build` takes the runtime next to a `puy` that is not the
    /// release's
    pub may_differ: bool,
}

/// The notices in this `puy`: those of the runtime of this computer in its release.
fn embedded() -> Option<Vec<(String, Vec<u8>)>> {
    EMBEDDED
        .iter()
        .map(|(name, zstd)| {
            if zstd.is_empty() {
                return None;
            }
            let text = shiguredo_zstd::decoder::decode(zstd).expect("compressed by the build");
            Some((name.to_string(), text))
        })
        .collect()
}

/// The notices of the runtime `target` (a target of the releases): those in this `puy`, else
/// those in the toolchain of the target, which is fetched when it is not there
/// (`docs/spec/build.md` 8.6). E2515 when there are none.
pub fn of(target: &str, offline: bool) -> Result<Notices, Box<Diagnostic>> {
    let own = crate::build::host_target() == Some(target);
    if own && let Some(files) = embedded() {
        return Ok(Notices {
            files,
            may_differ: false,
        });
    }
    // With the note of `puy toolchain install`, which gets them ahead of time
    let (Ensured::Present(dir) | Ensured::Fetched(dir)) =
        crate::toolchain::ensure(target, offline, true)?;
    let files = EMBEDDED
        .iter()
        .map(|(name, _)| {
            let path = dir.join(name);
            let text = std::fs::read(&path).map_err(|e| {
                Box::new(
                    Diagnostic::new(
                        Code::E(2515),
                        Severity::Error,
                        format!(
                            "cannot read the notices `{}`: {}",
                            path.display(),
                            puy_host::HostError::from_io(&e).fixed_text()
                        ),
                        Stage::Driver,
                    )
                    .with_note(format!(
                        "remove `{}` and install it again with `puy toolchain install --target \
                         {target}`",
                        dir.display()
                    )),
                )
            })?;
            Ok((name.to_string(), text))
        })
        .collect::<Result<_, Box<Diagnostic>>>()?;
    Ok(Notices {
        files,
        may_differ: own && crate::build::next_to_puy("puy-runtime", target).is_some(),
    })
}
