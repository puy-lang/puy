//! Embeds the identity of this build of the toolchain (`docs/design/packages.md` 8.2,
//! `docs/spec/build.md` 1.4): the full hash of the Git commit it was built from
//! (`PUY_COMMIT`, empty outside a Git checkout of this repository, e.g. from crates.io) and
//! whether the working tree had changes to tracked files (`PUY_DIRTY`, `1` or `0`), and whether it
//! is a released build (`PUY_PUBLISHED`, `1` or `0`), and the target triple (`PUY_BUILD_TARGET`,
//! which `puy --version` prints and the CLI tests use). On Windows,
//! links the application manifest into `puy`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let root = manifest.join("../..");
    let (commit, dirty) = identity(&root).unwrap_or_default();
    println!("cargo:rustc-env=PUY_COMMIT={commit}");
    println!("cargo:rustc-env=PUY_DIRTY={}", u8::from(dirty));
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
    puy_host::link_windows_manifest();
}

/// The commit and whether the working tree is dirty, when `root` is the top of a Git checkout.
fn identity(root: &Path) -> Option<(String, bool)> {
    let top = git(root, &["rev-parse", "--show-toplevel"])?;
    // Only this repository's own checkout: a package unpacked inside some other repository
    // (a home directory under Git) has no commit of its own
    if Path::new(top.trim()).canonicalize().ok()? != root.canonicalize().ok()? {
        return None;
    }
    // A new commit, a checkout or a staged change runs this again. A change to a tracked file
    // that is not staged rebuilds the crates it touches but does not run this again (the cost of
    // watching every file of the repository). Git says where each file is: a linked worktree
    // keeps its branches in the common directory, and `git gc` packs them into `packed-refs`.
    let mut watched = vec!["HEAD".to_string(), "index".into(), "packed-refs".into()];
    if let Some(head) = git(root, &["symbolic-ref", "-q", "HEAD"]) {
        watched.push(head.trim().to_string());
    }
    for file in &watched {
        // Cargo runs a script again every time for a path that does not exist
        if let Some(path) = git(root, &["rev-parse", "--git-path", file])
            .map(|p| root.join(p.trim()))
            .filter(|p| p.exists())
        {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let commit = git(root, &["rev-parse", "HEAD"])?.trim().to_string();
    let status = git(root, &["status", "--porcelain", "--untracked-files=no"])?;
    Some((commit, !status.trim().is_empty()))
}

/// The standard output of `git` in `dir`, or `None` when it cannot run or fails.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    // Without the optional locks, `git status` does not rewrite the index it watches
    let out = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
