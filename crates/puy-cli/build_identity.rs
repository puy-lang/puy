//! The identity of a build of the toolchain from Git (`docs/spec/build.md` 1.4), read by the build
//! scripts of `puy` and of the Playground (`crates/puy-playground/build.rs`), which writes the same
//! in the modules it compiles for release (`docs/spec/playground.md` 8.3).

use std::path::Path;
use std::process::Command;

/// The commit and whether the working tree is dirty, when `root` is the top of a Git checkout.
pub fn identity(root: &Path) -> Option<(String, bool)> {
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
