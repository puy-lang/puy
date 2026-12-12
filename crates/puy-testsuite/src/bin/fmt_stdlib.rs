//! Formats the sources kept formatted in place (`docs/design/formatter.md` 8.4): the units of the
//! standard library with the fragments they include (`.inc`, which `puy fmt` does not take), and
//! `examples/`. The test `stdlib_and_examples_are_formatted` fails until this is run after a
//! change that leaves them unformatted.
//!
//! Usage: `cargo run -p puy-testsuite --bin fmt-stdlib` (`--check` writes nothing and fails when a
//! file is not formatted).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use puy_testsuite::TESTS_DIR;
use puy_testsuite::kept_formatted::{STDLIB_UNITS, first_difference, format_kept, is_kept};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = match args.as_slice() {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => {
            eprintln!("usage: fmt-stdlib [--check]");
            return ExitCode::from(2);
        }
    };
    let root = Path::new(TESTS_DIR)
        .parent()
        .expect("tests/ is in the root of the repository");
    let mut files = Vec::new();
    for dir in [STDLIB_UNITS, "examples"] {
        collect(root, &root.join(dir), &mut files);
    }
    files.sort();
    let mut failed = false;
    let mut changed = 0;
    for (rel, path) in &files {
        let text = match std::fs::read(path) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("{rel}: cannot read: {e}");
                failed = true;
                continue;
            }
        };
        let formatted = match format_kept(rel, &text) {
            Ok(formatted) => formatted,
            Err(e) => {
                eprintln!("{e}");
                failed = true;
                continue;
            }
        };
        if formatted.as_bytes() == text {
            continue;
        }
        changed += 1;
        if check {
            let old = String::from_utf8_lossy(&text);
            eprintln!(
                "{rel}: not formatted\n{}",
                first_difference(&old, &formatted)
            );
            failed = true;
        } else if let Err(e) = std::fs::write(path, &formatted) {
            eprintln!("{rel}: cannot write: {e}");
            failed = true;
        } else {
            println!("{rel}");
        }
    }
    let verb = if check { "not formatted" } else { "formatted" };
    println!("{changed} of {} files {verb}", files.len());
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The files under `dir` kept formatted, with their paths from `root` (with `/`).
fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read the directory {}: {e}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|e| panic!("cannot read the directory {}: {e}", dir.display()))
            .path();
        if path.is_dir() {
            collect(root, &path, out);
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .expect("the files are under the root")
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if is_kept(&rel) {
            out.push((rel, path));
        }
    }
}
