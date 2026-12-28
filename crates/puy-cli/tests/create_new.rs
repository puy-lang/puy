//! Creating a file only if nothing is there yet (`docs/spec/stdlib/System.IOUtils/TFile.md`
//! chapter 3), on the file system of the OS: several processes at once, and symbolic links. The
//! rest is in `tests/golden/host/file_create_new.pas`.

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Waits for the file `go`, then tries to create each of the files `lock0`, `lock1`, … and writes
/// its name (the first parameter) in those it created. Prints how many those were. Gives up
/// waiting after a while, so that a failed test leaves no process behind.
const RACE: &str = "program Race;
uses System.SysUtils, System.Classes, System.IOUtils, System.Diagnostics;
begin
  var Me := ParamStr(1);
  TFile.WriteAllText('ready' + Me, '');
  var Waited := TStopwatch.StartNew;
  while not TFile.Exists('go') do
  begin
    if Waited.ElapsedMilliseconds > 180000 then
      Halt(1);
    Sleep(1);
  end;
  var Won := 0;
  for var I := 0 to 199 do
    try
      var S := TFile.Open('lock' + IntToStr(I), TFileMode.fmCreateNew);
      S.WriteBuffer(TEncoding.UTF8.GetBytes(Me), Length(Me));
      S.Close;
      Inc(Won);
    except
      on E: EInOutError do
        if E.ErrorKind <> TIOErrorKind.ekAlreadyExists then
          raise;
    end;
  WriteLn(Won);
end.
";

fn dir(name: &str, program: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the test directory");
    fs::write(dir.join("app.pas"), program).expect("write the program");
    dir
}

fn puy(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy"));
    command
        .args(["run", "app.pas"])
        .args(args)
        .current_dir(dir)
        .env("PUY_HOME", dir.join("puy-home"));
    command
}

// Of several processes that create the same file at the same time, exactly one succeeds, and
// what it wrote stays.
#[test]
fn one_process_creates_the_file() {
    let dir = dir("create_new_race", RACE);
    let names = ["a", "b", "c", "d"];
    let mut children: Vec<_> = names
        .iter()
        .map(|name| {
            puy(&dir, &[name])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("run puy")
        })
        .collect();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !names.iter().all(|n| dir.join(format!("ready{n}")).exists()) {
        let ended = children
            .iter_mut()
            .any(|c| c.try_wait().expect("look at puy").is_some());
        if ended || std::time::Instant::now() >= deadline {
            let mut errors = String::new();
            for mut child in children {
                let _ = child.kill();
                let out = child.wait_with_output().expect("wait for puy");
                errors += &String::from_utf8_lossy(&out.stderr);
            }
            panic!("the programs did not start: {errors}");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    fs::write(dir.join("go"), "").expect("let the programs go");
    let mut won = Vec::new();
    for child in children {
        let out = child.wait_with_output().expect("wait for puy");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        let count = String::from_utf8_lossy(&out.stdout).trim().to_string();
        won.push(count.parse::<usize>().expect("a count"));
    }
    let mut kept = vec![0; names.len()];
    for i in 0..200 {
        let text = fs::read_to_string(dir.join(format!("lock{i}"))).expect("read a lock file");
        let winner = names.iter().position(|n| *n == text);
        kept[winner.unwrap_or_else(|| panic!("lock{i}: {text:?}"))] += 1;
    }
    assert_eq!(won, kept);
}

// A name that ends in a separator is refused, but not as if a file were there: a program that
// waits for a lock file to go away would wait forever. How the OS refuses it differs (Linux: a
// directory, macOS: not found), so only the kind that must not be there is checked.
#[cfg(unix)]
#[test]
fn trailing_separator_is_not_already_exists() {
    let dir = dir(
        "create_new_separator",
        "program Separator;
uses System.SysUtils, System.Classes, System.IOUtils;
begin
  TDirectory.CreateDirectory('dir');
  for var Name in ['lock/', 'dir/'] do
    try
      TFile.Open(Name, TFileMode.fmCreateNew);
    except
      on E: EInOutError do
        WriteLn(Name, ' ', E.ErrorKind = TIOErrorKind.ekAlreadyExists);
      on E: EFCreateError do
        WriteLn(Name, ' ', E.ErrorKind = TIOErrorKind.ekAlreadyExists);
    end;
end.
",
    );
    let out = puy(&dir, &[]).output().expect("run puy");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "lock/ FALSE\ndir/ TRUE\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// A symbolic link counts as something there even if its target is missing: nothing is created
// through it. `fmOpenOrCreate` creates the target.
#[cfg(unix)]
#[test]
fn dangling_link_is_refused() {
    let dir = dir(
        "create_new_link",
        "program Link;
uses System.SysUtils, System.Classes, System.IOUtils;
begin
  try
    TFile.Open('link', TFileMode.fmCreateNew);
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind, ' ', TFile.Exists('target'));
  end;
  TFile.Open('link', TFileMode.fmOpenOrCreate).Close;
  WriteLn(TFile.Exists('target'));
end.
",
    );
    std::os::unix::fs::symlink("target", dir.join("link")).expect("create the link");
    let out = puy(&dir, &[]).output().expect("run puy");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ekAlreadyExists FALSE\nTRUE\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
