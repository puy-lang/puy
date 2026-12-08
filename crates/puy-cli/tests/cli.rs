//! Tests through the `puy` command (`docs/design/testing.md` 3.10).
//!
//! 1. Runs the executable cases in `tests/diff/` and `tests/golden/` also as `puy run` child
//!    processes, and checks that stdout, stderr, and exit code match the runner (`puy-testsuite`).
//! 2. Runs the cases in `tests/cli/` (things only the CLI produces: inline metadata E2507,
//!    `puy fix` lines, usage error exit code 2, `--format json`, `-e`, stdin) with the arguments
//!    in `<name>.cmd` and optional environment overrides in `<name>.env`. A case with
//!    `<name>.os` runs only on the operating systems it lists.
//!
//! `PUY_UPDATE_GOLDEN=1` rewrites `.out` / `.err` / `.code` / `.xml` / `.fixed.pas` in `tests/cli/`.
//! Native only (spawns child processes).

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn puy() -> &'static str {
    env!("CARGO_BIN_EXE_puy")
}

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

fn update() -> bool {
    std::env::var_os("PUY_UPDATE_GOLDEN").is_some_and(|v| !v.is_empty() && v != "0")
}

struct Outcome {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: i32,
}

/// Runs `puy` with arguments in `cwd`, feeding `stdin` to standard input.
fn run(cwd: &Path, args: &[String], stdin: &[u8]) -> Outcome {
    run_with_env(cwd, args, stdin, Vec::new())
}

fn run_with_env(cwd: &Path, args: &[String], stdin: &[u8], env: Vec<(String, String)>) -> Outcome {
    let mut child = Command::new(puy())
        .args(args)
        .current_dir(cwd)
        .env("PUY_STDOUT_BUFFERING", "full")
        // The records of the log (the runtime warnings) without their time, to the standard
        // error (docs/design/logging.md 6.1)
        .env("PUY_LOG_TIME", "none")
        .env_remove("PUY_LOG_LEVEL")
        .env_remove("PUY_LOG_FORMAT")
        .env_remove("PUY_LOG_OUTPUT")
        .env_remove("PUY_RUNTIME_INFO")
        .env_remove("PUY_RUNTIME_INFO_FILE")
        .env_remove("NO_COLOR")
        .env_remove("CLICOLOR_FORCE")
        // Same environment variables as the runner's (puy-testsuite) `FixedEnv`
        .env("PUY_TEST_HOME", "/home/puy")
        .env("EMPTY", "")
        .env_remove("PUY_TEST_MISSING")
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn puy");
    {
        let mut input = child.stdin.take().unwrap();
        // Writing may fail for a child process that exits without reading
        let _ = input.write_all(stdin);
    }
    let out = child.wait_with_output().expect("wait puy");
    Outcome {
        stdout: out.stdout,
        stderr: out.stderr,
        code: exit_code(&out.status),
    }
}

/// The exit code, or for a process ended by a signal 128 + its number, as a POSIX shell shows
/// it (`docs/design/process.md` 7.2).
fn exit_code(status: &std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(status) {
        return 128 + signal;
    }
    status.code().unwrap_or(-1)
}

/// Reads the file with the same stem.
fn sibling(pas: &Path, ext: &str) -> Option<Vec<u8>> {
    let p = pas.with_extension(ext);
    fs::read(&p).ok()
}

fn parse_code(bytes: &[u8]) -> i32 {
    String::from_utf8_lossy(bytes).trim().parse().unwrap()
}

/// Arguments from `.args` (one per line; same as `puy-testsuite`).
fn parse_args(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect()
}

/// Optional environment overrides from `<name>.env`, one `name=value` per line.
fn read_env(path: &Path) -> Vec<(String, String)> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => panic!("{}: {err}", path.display()),
    };
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(i, line)| {
            let (name, value) = line
                .split_once('=')
                .unwrap_or_else(|| panic!("{}:{}: expected name=value", path.display(), i + 1));
            (name.to_owned(), value.to_owned())
        })
        .collect()
}

/// Arguments from `.cmd` (whitespace-separated; wrap in `'...'` / `"..."` to include whitespace).
fn parse_cmd(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in text.trim().chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                has = true;
            }
            None if c.is_whitespace() => {
                if has {
                    args.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            None => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        args.push(cur);
    }
    args
}

/// Replaces the time of each test on the lines of `puy test` (`(12ms)` at the end of a line;
/// `docs/spec/test.md` 5) with `(Nms)`, so that the expected output does not depend on the
/// machine.
fn mask_durations(stdout: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stdout);
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        let masked = body.strip_suffix("ms)").and_then(|rest| {
            let open = rest.rfind(" (")?;
            let digits = &rest[open + 2..];
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| format!("{} (Nms)", &rest[..open]))
        });
        match masked {
            Some(m) => {
                out.push_str(&m);
                out.push_str(&line[body.len()..]);
            }
            None => out.push_str(line),
        }
    }
    out.into_bytes()
}

/// Sets the elapsed times in JSON and JUnit to zero for comparison.
fn mask_report_times(report: &[u8], prefix: &str, replacement: &str) -> Vec<u8> {
    let mut text = String::from_utf8_lossy(report).into_owned();
    let mut start = 0;
    while let Some(offset) = text[start..].find(prefix) {
        start += offset + prefix.len();
        let len = text[start..]
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'.')
            .count();
        if len > 0 {
            text.replace_range(start..start + len, replacement);
            start += replacement.len();
        }
    }
    text.into_bytes()
}

/// Copies a directory, leaving out the expected files after the command (`*.fixed.pas` of
/// `puy fix`, `*.after`).
fn copy_tree(from: &Path, to: &Path) {
    if from.is_dir() {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let p = entry.unwrap().path();
            copy_tree(&p, &to.join(p.file_name().unwrap()));
        }
    } else if !is_fixed_expectation(from) {
        fs::copy(from, to).unwrap();
    }
}

fn is_fixed_expectation(p: &Path) -> bool {
    p.file_name().is_some_and(|n| {
        let n = n.to_string_lossy();
        n.ends_with(".fixed.pas") || n.ends_with(".after")
    })
}

/// The file an expected file after the command stands for: `<path>.pas` for `<path>.fixed.pas`
/// (the result of `puy fix`), `<path>` for `<path>.after` (a file the command writes, such as a
/// snapshot of `puy test --update`).
fn expected_target(rel: &Path) -> String {
    let rel = rel.to_string_lossy();
    match rel.strip_suffix(".after") {
        Some(t) => t.to_string(),
        None => rel.replace(".fixed.pas", ".pas"),
    }
}

/// The expected files after the command under `dir`, as paths relative to it.
fn fixed_expectations(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir.join(rel))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        let r = rel.join(p.file_name().unwrap());
        if p.is_dir() {
            fixed_expectations(dir, &r, out);
        } else if is_fixed_expectation(&p) {
            out.push(r);
        }
    }
}

/// Makes the files named in `<name>.readonly` (one path per line) read-only, so that `puy fix`
/// fails to write them. `false` if the files stay writable (running as root on Unix), when the
/// case cannot be run.
fn make_readonly(work: &Path, list: &[u8], readonly: bool) -> bool {
    for line in String::from_utf8_lossy(list)
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        let p = work.join(line.trim());
        let mut perm = fs::metadata(&p).unwrap().permissions();
        perm.set_readonly(readonly);
        fs::set_permissions(&p, perm).unwrap();
        if readonly && fs::OpenOptions::new().write(true).open(&p).is_ok() {
            return false;
        }
    }
    true
}

fn diff_message(what: &str, expected: &[u8], actual: &[u8]) -> String {
    format!(
        "{what} differs\n--- expected ---\n{}\n--- actual ---\n{}\n",
        String::from_utf8_lossy(expected),
        String::from_utf8_lossy(actual)
    )
}

fn compare(
    what: &str,
    expected: &[u8],
    actual: &[u8],
    update_path: Option<&Path>,
    failures: &mut Vec<String>,
) {
    if expected == actual {
        return;
    }
    match update_path {
        Some(p) if update() => {
            if actual.is_empty() {
                let _ = fs::remove_file(p);
            } else {
                fs::write(p, actual).unwrap();
            }
        }
        _ => failures.push(diff_message(what, expected, actual)),
    }
}

/// Runner cases that should give the same result under `puy run`.
fn runnable_cases() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for group in ["diff", "golden"] {
        let mut stack = vec![tests_dir().join(group)];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "pas")
                    && !path.to_string_lossy().ends_with(".fixed.pas")
                {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out
}

/// Strips the CLI-only `help:` lines (`spec/diagnostics.md` 10.4; the `puy fix` and `puy explain`
/// hints) from stderr. They are not part of `.diag` (`design/testing.md` 3.6), so re-runs of runner
/// cases don't compare them (the line format is pinned by the `tests/cli/` cases).
fn strip_cli_help_lines(stderr: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stderr);
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let is_help = line.starts_with("help: ")
            && (line.contains("can be applied with `puy fix`")
                || line.contains("try `puy explain"));
        if !is_help {
            out.push_str(line);
        }
    }
    out.into_bytes()
}

#[test]
fn runner_cases_through_puy_run() {
    let mut failures = Vec::new();
    let mut count = 0;
    for pas in runnable_cases() {
        let src = fs::read(&pas).unwrap();
        let cfg = puy_testsuite::parse_config(&src).unwrap();
        // Skip cases with conditions the CLI cannot set (host presence, limits, release, merged stderr)
        if cfg.release
            || cfg.no_console
            || cfg.no_env
            || cfg.stack_limit.is_some()
            || cfg.memory_limit.is_some()
            || cfg.merge_stderr
            || cfg.test_ext
            || cfg.test_fs
            || cfg.no_fs
            || cfg.no_process
            || cfg.test_net
            || cfg.tls
            || cfg.no_net
            || cfg.test_pipes
            || cfg.test_child
            || cfg.absent_unsupported
            || cfg.clock.is_some()
            || cfg.no_clock
            || cfg.random.is_some()
            || cfg.no_random
            || cfg.long_host_operation_ms.is_some()
        {
            continue;
        }
        // Only cases that execute (have `.out`, `.code`, or `.err`)
        let out = sibling(&pas, "out");
        let code = sibling(&pas, "code");
        let err = sibling(&pas, "err");
        if out.is_none() && code.is_none() && err.is_none() {
            continue;
        }
        let name = pas.file_name().unwrap().to_string_lossy().to_string();
        let mut args = vec!["run".to_string()];
        if let Some(b) = &cfg.stdout_buffering {
            args.push("--stdout-buffering".into());
            args.push(b.clone());
        }
        if let Some(l) = &cfg.log_level {
            args.push("--log-level".into());
            args.push(l.clone());
        }
        if let Some(f) = &cfg.log_format {
            args.push("--log-format".into());
            args.push(f.clone());
        }
        for d in &cfg.defines {
            args.push("--define".into());
            args.push(d.clone());
        }
        args.push(name.clone());
        if let Some(a) = sibling(&pas, "args") {
            args.extend(parse_args(&a));
        }
        let stdin = sibling(&pas, "in").unwrap_or_default();
        let env = match &cfg.log_time {
            Some(t) => vec![("PUY_LOG_TIME".to_string(), t.clone())],
            None => Vec::new(),
        };
        let r = run_with_env(pas.parent().unwrap(), &args, &stdin, env);
        let mut expected_err = sibling(&pas, "diag").unwrap_or_default();
        expected_err.extend(err.unwrap_or_default());
        let mut f = Vec::new();
        compare("stdout", &out.unwrap_or_default(), &r.stdout, None, &mut f);
        compare(
            "stderr",
            &expected_err,
            &strip_cli_help_lines(&r.stderr),
            None,
            &mut f,
        );
        let want_code = code.map(|c| parse_code(&c)).unwrap_or(0);
        if r.code != want_code {
            f.push(format!("exit code: expected {want_code}, got {}", r.code));
        }
        if !f.is_empty() {
            failures.push(format!("[{name}]\n{}", f.join("")));
        }
        count += 1;
    }
    assert!(count > 0, "no runnable cases found");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every program in `examples/` runs to completion with exit code 0, prints something and writes
/// nothing to stderr (no diagnostics or warnings), so the samples keep working as the language
/// changes. A directory with `puy.toml` is a multi-file example, run as `puy run main.pas` inside
/// it. `puy run` does not enable leak detection, so leaks are checked by the `puy-testsuite`
/// runner, which also runs `examples/` (`docs/design/testing.md` 3.11).
#[test]
fn examples_run_cleanly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    // (directory to run in, file to pass to `puy run`)
    let mut programs: Vec<(PathBuf, String)> = Vec::new();
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() && p.join("puy.toml").is_file() {
            programs.push((p, "main.pas".into()));
        } else if name.ends_with(".pas") {
            programs.push((dir.clone(), name));
        }
    }
    programs.sort();
    assert!(
        programs.iter().any(|(d, _)| *d == dir),
        "no single-file examples found"
    );
    assert!(
        programs.iter().any(|(d, _)| *d != dir),
        "no multi-file examples found"
    );
    let mut failures = Vec::new();
    for (cwd, name) in &programs {
        let r = run(cwd, &["run".into(), name.clone()], b"");
        if r.code != 0 || !r.stderr.is_empty() || r.stdout.is_empty() {
            failures.push(format!(
                "[{}] exit code {}, stdout {} bytes\n{}",
                cwd.join(name).display(),
                r.code,
                r.stdout.len(),
                String::from_utf8_lossy(&r.stderr)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Run the report example's four tests, including its checked-in snapshot, through package discovery.
#[test]
fn examples_test_report_runs_cleanly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/test_report");
    let r = run(&dir, &["test".into(), "--seed".into(), "1".into()], b"");
    let stdout = String::from_utf8_lossy(&r.stdout);
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.code, 0, "{stdout}\n{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("test result: ok. 4 ok;")),
        "{stdout}"
    );
}

/// Nesting-limit cases also pass on the main thread with `puy check` (`design/testing.md` 3.9).
#[test]
fn nesting_limit_on_main_thread() {
    let dir = tests_dir().join("golden/syntax");
    let ok = run(&dir, &["check".into(), "nest_256.pas".into()], b"");
    assert_eq!(ok.code, 0, "{}", String::from_utf8_lossy(&ok.stderr));
    let ng = run(&dir, &["check".into(), "nest_257.pas".into()], b"");
    assert_eq!(ng.code, 1);
    let diag = fs::read(dir.join("nest_257.diag")).unwrap();
    assert!(
        ng.stderr.starts_with(&diag),
        "{}",
        String::from_utf8_lossy(&ng.stderr)
    );
}

/// A string the system refuses to allocate is `EOutOfMemory`, caught by the program, on every
/// path that takes the length of a new string from a value (`docs/spec/semantics.md` 3.5). The
/// refusal comes from `ulimit -v`, so this runs on Linux only (a case in `tests/` cannot limit
/// the process; `design/testing.md` 3.6).
#[cfg(target_os = "linux")]
#[test]
fn string_refused_by_the_system_is_out_of_memory() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("refused-string");
    fs::create_dir_all(&dir).unwrap();
    // Each length is within the string length limit and there is no isolate limit, so only the
    // system (1 GB of address space) refuses the gigabytes asked for
    let program = "program Refused;
uses System.SysUtils;
var
  N: Integer;
  S: string;
  U: UTF8String;

procedure Report(const What: string; E: Exception);
begin
  WriteLn(What, ': ', E.ClassName, ': ', E.Message);
end;

begin
  N := 2147483000;
  try S := StringOfChar('x', N); except on E: Exception do Report('StringOfChar', E); end;
  try SetLength(S, N); except on E: Exception do Report('SetLength', E); end;
  try SetLength(U, N); except on E: Exception do Report('SetLength UTF8String', E); end;
  try WriteLn('x':N); except on E: Exception do Report('width', E); end;
  try S := Format('%*d', [N, 1]); except on E: Exception do Report('Format width', E); end;
  try S := Format('%.*f', [N - 1000, 1.5]); except on E: Exception do Report('Format f', E); end;
  try S := Format('%.*e', [N - 1000, 1.5]); except on E: Exception do Report('Format e', E); end;
  try WriteLn(1.5:0:N - 1000); except on E: Exception do Report('X:W:D', E); end;
  S := StringOfChar('y', 3);
  WriteLn('still running: ', S);
end.
";
    fs::write(dir.join("refused.pas"), program).unwrap();
    let out = Command::new("sh")
        .arg("-c")
        .arg("ulimit -v 1000000 && exec \"$0\" run refused.pas")
        .arg(puy())
        .current_dir(&dir)
        .output()
        .expect("spawn sh");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(
        stdout,
        "StringOfChar: EOutOfMemory: out of memory
SetLength: EOutOfMemory: out of memory
SetLength UTF8String: EOutOfMemory: out of memory
width: EOutOfMemory: out of memory
Format width: EOutOfMemory: out of memory
Format f: EOutOfMemory: out of memory
Format e: EOutOfMemory: out of memory
X:W:D: EOutOfMemory: out of memory
still running: yyy
"
    );
    assert_eq!(stderr, "");
}

/// The copy of a written string into the standard output buffer is a copy of a Pascal value, so
/// a refusal of the system is `EOutOfMemory` the program catches, not F0003
/// (`docs/spec/semantics.md` 7.1). Linux only, for `ulimit -v` (`design/testing.md` 3.6).
#[cfg(target_os = "linux")]
#[test]
fn stdout_buffer_refused_by_the_system_is_out_of_memory() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("refused-stdout");
    fs::create_dir_all(&dir).unwrap();
    // The string (300 MB as UTF-16) and its UTF-8 text (450 MB) fit in the 1 GB of address
    // space, but a third copy of 450 MB into the buffer does not
    let program = "program Refused;
uses System.SysUtils;
var
  S: string;
begin
  S := StringOfChar('あ', 150000000);
  try Write(S); except on E: Exception do WriteLn('Write: ', E.ClassName, ': ', E.Message); end;
  S := '';
  WriteLn('still running');
end.
";
    fs::write(dir.join("refused.pas"), program).unwrap();
    let out = Command::new("sh")
        .arg("-c")
        .arg("ulimit -v 1000000 && exec \"$0\" run refused.pas")
        .arg(puy())
        .current_dir(&dir)
        .output()
        .expect("spawn sh");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
    assert_eq!(
        stdout,
        "Write: EOutOfMemory: out of memory
still running
"
    );
    assert_eq!(stderr, "");
}

/// `TFilePath.Resolve` follows symbolic links through the OS, while `Normalize` takes `..` by
/// name (`docs/spec/stdlib/Puy.Paths/README.md` 3). The runner's file system in memory has no
/// links, so this runs `puy` in a directory with one. Unix only, for making the link.
#[cfg(unix)]
#[test]
fn resolve_follows_symbolic_links() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("resolve-links");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("real/sub")).unwrap();
    fs::write(dir.join("real/f.txt"), "f").unwrap();
    std::os::unix::fs::symlink("real/sub", dir.join("link")).unwrap();
    let program = "program ResolveLinks;
uses Puy.Paths;
begin
  WriteLn(TFilePath('link/../f.txt').Resolve.ToString);
  WriteLn(TFilePath('link/../f.txt').Normalize.ToString);
end.
";
    fs::write(dir.join("resolve.pas"), program).unwrap();
    let out = run(&dir, &["run".into(), "resolve.pas".into()], b"");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    let canon = fs::canonicalize(&dir).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{}/real/f.txt\nf.txt\n", canon.display())
    );
}

/// `GetExecutablePath` names the `puy` binary running the script, not the script
/// (`docs/spec/stdlib/Puy.OS/README.md` 2.2). The path depends on the build, so a `tests/cli/`
/// case cannot hold it.
#[test]
fn executable_path_is_the_puy_binary() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("executable-path");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let program = "program ExecutablePath;
uses Puy.OS;
begin
  WriteLn(GetExecutablePath);
  WriteLn(GetExecutablePath(True));
end.
";
    fs::write(dir.join("exe.pas"), program).unwrap();
    let out = run(&dir, &["run".into(), "exe.pas".into()], b"");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{stdout}");
    let real = fs::canonicalize(puy()).unwrap();
    assert!(Path::new(lines[0]).is_absolute(), "{stdout}");
    assert_eq!(fs::canonicalize(lines[0]).unwrap(), real, "{stdout}");
    // The resolved form is the canonical path without Windows' `\\?\` prefix, which
    // `fs::canonicalize` keeps, so the two are compared as canonical paths.
    assert!(Path::new(lines[1]).is_absolute(), "{stdout}");
    assert!(!lines[1].starts_with(r"\\?\"), "{stdout}");
    assert_eq!(fs::canonicalize(lines[1]).unwrap(), real, "{stdout}");
}

/// Started through a symbolic link, `GetExecutablePath(True)` is the binary the link points to.
/// Unix only, for making the link.
#[cfg(unix)]
#[test]
fn executable_path_resolves_a_link_to_puy() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("executable-path-link");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let link = dir.join("puy-link");
    std::os::unix::fs::symlink(puy(), &link).unwrap();
    let program = "program ExecutablePathLink;
uses Puy.OS;
begin
  WriteLn(GetExecutablePath(True));
end.
";
    fs::write(dir.join("exe.pas"), program).unwrap();
    let out = Command::new(&link)
        .args(["run", "exe.pas"])
        .current_dir(&dir)
        .output()
        .expect("run puy through the link");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr:\n{stderr}");
    let real = fs::canonicalize(puy()).unwrap();
    assert_eq!(stdout.trim_end(), real.to_string_lossy(), "{stderr}");
}

/// A deadline stops a `ReadLn` waiting for standard input at once, and the bytes the host reads
/// afterwards stay in the buffer for the next read (`docs/spec/tasks.md` 11.1). The input is
/// written once the program has said it timed out, which a case's `.in` cannot do. The program
/// has one task: a scope with a deadline keeps the read on the runtime's thread all the same
/// (3).
#[test]
fn stdin_read_past_a_deadline_stays_buffered() {
    use std::io::BufRead;

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stdin-deadline");
    fs::create_dir_all(&dir).unwrap();
    let program = "program StdinDeadline;
uses System.SysUtils, Puy.Tasks;
var
  S: string;
begin
  try
    TTask.WithTimeout(100, procedure begin ReadLn(S); end);
    WriteLn('read in time: ', S);
  except
    on E: ETimeoutError do
      WriteLn('timed out');
  end;
  ReadLn(S);
  WriteLn('read: ', S);
end.
";
    fs::write(dir.join("deadline.pas"), program).unwrap();
    let mut child = Command::new(puy())
        .args(["run", "deadline.pas"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn puy");
    let mut input = child.stdin.take().unwrap();
    // Standard output is written out before the next read of standard input
    // (`docs/spec/semantics.md` 6.1): the line comes once the deadline has passed
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    output.read_line(&mut first).unwrap();
    assert_eq!(first, "timed out\n");
    input.write_all(b"hello\n").unwrap();
    drop(input);
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut output, &mut rest).unwrap();
    let out = child.wait_with_output().expect("wait puy");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
    assert_eq!(rest, "read: hello\n");
    assert_eq!(stderr, "");
}

fn check_kill_on_parent_exit(abrupt: bool) {
    use std::io::{BufRead, BufReader, Read};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let name = if abrupt { "abrupt" } else { "normal" };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("parent-exit-{name}"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("sleeper.pas"),
        "program Sleeper; uses System.SysUtils; begin Sleep(60000); end.",
    )
    .unwrap();
    let after_ready = if abrupt { "Sleep(60000);" } else { "" };
    fs::write(
        dir.join("parent.pas"),
        format!(
            "program Parent;
uses System.SysUtils, Puy.Process;
begin
  TCommand.Create(GetEnvironmentVariable('PUY_TEST_COMMAND')).Args(['run', 'sleeper.pas'])
    .KillOnParentExit.Spawn;
  WriteLn('ready');
  {after_ready}
end.
"
        ),
    )
    .unwrap();

    let mut parent = Command::new(puy())
        .args(["run", "parent.pas"])
        .current_dir(&dir)
        .env("PUY_TEST_COMMAND", puy())
        .env("PUY_STDOUT_BUFFERING", "line")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn the parent program");
    let mut output = BufReader::new(parent.stdout.take().expect("piped stdout"));
    let (ready, first_line) = mpsc::channel();
    let (finished, remainder) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let first = output.read_line(&mut line).map(|_| line);
        if ready.send(first).is_ok() {
            let mut rest = String::new();
            let _ = finished.send(output.read_to_string(&mut rest).map(|_| rest));
        }
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let line = first_line.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    if abrupt || !matches!(&line, Ok(Ok(line)) if line.trim_end() == "ready") {
        let _ = parent.kill();
    }
    let rest = remainder.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    if rest.is_err() {
        let _ = parent.kill();
    }
    let status = parent.wait().expect("reap the parent program");

    assert_eq!(
        line.expect("parent signaled readiness").unwrap().trim_end(),
        "ready"
    );
    assert_eq!(
        rest.expect("stdout reached EOF within 20 seconds").unwrap(),
        ""
    );
    assert_eq!(status.success(), !abrupt, "parent status: {status}");
    fs::remove_dir_all(dir).unwrap();
}

// The sleeping child must close its inherited stdout after the parent exits normally.
#[test]
fn kill_on_parent_exit_on_normal_exit() {
    check_kill_on_parent_exit(false);
}

// Killing the parent skips its exit handlers; the OS must stop the sleeping child.
#[cfg(any(target_os = "linux", windows))]
#[test]
fn kill_on_parent_exit_on_abrupt_death() {
    check_kill_on_parent_exit(true);
}

/// A file operation a deadline abandons (`AbandonBlocking`) leaves its stream broken
/// (`docs/spec/tasks.md` 5.4): later operations raise `EStreamError`. A read of a FIFO nobody
/// writes to blocks for good, which only the OS can give. The program has one task: the scope
/// with a deadline keeps the read on the runtime's thread (`docs/spec/tasks.md` 3). Linux only,
/// where a FIFO opened for reading and writing does not wait for a writer.
#[cfg(target_os = "linux")]
#[test]
fn abandoned_file_operation_breaks_the_stream() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("abandoned-file");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let made = Command::new("mkfifo")
        .arg("pipe")
        .current_dir(&dir)
        .status()
        .expect("spawn mkfifo");
    assert!(made.success());
    let program = "program AbandonedFile;
uses System.SysUtils, System.Classes, Puy.Tasks;
var
  B: TBytes;
begin
  var S := TFileStream.Create('pipe', fmOpenReadWrite);
  SetLength(B, 1);
  try
    TTask.WithTimeout(100, procedure begin S.Read(B, 0, 1); end,
      [TTimeoutOption.AbandonBlocking]);
  except
    on E: ETimeoutError do
      WriteLn('timed out');
  end;
  try
    S.Read(B, 0, 1);
  except
    on E: EStreamError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  S := nil;
end.
";
    fs::write(dir.join("abandoned.pas"), program).unwrap();
    let out = run(&dir, &["run".into(), "abandoned.pas".into()], b"");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "timed out\nEStreamError: the stream is broken: an operation on it was abandoned\n"
    );
    assert_eq!(stderr, "");
}

/// The first line of the record of a runtime warning (W0030) written by `puy run` to the file
/// `PUY_LOG_OUTPUT` names, with `PUY_LOG_TIME` and the variables `extra`, after the text the file
/// had: the standard error stays empty, and the file is appended to (`docs/spec/tasks.md` 10.0).
fn log_file_first_line(name: &str, time: &str, extra: &[(&str, &str)]) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let program = "program LogFile;
uses System.SysUtils, Puy.Tasks;

procedure Lose;
begin
  TTask.Future(procedure begin raise EInvalidOperation.Create('lost') end);
end;

begin
  Lose;
  TTask.Yield;
  WriteLn('done');
end.
";
    fs::write(dir.join("log_file.pas"), program).unwrap();
    fs::write(dir.join("log.txt"), "before\n").unwrap();
    let mut env = vec![
        ("PUY_LOG_OUTPUT".to_string(), "log.txt".to_string()),
        ("PUY_LOG_TIME".to_string(), time.to_string()),
    ];
    env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let out = run_with_env(&dir, &["run".into(), "log_file.pas".into()], b"", env);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");
    assert_eq!(stderr, "");
    let log = fs::read_to_string(dir.join("log.txt")).unwrap();
    let mut lines = log.lines();
    assert_eq!(lines.next(), Some("before"), "{log}");
    let first = lines.next().unwrap_or_default().to_string();
    assert_eq!(
        lines.next(),
        Some("  at LogFile.Lose.<anon1> (log_file.pas:6)"),
        "{log}"
    );
    first
}

/// Runs `program` (`runtime_info.pas`) with `puy run` and the arguments `args` before the file,
/// and the environment `env`, in a directory of its own (`docs/spec/stdlib/Puy.Runtime/README.md`
/// 5.6). Returns the directory with the outcome.
fn run_runtime_info(
    name: &str,
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> (PathBuf, Outcome) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("runtime_info.pas"), program).unwrap();
    let mut argv: Vec<String> = vec!["run".into()];
    argv.extend(args.iter().map(|a| a.to_string()));
    argv.push("runtime_info.pas".into());
    let env = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let out = run_with_env(&dir, &argv, b"", env);
    (dir, out)
}

/// The keys of every section of the runtime information (`puy.runtime-info/1`), in order.
const RUNTIME_INFO_KEYS: [&str; 7] = [
    "{\"schema\":\"puy.runtime-info/1\",\"runtime\":{",
    ",\"settings\":[",
    ",\"tls\":{",
    ",\"process\":{",
    ",\"isolate\":",
    ",\"logging\":{",
    "}}",
];

/// Checks that `line` is one runtime information with every section; the values differ from
/// machine to machine, so only the keys are checked. `isolate` says whether the isolate's
/// section is there (`null` after a fatal error).
fn assert_runtime_info(line: &str, isolate: bool) {
    let mut rest = line;
    for (idx, key) in RUNTIME_INFO_KEYS.iter().enumerate() {
        let at = rest
            .find(key)
            .unwrap_or_else(|| panic!("key {idx} `{key}` missing in {line}"));
        if idx == 0 {
            assert_eq!(at, 0, "{line}");
        }
        rest = &rest[at + key.len()..];
    }
    assert_eq!(rest, "", "{line}");
    assert_eq!(line.contains(",\"isolate\":{\"id\":0,"), isolate, "{line}");
    assert_eq!(line.contains(",\"isolate\":null,"), !isolate, "{line}");
}

const RUNTIME_INFO_HALT: &str = "program RuntimeInfo;
begin
  WriteLn('done');
  Halt(3);
end.
";

// `--runtime-info=startup` writes the runtime information as the first line of the standard
// error, before the program runs, and names the argument as the source of the setting.
#[test]
fn runtime_info_at_startup() {
    let program = "program RuntimeInfo;
begin
  WriteLn(ErrOutput, 'program');
end.
";
    let (_, out) = run_runtime_info(
        "runtime-info-startup",
        program,
        &["--runtime-info=startup"],
        &[],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 0, "stderr:\n{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{stderr}");
    assert_runtime_info(lines[0], true);
    assert!(
        lines[0].contains(r#"{"name":"runtime-info","value":"startup","source":"argument"}"#),
        "{stderr}"
    );
    assert_eq!(lines[1], "program", "{stderr}");
}

// `exit` writes the runtime information as the last line of the standard error even when the
// program ends with `Halt`, whose exit code stays; the variable is read without the argument.
#[test]
fn runtime_info_at_exit_after_halt() {
    let (_, out) = run_runtime_info(
        "runtime-info-exit",
        RUNTIME_INFO_HALT,
        &[],
        &[("PUY_RUNTIME_INFO", "exit")],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 3, "stderr:\n{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "{stderr}");
    assert_runtime_info(lines[0], true);
    assert!(
        lines[0].contains(r#"{"name":"runtime-info","value":"exit","source":"environment"}"#),
        "{stderr}"
    );
}

// The end's runtime information comes after the report of an uncaught exception, the last of
// the end of the program.
#[test]
fn runtime_info_at_exit_after_uncaught_exception() {
    let program = "program RuntimeInfo;
uses System.SysUtils;
begin
  raise EInvalidOperation.Create('boom');
end.
";
    let (_, out) = run_runtime_info(
        "runtime-info-exception",
        program,
        &["--runtime-info=exit"],
        &[],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 1, "stderr:\n{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines.first().copied(),
        Some("error: uncaught exception EInvalidOperation: boom"),
        "{stderr}"
    );
    assert_runtime_info(lines.last().copied().unwrap_or_default(), true);
}

// `both` writes two lines, and the argument wins over the variable.
#[test]
fn runtime_info_both() {
    let (_, out) = run_runtime_info(
        "runtime-info-both",
        RUNTIME_INFO_HALT,
        &["--runtime-info", "both"],
        &[("PUY_RUNTIME_INFO", "startup")],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 3, "stderr:\n{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{stderr}");
    for (idx, line) in lines.iter().enumerate() {
        assert_runtime_info(line, true);
        assert!(
            line.contains(r#"{"name":"runtime-info","value":"both","source":"argument"}"#),
            "{idx}: {stderr}"
        );
    }
}

// `PUY_RUNTIME_INFO_FILE` writes the runtime information to the file, overwriting what it had,
// and nothing to the standard error.
#[test]
fn runtime_info_to_a_file() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("runtime-info-file");
    let _ = fs::remove_dir_all(&dir);
    let (dir2, out) = run_runtime_info(
        "runtime-info-file",
        RUNTIME_INFO_HALT,
        &[],
        &[
            ("PUY_RUNTIME_INFO", "both"),
            ("PUY_RUNTIME_INFO_FILE", "info.jsonl"),
        ],
    );
    assert_eq!(dir, dir2);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 3, "stderr:\n{stderr}");
    assert_eq!(stderr, "");
    let text = fs::read_to_string(dir.join("info.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    for line in &lines {
        assert_runtime_info(line, true);
        assert!(
            line.contains(
                r#"{"name":"runtime-info-file","value":"info.jsonl","source":"environment"}"#
            ),
            "{text}"
        );
    }
    // A second run overwrites the file
    let out = run_with_env(
        &dir,
        &["run".into(), "runtime_info.pas".into()],
        b"",
        vec![
            ("PUY_RUNTIME_INFO".into(), "exit".into()),
            ("PUY_RUNTIME_INFO_FILE".into(), "info.jsonl".into()),
        ],
    );
    assert_eq!(out.code, 3);
    let text = fs::read_to_string(dir.join("info.jsonl")).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
}

// A run that ends before the program starts (a compile error) writes no line and leaves the file
// as it was: it is emptied only at the first line.
#[test]
fn runtime_info_file_kept_without_a_run() {
    let (dir, out) = run_runtime_info(
        "runtime-info-file-kept",
        "program RuntimeInfo; begin Undefined; end.",
        &["--runtime-info=both"],
        &[("PUY_RUNTIME_INFO_FILE", "info.jsonl")],
    );
    assert_eq!(out.code, 1, "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(fs::read_to_string(dir.join("info.jsonl")).unwrap(), "");
    fs::write(dir.join("info.jsonl"), "before\n").unwrap();
    let out = run_with_env(
        &dir,
        &[
            "run".into(),
            "--runtime-info=both".into(),
            "runtime_info.pas".into(),
        ],
        b"",
        vec![("PUY_RUNTIME_INFO_FILE".into(), "info.jsonl".into())],
    );
    assert_eq!(out.code, 1);
    assert_eq!(
        fs::read_to_string(dir.join("info.jsonl")).unwrap(),
        "before\n"
    );
}

// A file that cannot be opened is F0006, and the program does not run; the file is not opened
// unless the information is asked for.
#[test]
fn runtime_info_file_that_cannot_be_opened() {
    let missing = [("PUY_RUNTIME_INFO_FILE", "no-such-dir/info.jsonl")];
    let (_, out) = run_runtime_info(
        "runtime-info-file-missing",
        RUNTIME_INFO_HALT,
        &["--runtime-info=exit"],
        &missing,
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, 101, "stderr:\n{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    assert!(
        stderr.starts_with(
            "fatal[F0006]: invalid runtime setting `PUY_RUNTIME_INFO_FILE`: cannot open `no-such-dir/info.jsonl`: "
        ),
        "{stderr}"
    );
    let (_, out) = run_runtime_info("runtime-info-file-unused", RUNTIME_INFO_HALT, &[], &missing);
    assert_eq!(out.code, 3, "{}", String::from_utf8_lossy(&out.stderr));
}

/// Whether `text` is `YYYY-MM-DDTHH:MM:SS.mmm` (digits where the letters are).
fn is_timestamp_without_zone(text: &str) -> bool {
    let pattern = "0000-00-00T00:00:00.000";
    text.len() == pattern.len()
        && text
            .chars()
            .zip(pattern.chars())
            .all(|(c, p)| if p == '0' { c.is_ascii_digit() } else { c == p })
}

// `PUY_LOG_OUTPUT` sends the runtime warnings to a file opened to append, and `PUY_LOG_TIME=utc`
// starts each record with the time in UTC (`Z`).
#[test]
fn log_output_file_with_utc_time() {
    let first = log_file_first_line("log-output-utc", "utc", &[]);
    let (time, rest) = first.split_once(' ').unwrap_or_default();
    let time = time.strip_suffix('Z').unwrap_or_default();
    assert!(is_timestamp_without_zone(time), "{first}");
    assert_eq!(
        rest,
        "WARN  puy.runtime: exception in task 1 was never retrieved: EInvalidOperation: lost code=W0030 name=unretrieved-task-exception task=1",
        "{first}"
    );
}

// `PUY_LOG_TIME=local` writes the time with the offset of the local time `TZ` gives.
#[cfg(target_os = "linux")]
#[test]
fn log_output_file_with_local_time() {
    let first = log_file_first_line("log-output-local", "local", &[("TZ", "XST-9")]);
    let (time, rest) = first.split_once(' ').unwrap_or_default();
    let time = time.strip_suffix("+09:00").unwrap_or_default();
    assert!(is_timestamp_without_zone(time), "{first}");
    assert!(rest.starts_with("WARN  puy.runtime: "), "{first}");
}

/// The output of one `Write` / `WriteLn` statement is not mixed with another task's
/// (`docs/spec/tasks.md` 11.2), even past the size the buffer is written out at and with each
/// written out on the runtime's thread while the other task runs.
#[test]
fn write_statements_of_tasks_are_not_mixed() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("write-not-mixed");
    fs::create_dir_all(&dir).unwrap();
    let program = "program WriteNotMixed;
uses System.SysUtils, Puy.Tasks;

function Writer(C: Char): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      for var I := 1 to 20 do
        WriteLn(StringOfChar(C, 10000));
    end);
end;

begin
  var A := Writer('a');
  var B := Writer('b');
  A.Wait;
  B.Wait;
end.
";
    fs::write(dir.join("mixed.pas"), program).unwrap();
    for buffering in ["none", "full"] {
        let out = run(
            &dir,
            &[
                "run".into(),
                "--stdout-buffering".into(),
                buffering.into(),
                "mixed.pas".into(),
            ],
            b"",
        );
        assert_eq!(out.code, 0, "{buffering}");
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 40, "{buffering}");
        for line in lines {
            assert!(
                line.len() == 10000
                    && (line.bytes().all(|b| b == b'a') || line.bytes().all(|b| b == b'b')),
                "{buffering}: a mixed line"
            );
        }
    }
}

/// A running `puy serve` (`docs/spec/serve.md`): the child, the scheme and address of its
/// `Serving … at http://<address>/` line, and the root that line names.
struct Served {
    child: std::process::Child,
    root: String,
    scheme: String,
    address: String,
    stdout: io::BufReader<std::process::ChildStdout>,
    stderr: std::sync::mpsc::Receiver<String>,
}

/// Starts `puy serve` with `args` in `target/tmp/<name>`, whose `www` holds `a.txt` and an
/// empty `sub`, and waits for the line that says it serves. The rest of the standard error
/// comes through `stderr` once the process ends.
fn start_serve(name: &str, args: &[&str]) -> Served {
    use std::io::{BufRead, Read};
    use std::time::Duration;

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("www/sub")).unwrap();
    fs::write(dir.join("www/a.txt"), "hi\n").unwrap();
    let mut child = Command::new(puy())
        .arg("serve")
        .args(args)
        .current_dir(&dir)
        .env_remove("PUY_STDOUT_BUFFERING")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn puy serve");
    let mut errors = io::BufReader::new(child.stderr.take().expect("piped stderr"));
    let (first_tx, first_rx) = std::sync::mpsc::channel();
    let (rest_tx, rest_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = errors.read_line(&mut line);
        let _ = first_tx.send(line);
        let mut rest = String::new();
        let _ = errors.read_to_string(&mut rest);
        let _ = rest_tx.send(rest);
    });
    // The program is compiled at each start: a debug build takes a few seconds
    let Ok(line) = first_rx.recv_timeout(Duration::from_secs(120)) else {
        let _ = child.kill();
        panic!("puy serve did not start within 120 seconds");
    };
    let Some((root, scheme, address)) = line
        .trim_end()
        .strip_prefix("Serving ")
        .and_then(|l| l.rsplit_once(" at "))
        .and_then(|(root, url)| {
            let (scheme, rest) = url.split_once("://")?;
            Some((root, scheme, rest.strip_suffix('/')?))
        })
    else {
        let _ = child.kill();
        panic!("unexpected first line of puy serve: {line:?}");
    };
    Served {
        root: root.to_string(),
        scheme: scheme.to_string(),
        address: address.to_string(),
        stdout: io::BufReader::new(child.stdout.take().expect("piped stdout")),
        stderr: rest_rx,
        child,
    }
}

/// Sends `GET <target>` with `Connection: close` and returns the whole answer.
fn http_get(address: &str, target: &str) -> String {
    use std::io::Read;
    use std::time::Duration;

    let mut stream = std::net::TcpStream::connect(address).expect("connect to puy serve");
    let timeout = Some(Duration::from_secs(20));
    stream.set_read_timeout(timeout).unwrap();
    stream.set_write_timeout(timeout).unwrap();
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// Checks a log line of `puy serve` (`docs/spec/serve.md` 3): the local date and time, the
/// client, then `fields` (method, target, status, bytes), then the time taken.
fn check_serve_log(line: &str, fields: &[&str]) {
    let parts: Vec<&str> = line.trim_end().split(' ').collect();
    assert_eq!(parts.len(), 4 + fields.len(), "{line}");
    let date = parts[0].as_bytes();
    assert!(
        date.len() == 10 && date[4] == b'-' && date[7] == b'-',
        "{line}"
    );
    let time = parts[1].as_bytes();
    assert!(
        time.len() == 8 && time[2] == b':' && time[5] == b':',
        "{line}"
    );
    assert!(parts[2].starts_with("127.0.0.1:"), "{line}");
    assert_eq!(&parts[3..3 + fields.len()], fields, "{line}");
    let elapsed = parts[3 + fields.len()];
    let number = elapsed
        .strip_suffix("ms")
        .unwrap_or_else(|| panic!("{line}"));
    assert!(
        number.split_once('.').is_some_and(|(whole, tenths)| {
            !whole.is_empty()
                && tenths.len() == 1
                && whole
                    .bytes()
                    .chain(tenths.bytes())
                    .all(|b| b.is_ascii_digit())
        }),
        "{line}"
    );
}

/// Waits up to 20 seconds for the child to end.
fn wait_with_deadline(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        if let Some(status) = child.try_wait().expect("wait for puy serve") {
            return Some(status);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = child.kill();
    None
}

/// `THttpServer.Run` retries accept after the child reaches its file descriptor limit and
/// serves a new request after the held connections close. Each retry logs a structured warning
/// with the delay. Linux only, for `ulimit -n`.
#[cfg(target_os = "linux")]
#[test]
fn http_server_recovers_from_accept_descriptor_exhaustion() {
    use std::io::BufRead;
    use std::net::{SocketAddr, TcpStream};
    use std::process::Child;
    use std::time::Duration;

    struct ServerProcess(Child);
    impl Drop for ServerProcess {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("http-server-accept-retry");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("server.pas"),
        "program AcceptRetry;
uses Puy.Net.Sockets, Puy.Net.HttpServer;
var Server: THttpServer;
begin
  var Options := THttpServerOptions.Default;
  Options.ReadHeaderTimeout := -1;
  Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Server.Shutdown;
      Result := THttpServerResponse.Text('recovered');
    end, Options);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  WriteLn(ErrOutput, Server.LocalEndPoints[0].ToString);
  Server.Run;
end.
",
    )
    .unwrap();
    let fd_limit = 32;
    let mut server = ServerProcess(
        Command::new("sh")
            .args([
                "-c",
                "ulimit -n \"$1\" && exec \"$0\" run server.pas",
                puy(),
                &fd_limit.to_string(),
            ])
            .current_dir(&dir)
            .env("LC_ALL", "C")
            .env("PUY_LOG_FORMAT", "json")
            .env("PUY_LOG_LEVEL", "warn")
            .env("PUY_LOG_TIME", "none")
            .env_remove("PUY_LOG_OUTPUT")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start puy with a reduced file descriptor limit"),
    );
    let stderr = server.0.stderr.take().expect("piped stderr");
    let (send_line, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in io::BufReader::new(stderr).lines().map_while(Result::ok) {
            if send_line.send(line).is_err() {
                break;
            }
        }
    });
    let line = lines
        .recv_timeout(Duration::from_secs(120))
        .expect("puy writes the listening address");
    let address: SocketAddr = line
        .parse()
        .unwrap_or_else(|_| panic!("expected listening address, got {line:?}"));

    // Keep sockets idle to occupy the child's descriptors. Its listener and standard I/O
    // already use some of the limit, so at least one connection will be waiting in the backlog.
    let timeout = Duration::from_secs(20);
    let held: Vec<_> = (0..fd_limit)
        .map_while(|_| TcpStream::connect_timeout(&address, timeout).ok())
        .collect();
    let warning_prefix = concat!(
        r#"{"schema":"puy.log/1","level":"warn","logger":"puy.http","#,
        r#""msg":"accept failed; retrying","#,
    );
    let error_prefix = r#""error":{"class":"ESocketError","message":"cannot accept a connection:"#;
    for delay in [5, 10, 20, 40, 80, 160, 320, 640, 1000, 1000] {
        let line = lines.recv_timeout(timeout).expect("accept error on stderr");
        assert!(
            line.starts_with(warning_prefix)
                && line.contains(error_prefix)
                && line.contains("Too many open files")
                && line.ends_with(&format!(r#","retry_ms":{delay}}}"#)),
            "expected an accept retry in {delay} ms after EMFILE, got {line:?}"
        );
    }

    drop(held);
    let response = http_get(&address.to_string(), "/");
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
    assert!(response.ends_with("\r\n\r\nrecovered"), "{response}");
    assert_eq!(
        wait_with_deadline(&mut server.0).and_then(|s| s.code()),
        Some(0)
    );
}

/// `puy serve` serves the directory on 127.0.0.1 with `Cache-Control: no-cache` and a listing,
/// writes a log line per request to the standard output, and stops on SIGTERM with exit code 0
/// and nothing more on the standard error (`docs/spec/serve.md` 2, 3). Unix only, for `kill`.
#[cfg(unix)]
#[test]
fn serve_answers_logs_and_stops_on_sigterm() {
    use std::io::BufRead;

    let mut served = start_serve("serve-sigterm", &["--port", "0", "www"]);
    let file = http_get(&served.address, "/a.txt");
    let listing = http_get(&served.address, "/");
    let mut lines = [String::new(), String::new()];
    for line in &mut lines {
        served.stdout.read_line(line).unwrap();
    }
    let killed = Command::new("kill")
        .args(["-TERM", &served.child.id().to_string()])
        .status()
        .expect("spawn kill");
    let status = wait_with_deadline(&mut served.child);

    let www =
        fs::canonicalize(Path::new(env!("CARGO_TARGET_TMPDIR")).join("serve-sigterm/www")).unwrap();
    assert_eq!(served.root, www.display().to_string());
    assert_eq!(served.scheme, "http");
    assert!(
        served.address.starts_with("127.0.0.1:"),
        "{}",
        served.address
    );
    assert!(file.starts_with("HTTP/1.1 200 OK\r\n"), "{file}");
    assert!(file.contains("\r\nCache-Control: no-cache\r\n"), "{file}");
    assert!(file.ends_with("\r\n\r\nhi\n"), "{file}");
    assert!(listing.starts_with("HTTP/1.1 200 OK\r\n"), "{listing}");
    assert!(
        listing
            .contains("<li><a href=\"sub/\">sub/</a></li>\n<li><a href=\"a.txt\">a.txt</a></li>"),
        "{listing}"
    );
    check_serve_log(&lines[0], &["GET", "/a.txt", "200", "3"]);
    check_serve_log(&lines[1], &["GET", "/", "200", "209"]);
    assert!(killed.success());
    assert_eq!(status.map(|s| s.code()), Some(Some(0)));
    let rest = served
        .stderr
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the standard error ends");
    assert_eq!(rest, "");
}

/// `--no-listing` answers 404 for a directory without `index.html` (`docs/spec/serve.md` 2).
#[test]
fn serve_no_listing_answers_not_found_for_a_directory() {
    use std::io::BufRead;

    let mut served = start_serve("serve-no-listing", &["--port", "0", "--no-listing", "www"]);
    let listing = http_get(&served.address, "/sub/");
    let mut line = String::new();
    served.stdout.read_line(&mut line).unwrap();
    let _ = served.child.kill();
    let _ = served.child.wait();

    assert!(
        listing.starts_with("HTTP/1.1 404 Not Found\r\n"),
        "{listing}"
    );
    check_serve_log(&line, &["GET", "/sub/", "404", "9"]);
}

/// `--tls-cert` and `--tls-key` serve HTTPS: the `Serving` line says `https://`, a client that
/// trusts the certificate gets the file with http/1.1 by ALPN, and the request is logged
/// (`docs/spec/serve.md` 1, 2). Where the native runtime has TLS.
#[cfg(not(target_family = "wasm"))]
#[test]
fn serve_tls_answers_over_https() {
    use std::io::{BufRead, Read};
    use std::sync::Arc;

    let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()])
        .expect("a self-signed test certificate");
    let pems = Path::new(env!("CARGO_TARGET_TMPDIR")).join("serve-tls-pem");
    fs::create_dir_all(&pems).unwrap();
    let cert = pems.join("cert.pem");
    let key = pems.join("key.pem");
    fs::write(&cert, identity.cert.pem()).unwrap();
    fs::write(&key, identity.signing_key.serialize_pem()).unwrap();
    let mut served = start_serve(
        "serve-tls",
        &[
            "--port",
            "0",
            "--tls-cert",
            cert.to_str().unwrap(),
            "--tls-key",
            key.to_str().unwrap(),
            "www",
        ],
    );

    let mut roots = rustls::RootCertStore::empty();
    roots.add(identity.cert.der().clone()).unwrap();
    let mut config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let connection =
        rustls::ClientConnection::new(Arc::new(config), "localhost".try_into().unwrap()).unwrap();
    let socket = std::net::TcpStream::connect(&served.address).expect("connect to puy serve");
    let mut tls = rustls::StreamOwned::new(connection, socket);
    write!(
        tls,
        "GET /a.txt HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    tls.read_to_string(&mut answer).unwrap();
    let alpn = tls.conn.alpn_protocol().map(<[u8]>::to_vec);
    let mut line = String::new();
    served.stdout.read_line(&mut line).unwrap();
    let _ = served.child.kill();
    let _ = served.child.wait();

    assert_eq!(served.scheme, "https");
    assert!(
        served.address.starts_with("127.0.0.1:"),
        "{}",
        served.address
    );
    assert_eq!(alpn.as_deref(), Some(&b"http/1.1"[..]));
    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    assert!(answer.ends_with("\r\n\r\nhi\n"), "{answer}");
    check_serve_log(&line, &["GET", "/a.txt", "200", "3"]);
}

/// Cases in `tests/cli/<name>/`. The directory is copied to `target/tmp` before running (because
/// `puy fix` rewrites files).
#[test]
fn cli_cases() {
    let root = tests_dir().join("cli");
    let tmp_root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-cases");
    let _ = fs::remove_dir_all(&tmp_root);
    let mut failures = Vec::new();
    let mut dirs: Vec<PathBuf> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "no cases under tests/cli");
    for dir in dirs {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let stem = dir.join(&name);
        // A case that depends on the OS (multicast routes, for one) lists where it runs.
        if let Ok(list) = fs::read_to_string(stem.with_extension("os"))
            && !list.split_whitespace().any(|os| os == std::env::consts::OS)
        {
            eprintln!("skipped (runs on {}): {name}", list.trim());
            continue;
        }
        // A case that needs TLS (`puy serve --tls-cert`) has `<name>.tls`.
        if stem.with_extension("tls").exists() && !puy_runtime_native::TLS_AVAILABLE {
            eprintln!("skipped (tls unavailable): {name}");
            continue;
        }
        let cmd = fs::read(stem.with_extension("cmd"))
            .unwrap_or_else(|_| panic!("{name}: missing {name}.cmd"));
        let args = parse_cmd(&cmd);
        let env = read_env(&stem.with_extension("env"));
        // Copy program inputs, including subdirectories, but omit runner metadata and snapshots.
        let work = tmp_root.join(&name);
        fs::create_dir_all(&work).unwrap();
        for entry in fs::read_dir(&dir).unwrap() {
            let p = entry.unwrap().path();
            let fname = p.file_name().unwrap().to_string_lossy().to_string();
            let is_runner_file = p.file_stem() == stem.file_name()
                && matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some(
                        "cmd"
                            | "env"
                            | "in"
                            | "os"
                            | "tls"
                            | "out"
                            | "err"
                            | "code"
                            | "readonly"
                            | "xml"
                    )
                );
            if !is_runner_file {
                copy_tree(&p, &work.join(&fname));
            }
        }
        let readonly = fs::read(stem.with_extension("readonly")).ok();
        if let Some(list) = &readonly
            && !make_readonly(&work, list, true)
        {
            make_readonly(&work, list, false);
            eprintln!("skipped (files stay writable for this user): {name}");
            continue;
        }
        let stdin = fs::read(stem.with_extension("in")).unwrap_or_default();
        let mut r = run_with_env(&work, &args, &stdin, env);
        if r.stdout.starts_with(b"{\"schema\":\"puy.test/1\"") {
            r.stdout = mask_report_times(&r.stdout, "\"duration_ms\":", "0");
        } else if args.first().is_some_and(|a| a == "test") {
            r.stdout = mask_durations(&r.stdout);
        }
        if let Some(list) = &readonly {
            make_readonly(&work, list, false);
        }
        let mut f = Vec::new();
        let out_path = stem.with_extension("out");
        let err_path = stem.with_extension("err");
        let code_path = stem.with_extension("code");
        compare(
            "stdout",
            &fs::read(&out_path).unwrap_or_default(),
            &r.stdout,
            Some(&out_path),
            &mut f,
        );
        compare(
            "stderr",
            &fs::read(&err_path).unwrap_or_default(),
            &r.stderr,
            Some(&err_path),
            &mut f,
        );
        let xml_path = stem.with_extension("xml");
        if let Ok(expected) = fs::read(&xml_path) {
            let target = args
                .windows(2)
                .rfind(|pair| pair[0] == "--junit")
                .expect("the JUnit case names the output file");
            match fs::read(work.join(&target[1])) {
                Ok(actual) => compare(
                    "JUnit report",
                    &expected,
                    &mask_report_times(&actual, " time=\"", "0.000"),
                    Some(&xml_path),
                    &mut f,
                ),
                Err(e) => f.push(format!("cannot read JUnit report: {e}\n")),
            }
        }
        let want_code = fs::read(&code_path).map(|c| parse_code(&c)).unwrap_or(0);
        if r.code != want_code {
            if update() {
                if r.code == 0 {
                    let _ = fs::remove_file(&code_path);
                } else {
                    fs::write(&code_path, format!("{}\n", r.code)).unwrap();
                }
            } else {
                f.push(format!("exit code: expected {want_code}, got {}\n", r.code));
            }
        }
        // Files after the command: each `<path>.fixed.pas` is compared with `<path>.pas`, each
        // `<path>.after` with `<path>`
        let mut fixed = Vec::new();
        fixed_expectations(&dir, Path::new(""), &mut fixed);
        for rel in fixed {
            let fixed_path = dir.join(&rel);
            let expected = fs::read(&fixed_path).unwrap();
            let target = expected_target(&rel);
            let actual = fs::read(work.join(&target)).unwrap_or_default();
            compare(
                &format!("file {target} after the command"),
                &expected,
                &actual,
                Some(&fixed_path),
                &mut f,
            );
        }
        if !f.is_empty() {
            failures.push(format!("[{name}]\n{}", f.join("")));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
