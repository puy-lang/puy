//! `TFileLock` (`docs/spec/stdlib/Puy.Paths/TFileLock.md`) between processes, on the file system of
//! the OS. The rest is in `tests/golden/host/file_lock.pas`.

#![cfg(not(target_os = "wasi"))]

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

/// What the first parameter says, on `app.lock`. `hold` and `share` print `held` and keep the lock
/// until the end of the standard input. `parent` keeps it until it is killed, and leaves the
/// standard input to its child.
const PROGRAM: &str = "program Locks;
uses System.SysUtils, Puy.Isolates, Puy.Paths, Puy.Process;

const
  Name = 'app.lock';

function TryIt: Boolean;
begin
  var Lock: TFileLock;
  Result := TFileLock.TryAcquire(Name, Lock);
end;

begin
  var Lock: TFileLock;
  var What := ParamStr(1);
  if What = 'try' then
    WriteLn(TryIt)
  else if What = 'try-shared' then
    WriteLn(TFileLock.TryAcquireShared(Name, Lock))
  else if What = 'wait' then
  begin
    WriteLn('waiting');
    Lock := TFileLock.Acquire(Name);
    WriteLn('got it');
  end
  else if What = 'idle' then
  begin
    WriteLn('idle');
    ReadLn;
    WriteLn('still here');
  end
  else if What = 'parent' then
  begin
    Lock := TFileLock.Acquire(Name);
    TCommand.CreateSelf.Arg('idle').Spawn;
    Sleep(180000);
  end
  else
  begin
    if What = 'share' then
      Lock := TFileLock.AcquireShared(Name)
    else
      Lock := TFileLock.Acquire(Name);
    WriteLn('held');
    ReadLn;
    var Other := TIsolate.Run<Boolean>(function: Boolean begin Result := TryIt end);
    WriteLn(TryIt, ' ', Other.Value);
  end;
end.
";

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the test directory");
    fs::write(dir.join("app.pas"), PROGRAM).expect("write the program");
    dir
}

/// The program running, killed when the test ends early.
struct Running {
    child: Child,
    lines: BufReader<ChildStdout>,
}

impl Running {
    fn start(dir: &Path, what: &str) -> Running {
        let mut child = Command::new(env!("CARGO_BIN_EXE_puy"))
            .args(["run", "app.pas", what])
            .current_dir(dir)
            .env("PUY_HOME", dir.join("puy-home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("run puy");
        let lines = BufReader::new(child.stdout.take().expect("piped"));
        Running { child, lines }
    }

    /// The next line it prints; empty at the end.
    fn line(&mut self) -> String {
        let mut line = String::new();
        self.lines.read_line(&mut line).expect("read a line");
        line.trim_end().to_string()
    }

    /// Lets it go on past its `ReadLn`.
    fn go_on(&mut self) {
        drop(self.child.stdin.take());
    }

    fn kill(&mut self) {
        // `wait` would close the standard input, which a child of the program may read
        let stdin = self.child.stdin.take();
        self.child.kill().expect("kill puy");
        self.child.wait().expect("wait for puy");
        self.child.stdin = stdin;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.go_on();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The one line the program prints.
fn answer(dir: &Path, what: &str) -> String {
    Running::start(dir, what).line()
}

// While one process has the lock, another is refused without waiting, and one that waits goes on
// once the first ends. The process that has the lock cannot take it a second time, nor can
// another isolate of it.
#[test]
fn another_process_is_refused_or_waits() {
    let dir = dir("file_lock_wait");
    let mut first = Running::start(&dir, "hold");
    assert_eq!(first.line(), "held");
    assert_eq!(answer(&dir, "try"), "FALSE");
    assert_eq!(answer(&dir, "try-shared"), "FALSE");
    let mut second = Running::start(&dir, "wait");
    assert_eq!(second.line(), "waiting");
    std::thread::sleep(Duration::from_millis(300));
    let ended = second.child.try_wait().expect("look at puy");
    assert!(ended.is_none(), "it did not wait");
    first.go_on();
    assert_eq!(first.line(), "FALSE FALSE");
    assert_eq!(second.line(), "got it");
}

// A process that is killed leaves the file behind, but not the lock.
#[test]
fn killing_the_process_releases_the_lock() {
    let dir = dir("file_lock_kill");
    let mut first = Running::start(&dir, "hold");
    assert_eq!(first.line(), "held");
    let mut second = Running::start(&dir, "wait");
    assert_eq!(second.line(), "waiting");
    first.kill();
    assert_eq!(second.line(), "got it");
    assert!(dir.join("app.lock").exists());
}

// A child that outlives the process which had the lock does not keep it.
#[test]
fn children_do_not_keep_the_lock() {
    let dir = dir("file_lock_child");
    let mut parent = Running::start(&dir, "parent");
    assert_eq!(parent.line(), "idle");
    assert_eq!(answer(&dir, "try"), "FALSE");
    parent.kill();
    let mut second = Running::start(&dir, "wait");
    assert_eq!(second.line(), "waiting");
    assert_eq!(second.line(), "got it");
    parent.go_on();
    assert_eq!(parent.line(), "still here");
}

// Processes share a lock, which keeps out one that wants it alone.
#[test]
fn processes_share_a_lock() {
    let dir = dir("file_lock_share");
    let mut first = Running::start(&dir, "share");
    assert_eq!(first.line(), "held");
    assert_eq!(answer(&dir, "try-shared"), "TRUE");
    assert_eq!(answer(&dir, "try"), "FALSE");
}

// Unix lets others read the file meanwhile; Windows refuses it, so the file is no place for data.
#[test]
fn reading_the_file_differs_between_systems() {
    let dir = dir("file_lock_read");
    let lock = dir.join("app.lock");
    fs::write(&lock, "abc").expect("write the lock file");
    let mut first = Running::start(&dir, "hold");
    assert_eq!(first.line(), "held");
    let read = fs::read(&lock);
    assert_eq!(read.is_ok(), cfg!(unix), "{read:?}");
    first.kill();
    // Windows releases the lock of a killed process some time after its end
    let deadline = Instant::now() + Duration::from_secs(60);
    while fs::read(&lock).is_err() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::read(&lock).expect("read the lock file"), b"abc");
}
