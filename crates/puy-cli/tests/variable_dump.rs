//! `puy build --debug --variable-dump` (`docs/spec/exceptions.md` 7.3). What an executable built
//! with it shows is tested in `crates/puy-runtime/tests/runtime.rs`.

#![cfg(not(target_os = "wasi"))]

use std::path::Path;
use std::process::Command;

use puy_core::bytecode::Module;

/// The module `puy build --debug --emit bytecode` writes for a script, with `args` before it, in
/// a directory of its own (`name`).
fn built(name: &str, args: &[&str]) -> Module {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the test directory");
    std::fs::write(dir.join("main.pas"), "var X := 1;\nWriteLn(X);\n").expect("write the script");
    let out = Command::new(env!("CARGO_BIN_EXE_puy"))
        .args(["build", "--debug", "--emit", "bytecode"])
        .args(args)
        .arg("main.pas")
        .current_dir(&dir)
        .env("PUY_HOME", dir.join("puy-home"))
        // Not read by `puy build`: only the option counts
        .env("PUY_VARIABLE_DUMP", "1")
        .output()
        .expect("run puy");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = std::fs::read(dir.join("main.puyc")).expect("the module");
    Module::decode(&bytes, puy_core::VERSION).expect("a module")
}

// The module holds what the values are found with only when the option is given; the environment
// variable, which is for the run, does not change what is built.
#[test]
fn build_puts_the_variables_in_only_with_the_option() {
    assert!(built("variable-dump-off", &[]).vars.is_none());
    assert!(
        built("variable-dump-on", &["--variable-dump"])
            .vars
            .is_some()
    );
}
