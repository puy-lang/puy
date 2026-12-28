//! The shared library of `puy-test-extension`, for the tests that load it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use puy_core::ext::Extension;
use puy_runtime_native::c_abi::load_extensions;

/// The variable that gives a child process of a test the library its parent built ([`path`]).
pub const PATH_VAR: &str = "PUY_SHARED_LIBRARY";

/// The library: the one of [`PATH_VAR`], or else built here, once in a process. The children of a
/// test must be given it, not build it: on macOS each `cargo build` removes the library and copies
/// it again, also with nothing to compile, and another child that loads it then finds no file.
pub fn path() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        if let Some(built) = std::env::var_os(PATH_VAR) {
            return built.into();
        }
        // In a directory of its own: the feature `shared` makes another `puy-ext` than the one of
        // this test, and the workspace builds the library without it
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shared_ext");
        // For the CPU of this test, which the Rust that runs here may not build for by itself
        // (the tests of x86_64 on an Apple silicon)
        let system = match (std::env::consts::OS, cfg!(target_env = "msvc")) {
            ("macos", _) => "apple-darwin",
            ("windows", true) => "pc-windows-msvc",
            ("windows", false) => "pc-windows-gnu",
            _ => "unknown-linux-gnu",
        };
        let target = format!("{}-{system}", std::env::consts::ARCH);
        let status = Command::new(env!("CARGO"))
            .args(["build", "-p", "puy-test-extension"])
            .args(["--features", "puy-ext/shared", "--target-dir"])
            .arg(&dir)
            .args(["--target", &target])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("run cargo");
        assert!(status.success(), "cannot build puy-test-extension");
        use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
        let name = format!("{DLL_PREFIX}puy_test_extension{DLL_SUFFIX}");
        dir.join(target).join("debug").join(name)
    })
}

/// Loads the library: the extensions of the test runtime, and `TestExt.Shared`.
pub fn library() -> &'static [&'static Extension] {
    static LIBRARY: OnceLock<Vec<&Extension>> = OnceLock::new();
    LIBRARY.get_or_init(|| load_extensions(path()).unwrap_or_else(|e| panic!("{e}")))
}
