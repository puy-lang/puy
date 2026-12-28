//! The examples in the documentation comments of the standard library run as they say
//! (`docs/spec/doc-comments.md` 4.7), through `puy test`.

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::path::Path;
use std::process::Command;

/// The documentation comments of the unit, each under a heading with the declaration it is for.
fn comments_of(unit: &puy_stdlib::Unit) -> String {
    let mut out = String::new();
    let mut comment = String::new();
    for line in unit.documented_source().lines() {
        if let Some(text) = line.trim().strip_prefix("///") {
            comment.push_str(text.strip_prefix(' ').unwrap_or(text));
            comment.push('\n');
        } else if !comment.is_empty() {
            out.push_str(&format!("\n# `{}`\n\n{comment}", line.trim()));
            comment.clear();
        }
    }
    out
}

// `puy test` does not look at the units of the standard library, so an example that no longer
// does what it says would be noticed only by a reader who tries it.
#[test]
fn examples_do_what_they_say() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stdlib_examples");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("docs")).expect("create the test directory");
    for unit in puy_stdlib::UNITS {
        let comments = comments_of(unit);
        if comments.contains("```pascal") {
            fs::write(dir.join(format!("docs/{}.md", unit.name)), comments)
                .expect("write the comments");
        }
    }
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"demo\"\nedition = \"2027\"\n\n[test]\nmarkdown = [\"docs/*.md\"]\n",
    )
    .expect("write puy.toml");
    let out = Command::new(env!("CARGO_BIN_EXE_puy"))
        .args(["test", "--timeout", "60"])
        .current_dir(&dir)
        .env("PUY_HOME", dir.join("puy-home"))
        .output()
        .expect("run puy");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("(example)"), "no example ran: {stdout}");
}
