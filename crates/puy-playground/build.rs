//! Embeds the identity of this build of the toolchain (`PUY_COMMIT`, `PUY_DIRTY`), which the
//! Playground writes in the modules it compiles for release as `puy build` writes it
//! (`docs/spec/playground.md` 8.3, `docs/spec/build.md` 1.4), by the same rule as `puy`'s build
//! script.

use std::path::PathBuf;

#[path = "../puy-cli/build_identity.rs"]
mod build_identity;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let (commit, dirty) = build_identity::identity(&manifest.join("../..")).unwrap_or_default();
    println!("cargo:rustc-env=PUY_COMMIT={commit}");
    println!("cargo:rustc-env=PUY_DIRTY={}", u8::from(dirty));
}
