//! Embeds the identity of this build of the toolchain (`docs/design/packages.md` 8.2,
//! `docs/spec/build.md` 1.4): the full hash of the Git commit it was built from
//! (`PUY_COMMIT`, empty outside a Git checkout of this repository, e.g. from crates.io) and
//! whether the working tree had changes to tracked files (`PUY_DIRTY`, `1` or `0`), whether it was
//! built in the repository workspace, including exports without Git history (`PUY_WORKSPACE`,
//! `1` or `0`), whether it is a released build (`PUY_PUBLISHED`, `1` or `0`), and the target triple
//! (`PUY_BUILD_TARGET`, which `puy --version` prints and the CLI tests use). On Windows,
//! links the application manifest into `puy`. Also embeds the notices of a release (`notices`).

use std::path::{Path, PathBuf};

// Shared with the build script of the Playground, which writes the same identity in what it
// compiles for release (`docs/spec/playground.md` 8.3)
#[path = "build_identity.rs"]
mod build_identity;
use build_identity::identity;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let root = manifest.join("../..");
    let (commit, dirty) = identity(&root).unwrap_or_default();
    println!("cargo:rustc-env=PUY_COMMIT={commit}");
    println!("cargo:rustc-env=PUY_DIRTY={}", u8::from(dirty));
    let workspace =
        root.join("Cargo.toml").is_file() && root.join("crates/puy-cli/Cargo.toml").is_file();
    println!("cargo:rustc-env=PUY_WORKSPACE={}", u8::from(workspace));
    // A released build (the release workflow sets `PUY_PUBLISHED_BUILD=1`): its crates of this
    // version are on crates.io, which the custom `puy` of an application takes them from
    // (`docs/spec/build.md` 6.2)
    println!("cargo:rerun-if-env-changed=PUY_PUBLISHED_BUILD");
    let published = std::env::var("PUY_PUBLISHED_BUILD").is_ok_and(|v| v == "1");
    println!("cargo:rustc-env=PUY_PUBLISHED={}", u8::from(published));
    // The target triple this is built for, which `puy --version` prints and by which the CLI
    // tests tell a `--target` build's directory `target/<triple>/` (`tests/cli.rs`)
    let triple = std::env::var("TARGET").expect("set by cargo");
    println!("cargo:rustc-env=PUY_BUILD_TARGET={triple}");
    notices();
    puy_host::link_windows_manifest();
}

/// Compresses the notices of a release for `src/notices.rs` (`docs/spec/build.md` 8.2): the files
/// in the folder `PUY_NOTICES_DIR` (an absolute path, which the release workflow sets), each on
/// its own into `OUT_DIR/<name>.zst`. Without the variable the files are empty, and `puy` takes
/// the notices from the archive of the runtime.
fn notices() {
    println!("cargo:rerun-if-env-changed=PUY_NOTICES_DIR");
    let from = std::env::var_os("PUY_NOTICES_DIR").filter(|dir| !dir.is_empty());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo"));
    for name in ["LICENSE", "NOTICE", "THIRD-PARTY-NOTICES"] {
        let packed = from.as_ref().map_or_else(Vec::new, |dir| {
            let path = Path::new(dir).join(name);
            println!("cargo:rerun-if-changed={}", path.display());
            let text = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
            shiguredo_zstd::encoder::encode(&text)
                .unwrap_or_else(|e| panic!("cannot compress {}: {e:?}", path.display()))
        });
        std::fs::write(out.join(format!("{name}.zst")), packed)
            .unwrap_or_else(|e| panic!("cannot write {name}.zst: {e}"));
    }
}
