//! `--profile`, `--profile-out` and `--profile-waits-out` (`docs/spec/profile.md`). The times differ
//! from run to run, so the calls and the forms are compared; which function a time goes to, and
//! what is a wait, is tested in `crates/puy-core/src/vm/probe.rs`.

#![cfg(not(target_os = "wasi"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// `Work` keeps the VM busy for some milliseconds each time, or much longer with `long`.
const PROGRAM: &str = "program App;
uses System.SysUtils, System.Diagnostics;
procedure Work;
begin
  var Limit := 20;
  if ParamStr(1) = 'long' then Limit := 300;
  var Watch := TStopwatch.StartNew;
  while Watch.ElapsedMilliseconds < Limit do begin end;
end;
begin
  Work;
  Work;
  if ParamStr(1) = 'halt' then Halt(3);
  if ParamStr(1) = 'raise' then raise Exception.Create('boom');
end.
";

const TESTS: &str = "unit Work_test;
interface
uses Puy.Testing;
[Test]
procedure First;
[Test]
procedure Second;
[Benchmark]
procedure Bench(B: TBenchmark);
implementation
var N: Integer;
procedure Shared;
begin
  Inc(N);
end;
procedure First;
begin
  Shared;
end;
procedure Second;
begin
  Shared;
  Shared;
end;
procedure Bench(B: TBenchmark);
begin
  for var I := 1 to B.N do begin end;
  Shared;
end;
end.
";

/// A directory of its own for the test `name`, with the program and the tests.
fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the test directory");
    std::fs::write(dir.join("app.pas"), PROGRAM).expect("write the program");
    std::fs::write(dir.join("Work_test.pas"), TESTS).expect("write the tests");
    dir
}

fn puy(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy"));
    command
        .args(args)
        .current_dir(dir)
        .env("PUY_HOME", dir.join("puy-home"))
        .env_remove("PUY_PROFILE")
        .env_remove("PUY_PROFILE_OUT")
        .env_remove("PUY_PROFILE_WAITS_OUT");
    command.envs(env.iter().copied());
    command.output().expect("run puy")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// The report at the end of `stderr`, and what comes before it.
fn report(stderr: &[u8]) -> (String, String) {
    let text = text(stderr);
    let at = text.find("profile: ").expect("a report");
    (text[at..].to_string(), text[..at].to_string())
}

/// The calls of the function `name` in a text report.
fn calls(report: &str, name: &str) -> Option<String> {
    let row = report
        .lines()
        .find(|l| l.split_whitespace().last() == Some(name))?;
    row.split_whitespace().rev().nth(1).map(str::to_string)
}

// However the program ends, the report is the last thing on standard error, and the exit code is
// the program's.
#[test]
fn report_comes_last_and_keeps_the_exit_code() {
    let dir = dir("profile-end");
    for (arg, code, before) in [
        ("", 0, ""),
        ("halt", 3, ""),
        (
            "raise",
            1,
            "error: uncaught exception Exception: boom\n  at App.<main> (app.pas:14)\n",
        ),
    ] {
        let out = puy(&dir, &["run", "--profile", "app.pas", arg], &[]);
        assert_eq!(out.status.code(), Some(code), "{arg}");
        let (report, rest) = report(&out.stderr);
        assert_eq!(rest, before, "{arg}");
        assert_eq!(calls(&report, "App.Work").as_deref(), Some("2"), "{report}");
    }
}

// A program that a signal ends is reported too, and its process still ends by the signal.
#[cfg(unix)]
#[test]
fn report_after_a_signal() {
    use std::io::Read;
    use std::os::unix::process::ExitStatusExt;
    let dir = dir("profile-signal");
    let program = "uses System.SysUtils;\nWriteLn('ready');\nSleep(60000);\n";
    std::fs::write(dir.join("wait.pas"), program).expect("write the program");
    let mut child = Command::new(env!("CARGO_BIN_EXE_puy"))
        .args(["run", "--profile", "--stdout-buffering", "line", "wait.pas"])
        .current_dir(&dir)
        .env("PUY_HOME", dir.join("puy-home"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run puy");
    let mut ready = [0; 6];
    let stdout = child.stdout.as_mut().expect("piped");
    stdout.read_exact(&mut ready).expect("the program runs");
    let kill = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status();
    assert!(kill.expect("run kill").success());
    let out = child.wait_with_output().expect("wait for puy");
    assert_eq!(out.status.signal(), Some(15));
    let (report, _) = report(&out.stderr);
    let slept = calls(&report, "System.SysUtils.Sleep");
    assert_eq!(slept.as_deref(), Some("1"), "{report}");
}

// The file has a line for each call path, and replaces what the file had; a run that does not get
// to the program leaves the file as it was.
#[test]
fn call_paths_go_to_the_file() {
    let dir = dir("profile-out");
    let file = dir.join("paths.txt");
    std::fs::write(&file, "old".repeat(1000)).expect("write the file");
    std::fs::write(dir.join("bad.pas"), "Undefined;").expect("write the program");
    let args = |program| {
        [
            "run",
            "--profile",
            "--profile-out=paths.txt",
            program,
            "long",
        ]
    };
    let out = puy(&dir, &args("bad.pas"), &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!text(&out.stderr).contains("profile: "));
    assert_eq!(std::fs::read(&file).expect("the file").len(), 3000);
    let out = puy(&dir, &args("app.pas"), &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let paths = std::fs::read_to_string(&file).expect("the file");
    let mut in_work = 0;
    for line in paths.lines() {
        let (path, ms) = line.rsplit_once(' ').expect("a path and a time");
        let ms: u64 = ms.parse().expect("milliseconds");
        if path.starts_with("App.<main>;App.Work") {
            in_work += ms;
        }
    }
    // How much of the calls is seen depends on the machine: when its processors are all busy, the
    // thread that moves the clock may wait for tens of milliseconds, so they last much longer
    assert!(in_work > 0, "{paths}");
}

// The waits have a table of their own after the functions, with the places in the program, and a
// file of their own; they are not in the time running nor in the file of the calls.
#[test]
fn waits_are_apart() {
    let dir = dir("profile-waits");
    let program = "program Waits;
uses System.SysUtils, Puy.Tasks;
procedure Pause;
begin
  Sleep(300);
end;
begin
  var A := TTask.Future(Pause);
  var B := TTask.Future(Pause);
  A.Wait;
  B.Wait;
end.
";
    std::fs::write(dir.join("waits.pas"), program).expect("write the program");
    let args = [
        "run",
        "--profile",
        "--profile-out",
        "paths.txt",
        "--profile-waits-out=waits.txt",
        "waits.pas",
    ];
    let out = puy(&dir, &args, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let (report, _) = report(&out.stderr);
    let (functions, waits) = report.split_once("\nwaits: ").expect("the waits");
    let running = functions.strip_prefix("profile: ").and_then(first_number);
    // The two tasks wait together, and the program for them: 900 ms, less what the clock of the
    // profile is behind on a busy machine
    let waiting = first_number(waits).expect("milliseconds");
    assert!(waiting > 450, "{report}");
    assert!(running.expect("milliseconds") < waiting, "{report}");
    let row = waits
        .lines()
        .find(|l| l.ends_with("  Waits.Pause (waits.pas:5)"))
        .expect("the place");
    assert_eq!(row.split_whitespace().nth(2), Some("2"), "{report}");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("the file");
    let slept = ";Waits.Pause;System.SysUtils.Sleep ";
    let waited: u64 = read("waits.txt")
        .lines()
        .filter(|l| l.contains(slept))
        .filter_map(|l| l.rsplit_once(' ')?.1.parse::<u64>().ok())
        .sum();
    assert!(waited > 300, "{}", read("waits.txt"));
    let paths = read("paths.txt");
    let ran: u64 = paths
        .lines()
        .filter_map(|l| l.rsplit_once(' ')?.1.parse::<u64>().ok())
        .sum();
    assert_eq!(Some(ran), running, "{paths}");
}

/// The number `text` starts with.
fn first_number(text: &str) -> Option<u64> {
    text.split_whitespace().next()?.parse().ok()
}

// A report that cannot be written does not change the exit code, in either form.
#[cfg(target_os = "linux")]
#[test]
fn unwritable_report_keeps_the_exit_code() {
    let dir = dir("profile-full");
    for format in ["text", "json"] {
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .expect("open the device");
        let status = Command::new(env!("CARGO_BIN_EXE_puy"))
            .args(["run", "--format", format, "--profile", "app.pas", "halt"])
            .current_dir(&dir)
            .env("PUY_HOME", dir.join("puy-home"))
            .stderr(full)
            .status()
            .expect("run puy");
        assert_eq!(status.code(), Some(3), "{format}");
    }
}

// Neither the compile warning nor the uncaught exception should change the exit
// code when stderr rejects the report.
#[cfg(target_os = "linux")]
#[test]
fn unwritable_stderr_keeps_the_exception_exit_code() {
    for (name, warning) in [
        ("exception-full", ""),
        ("warning-full", "{$MESSAGE WARN 'before raise'}"),
    ] {
        let dir = dir(name);
        std::fs::write(dir.join("app.pas"), format!("{warning}\n{PROGRAM}"))
            .expect("write the program");
        for format in ["text", "json"] {
            let full = std::fs::File::options()
                .write(true)
                .open("/dev/full")
                .expect("open the device");
            let status = Command::new(env!("CARGO_BIN_EXE_puy"))
                .args(["run", "--format", format, "app.pas", "raise"])
                .current_dir(&dir)
                .env("PUY_HOME", dir.join("puy-home"))
                .stderr(full)
                .status()
                .expect("run puy");
            assert_eq!(status.code(), Some(1), "{name} {format}");
        }
    }
}

// With `--format json`, the report is one line of JSON.
#[test]
fn json_report_is_one_line() {
    let dir = dir("profile-json");
    let args = ["run", "--format", "json", "--profile", "app.pas"];
    let out = puy(&dir, &args, &[]);
    let line = text(&out.stderr);
    assert_eq!(line.lines().count(), 1, "{line}");
    assert!(line.starts_with("{\"schema\":\"puy.profile/1\",\"running_ms\":"));
    let work = line
        .split("{\"function\":")
        .find(|f| f.starts_with("\"App.Work\""))
        .expect("the function");
    assert!(work.contains("\"calls\":2}"), "{line}");
}

// `puy run` reads the environment variables; `puy test` does not.
#[test]
fn environment_is_for_programs() {
    let dir = dir("profile-env");
    let env = [
        ("PUY_PROFILE", "1"),
        ("PUY_PROFILE_OUT", "paths.txt"),
        ("PUY_PROFILE_WAITS_OUT", "waits.txt"),
    ];
    let out = puy(&dir, &["run", "app.pas"], &env);
    let (report, _) = report(&out.stderr);
    assert_eq!(calls(&report, "App.Work").as_deref(), Some("2"));
    assert!(dir.join("paths.txt").exists());
    assert!(dir.join("waits.txt").exists());
    let out = puy(&dir, &["test", "Work_test.pas"], &env);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");
}

// The tests of a run are added together, each in its own isolate, after the results on standard
// output.
#[test]
fn tests_add_up() {
    let dir = dir("profile-test");
    let out = puy(&dir, &["test", "--profile", "Work_test.pas"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let (report, rest) = report(&out.stderr);
    assert_eq!(rest, "");
    for (name, n) in [("First", "1"), ("Second", "1"), ("Shared", "3")] {
        let found = calls(&report, &format!("Work_test.{name}"));
        assert_eq!(found.as_deref(), Some(n), "{name}: {report}");
    }
}

// A benchmark is called once for each measurement, those that look for `N` among them.
#[test]
fn benchmarks_are_measured_whole() {
    let dir = dir("profile-bench");
    let args = [
        "bench",
        "--profile",
        "--bench-time=0.001",
        "--count=3",
        "Work_test.pas",
    ];
    let args: Vec<&str> = args.iter().flat_map(|a| a.split('=')).collect();
    let out = puy(&dir, &args, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let (report, _) = report(&out.stderr);
    let of = |name| calls(&report, name).and_then(|n| n.parse::<u64>().ok());
    let bench = of("Work_test.Bench").expect("the benchmark");
    assert!(bench > 3, "{report}");
    assert_eq!(of("Work_test.Shared"), Some(bench), "{report}");
}
