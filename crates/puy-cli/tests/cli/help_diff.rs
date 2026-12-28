//! Runs the examples in the summary of `puy help diff` (`docs/spec/doc-comments.md` 6.1).

use std::fs;
use std::path::Path;

use super::{Outcome, run};

const SUMMARY: &str = include_str!("../../src/help_diff.md");
const FILE: &str = "example.pas";

/// The lines of `code` annotated with `marker`, by number (from 1), and what follows it.
fn annotations<'a>(code: &'a str, marker: &str) -> Vec<(usize, &'a str)> {
    code.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let (_, note) = line.split_once(marker)?;
            Some((i + 1, note.trim_end()))
        })
        .collect()
}

/// The code blocks: the line each starts at, what follows the opening fence, and the code.
fn blocks(text: &str) -> Vec<(usize, &str, String)> {
    let mut found = Vec::new();
    let mut open: Option<(usize, &str, String)> = None;
    for (i, line) in text.lines().enumerate() {
        match (&mut open, line.strip_prefix("```")) {
            (None, Some(info)) => open = Some((i + 1, info, String::new())),
            (Some(_), Some(_)) => found.extend(open.take()),
            (Some((_, _, code)), None) => {
                code.push_str(line);
                code.push('\n');
            }
            (None, None) => {}
        }
    }
    assert!(open.is_none(), "a code block is not closed");
    found
}

/// The line and code of each error reported (`error[E0700]: ...`, then `  --> example.pas:1:5`).
fn errors(stderr: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut code = None;
    for line in stderr.lines() {
        if let Some(rest) = line.strip_prefix("error[") {
            code = rest.split_once(']').map(|(code, _)| code);
        } else if let Some(place) = line.trim_start().strip_prefix("--> example.pas:")
            && let Some(code) = code.take()
        {
            let number = place.split(':').next().and_then(|n| n.parse().ok());
            found.push((number.expect("a line number"), code));
        }
    }
    found.sort_unstable();
    found
}

/// What is wrong with an example, if anything.
fn check(dir: &Path, info: &str, code: &str) -> Result<(), String> {
    let puy = |command: &str| -> Outcome {
        fs::write(dir.join(FILE), code).expect("write the example");
        run(dir, &[command.to_string(), FILE.to_string()], b"")
    };
    match info {
        "delphi" => Ok(()),
        "pascal compile-fail" => {
            let expected = annotations(code, "// error: ");
            if expected.is_empty() {
                return Err("no `// error:`".to_string());
            }
            let stderr = String::from_utf8_lossy(&puy("check").stderr).into_owned();
            if errors(&stderr) != expected {
                return Err(format!("expected {expected:?}, found\n{stderr}"));
            }
            Ok(())
        }
        "pascal" => {
            let out = puy("run");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let expected: Vec<&str> = annotations(code, "// => ").iter().map(|a| a.1).collect();
            if stdout.lines().collect::<Vec<_>>() != expected {
                return Err(format!("expected {expected:?}, found\n{stdout}{stderr}"));
            }
            let as_expected = match annotations(code, "// raises: ")[..] {
                [] => out.code == 0 && stderr.is_empty(),
                [(line, class)] => {
                    out.code == 1
                        && stderr.starts_with(&format!("error: uncaught exception {class}: "))
                        && stderr.contains(&format!("({FILE}:{line})"))
                }
                _ => return Err("more than one `// raises:`".to_string()),
            };
            if !as_expected {
                return Err(format!("exit code {}\n{stderr}", out.code));
            }
            Ok(())
        }
        _ => Err(format!("unknown kind of block `{info}`")),
    }
}

// The summary says what puy does: a change of behavior that makes an example wrong fails here.
#[test]
fn help_diff_examples() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("help_diff_examples");
    fs::create_dir_all(&dir).expect("make the folder of the examples");
    let blocks = blocks(SUMMARY);
    assert!(!blocks.is_empty(), "no examples");
    let failures: Vec<String> = blocks
        .iter()
        .filter_map(|(line, info, code)| {
            let problem = check(&dir, info, code).err()?;
            Some(format!("help_diff.md:{line}: {problem}"))
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
