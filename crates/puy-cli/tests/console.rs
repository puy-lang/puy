//! The terminal of `Puy.Console` (`docs/spec/stdlib/Puy.Console/README.md` 5, 6) at a real one: a
//! pseudo-terminal on Unix, a pseudo-console on Windows. Without a terminal, see
//! `tests/golden/runtime/stdlib_console_no_terminal.pas`.

#![cfg(any(unix, windows))]

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[cfg(unix)]
#[path = "console/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "console/windows.rs"]
mod platform;

/// The longest a program may take to answer or to end.
const LIMIT: Duration = Duration::from_secs(60);
const COLUMNS: u16 = 100;
/// More than the programs write, so that a pseudo-console sends each line once, as written.
const ROWS: u16 = 60;

/// What is started at the terminal: the program with its parameters, then the end of it.
struct Session {
    dir: PathBuf,
    input: Box<dyn Write>,
    output: Receiver<Vec<u8>>,
    /// Everything the terminal was sent so far, and its text (a character may be cut between two
    /// reads)
    bytes: Vec<u8>,
    seen: String,
    terminal: platform::Terminal,
}

/// The version a [`Session`] hands its command over to.
const SWITCHED_VERSION: &str = "0.0.1";

/// Where the `puy` of [`SWITCHED_VERSION`] is for the session in `dir` (`docs/spec/build.md` 8.8).
fn installed_puy(dir: &Path) -> PathBuf {
    let cpu = match std::env::consts::ARCH {
        "x86_64" => "x64",
        _ => "arm64",
    };
    dir.join("puy-home/toolchains")
        .join(SWITCHED_VERSION)
        .join(format!("{}-{cpu}", std::env::consts::OS))
        .join(format!("puy{}", std::env::consts::EXE_SUFFIX))
}

/// The environment that names the version, when it is installed for the session in `dir`.
fn toolchain_of(dir: &Path) -> Option<(&'static str, &'static str)> {
    installed_puy(dir)
        .exists()
        .then_some(("PUY_TOOLCHAIN", SWITCHED_VERSION))
}

/// How a program left the terminal.
struct End {
    code: i64,
    /// The settings of the terminal before the program and after it
    before: String,
    after: String,
    seen: String,
}

impl Session {
    fn start(name: &str, program: &str, args: &[&str]) -> Session {
        Session::start_by(name, program, args, false)
    }

    /// With `switched`, the `puy` that is started hands the command over to one in the toolchains
    /// ([`toolchain_of`]).
    fn start_by(name: &str, program: &str, args: &[&str], switched: bool) -> Session {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create the test directory");
        fs::write(dir.join("app.pas"), program).expect("write the program");
        if switched {
            let puy = installed_puy(&dir);
            fs::create_dir_all(puy.parent().expect("a folder")).expect("create the toolchain");
            let this = env!("CARGO_BIN_EXE_puy");
            fs::copy(this, &puy).expect("install puy");
        }
        let (terminal, mut reader, input) = platform::Terminal::start(&dir, args);
        let (send, output) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = [0; 4096];
            // The end of the terminal is an error on some systems
            while let Ok(count @ 1..) = reader.read(&mut bytes) {
                if send.send(bytes[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        Session {
            dir,
            input,
            output,
            bytes: Vec::new(),
            seen: String::new(),
            terminal,
        }
    }

    fn receive(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes);
        self.seen = String::from_utf8_lossy(&self.bytes).into_owned();
    }

    /// Waits until the terminal was sent `text`, and returns what came after it so far.
    fn wait_for(&mut self, text: &str) -> &str {
        let deadline = Instant::now() + LIMIT;
        loop {
            if let Some(at) = self.seen.find(text) {
                return &self.seen[at + text.len()..];
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(bytes) => self.receive(&bytes),
                Err(error) => panic!("no {text:?} ({error}) in {:?}", self.seen),
            }
        }
    }

    fn send(&mut self, keys: &str) {
        self.input
            .write_all(keys.as_bytes())
            .and_then(|()| self.input.flush())
            .expect("type at the terminal");
    }

    fn end(mut self) -> End {
        let deadline = Instant::now() + LIMIT;
        while !self.dir.join("done").exists() {
            // A terminal nobody reads would block the program
            while let Ok(bytes) = self.output.try_recv() {
                self.receive(&bytes);
            }
            assert!(Instant::now() < deadline, "no end after {:?}", self.seen);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.terminal.close();
        while let Ok(bytes) = self.output.recv_timeout(Duration::from_millis(200)) {
            self.receive(&bytes);
        }
        let read = |name: &str| {
            fs::read_to_string(self.dir.join(name))
                .unwrap_or_else(|error| panic!("{name}: {error}, after {:?}", self.seen))
        };
        End {
            code: read("code").trim().parse().expect("an exit code"),
            before: platform::settings(&read("before")),
            after: platform::settings(&read("after")),
            seen: self.seen,
        }
    }
}

/// Writes the number of each byte it reads in raw mode, up to a `q`, then reads a line.
const KEYS: &str = "program Keys;
uses System.SysUtils, Puy.Console;
begin
  for var S in [TStandardStream.Input, TStandardStream.Output, TStandardStream.Error] do
    WriteLn('terminal: ', TConsole.IsTerminal(S));
  var Size := TConsole.Size;
  WriteLn('size: ', Size.Columns, 'x', Size.Rows);
  var Options: TRawModeOptions := [];
  if ParamCount > 0 then
    Options := [TRawModeOption.CtrlCAsByte];
  TConsole.WithRawMode(
    procedure
    begin
      WriteLn('ready');
      var B: TBytes;
      SetLength(B, 1);
      repeat
        TConsole.Input.ReadBuffer(B, 0, 1);
        WriteLn('byte ', B[0], '.');
      until B[0] = Ord('q');
    end,
    Options
  );
  WriteLn('line?');
  WriteLn('line: [', TConsole.ReadLine, ']');
end.
";

// In raw mode each byte comes without Enter and is not echoed, the special keys are bytes, and a
// character out of the BMP comes whole. After it, a line is read as before.
#[test]
fn raw_mode_gives_the_keys_as_typed() {
    let mut session = Session::start("console-keys", KEYS, &[]);
    session.wait_for("size: 100x60");
    session.wait_for("ready");
    for (keys, bytes) in [
        ("ZQZ", &[90, 81, 90][..]),
        ("\r", &[13]),
        ("\x1b[A", &[27, 91, 65]),
        // Ctrl+Z, Ctrl+D and Ctrl+S
        ("\x1a", &[26]),
        ("\x04", &[4]),
        ("\x13", &[19]),
        ("あ", &[227, 129, 130]),
        ("😀", &[240, 159, 152, 128]),
    ] {
        session.send(keys);
        for byte in bytes {
            session.wait_for(&format!("byte {byte}."));
        }
    }
    session.send("q");
    session.wait_for("line?");
    session.send("back\r");
    session.wait_for("line: [back]");
    let end = session.end();
    assert_eq!(end.code, 0);
    assert_eq!(
        end.seen.matches("terminal: TRUE").count(),
        3,
        "{}",
        end.seen
    );
    for echo in ["ZQZ", "あ", "😀"] {
        assert!(!end.seen.contains(echo), "{echo} in {}", end.seen);
    }
    assert_eq!(end.before, end.after);
}

// With `CtrlCAsByte`, Ctrl+C is a byte like the others.
#[test]
fn ctrl_c_can_be_a_byte() {
    let mut session = Session::start("console-ctrl-c-byte", KEYS, &["byte"]);
    session.wait_for("ready");
    session.send("\x03");
    session.wait_for("byte 3.");
    session.send("q");
    session.wait_for("line?");
    session.send("\r");
    assert_eq!(session.end().code, 0);
}

/// What `Puy.Console` says of standard streams that are not a terminal.
const NO_TERMINAL: &str = "program NoTerminal;
uses System.SysUtils, Puy.Console;
begin
  for var S in [TStandardStream.Input, TStandardStream.Output, TStandardStream.Error] do
    WriteLn(TConsole.IsTerminal(S));
  try
    WriteLn(TConsole.Size.Columns);
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
  try
    TConsole.WithRawMode(procedure begin WriteLn('called'); end);
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
end.
";

// A file, a pipe and the null device are not terminals to the OS either.
#[test]
fn redirected_streams_are_not_a_terminal() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("console-redirected");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the test directory");
    fs::write(dir.join("app.pas"), NO_TERMINAL).expect("write the program");
    let file = fs::File::open(dir.join("app.pas")).expect("open a file");
    for (name, input) in [
        ("file", Stdio::from(file)),
        ("pipe", Stdio::piped()),
        ("null", Stdio::null()),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_puy"))
            .args(["run", "app.pas"])
            .current_dir(&dir)
            .env("PUY_HOME", dir.join("puy-home"))
            .stdin(input)
            .output()
            .expect("run puy");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "FALSE\nFALSE\nFALSE\nnone of the standard streams is a terminal with a size\n\
             standard input is not a terminal\n",
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// Ends in raw mode (nested, so that one level left does not put the terminal back) the way its
/// parameter says.
const ENDS: &str = "program Ends;
uses System.SysUtils, Puy.Console, Puy.OS, Puy.Tasks;

procedure Run;
begin
  TConsole.WithRawMode(
    procedure
    begin
      TConsole.WithRawMode(
        procedure
        begin
          WriteLn('nested');
        end,
        [TRawModeOption.CtrlCAsByte]
      );
      // Only now: before, Ctrl+C would be a byte
      WriteLn('process ', GetProcessId, ' is ready');
      if ParamStr(1) = 'raise' then
        raise Exception.Create('ended');
      if ParamStr(1) = 'halt' then
        Halt(3);
      if ParamStr(1) = 'background' then
        TConsole.WithRawMode(procedure begin Sleep(600000); end);
      if ParamStr(1) = 'sleep' then
        Sleep(600000);
      if ParamStr(1) = 'stuck' then
        try
          Sleep(600000);
        finally
          while True do
            try
              Sleep(600000);
            except
            end;
        end;
      TConsole.ReadLine;
    end
  );
end;

begin
  if ParamStr(1) = 'stuck' then
  begin
    TTask.Detached(Run);
    Sleep(100);
  end
  else
    Run;
end.
";

/// Runs [`ENDS`] with `how`, does `act` once it is in raw mode (with its process ID), and checks
/// that the terminal is as before, and the exit code.
fn ends_restored(how: &str, name: &str, code: i64, act: impl FnOnce(&mut Session, u32)) {
    let session = Session::start(&format!("console-{name}"), ENDS, &[how]);
    session_ends_restored(session, name, code, act);
}

/// [`ends_restored`] for a program that was started.
fn session_ends_restored(
    mut session: Session,
    name: &str,
    code: i64,
    act: impl FnOnce(&mut Session, u32),
) {
    // The mark after the number: all of it came
    session.wait_for(" is ready");
    let id = session.wait_for("process ").split(' ').next();
    let id = id.and_then(|id| id.parse().ok()).expect("a process ID");
    act(&mut session, id);
    let end = session.end();
    assert_eq!(end.before, end.after, "{name}: {}", end.seen);
    assert_eq!(end.code, code, "{name}: {}", end.seen);
}

#[test]
fn an_exception_restores_the_terminal() {
    ends_restored("raise", "raise", 1, |_, _| {});
}

#[test]
fn halt_restores_the_terminal() {
    ends_restored("halt", "halt", 3, |_, _| {});
}

// A task that does not end within the grace period is dropped in raw mode with the isolate.
#[test]
fn an_abandoned_task_restores_the_terminal() {
    ends_restored("stuck", "stuck", 1, |_, _| {});
}

// Ctrl+C interrupts a program in raw mode, waiting for a timer or (past the grace period, since
// the read cannot be interrupted) for a key.
#[test]
fn ctrl_c_restores_the_terminal() {
    for how in ["sleep", "read"] {
        ends_restored(
            how,
            &format!("ctrl-c-{how}"),
            platform::CTRL_C_CODE,
            |s, _| {
                s.send("\x03");
            },
        );
    }
}

// Ctrl+C is for the `puy` of the chosen version, also where it is a child process: the one the user
// started waits for it to end the program, and has its exit code.
#[test]
fn ctrl_c_reaches_the_chosen_puy() {
    let session = Session::start_by("console-ctrl-c-switched", ENDS, &["sleep"], true);
    session_ends_restored(session, "switched", platform::CTRL_C_CODE, |s, _| {
        s.send("\x03");
    });
}

#[cfg(unix)]
#[test]
fn sigterm_restores_the_terminal() {
    for how in ["sleep", "read"] {
        ends_restored(how, &format!("sigterm-{how}"), 128 + 15, |_, id| {
            // SAFETY: sends a signal to the program this test started.
            assert_eq!(unsafe { libc::kill(id as i32, libc::SIGTERM) }, 0);
        });
    }
}

// In the background the terminal is another job's: a program that ends there does not touch it,
// which would stop it instead (SIGTTOU), leaving nested raw modes included.
#[cfg(unix)]
#[test]
fn a_program_in_the_background_ends() {
    let mut session = Session::start("console-background", ENDS, &["background"]);
    session.wait_for(" is ready");
    fs::write(session.dir.join("move"), "").expect("move the program to the background");
    assert_eq!(session.end().code, 128 + 15);
}

/// Leaves raw mode in the background, then enters it again, which stops it until it is in
/// the foreground.
#[cfg(unix)]
const BACK: &str = "program Back;
uses System.SysUtils, System.IOUtils, Puy.Console, Puy.OS;
begin
  TConsole.WithRawMode(
    procedure
    begin
      WriteLn('process ', GetProcessId, ' is ready');
      while not TFile.Exists('background') do
        Sleep(5);
    end
  );
  TFile.WriteAllText('left', '');
  TConsole.WithRawMode(procedure begin end);
end.
";

// What the terminal was set to before is not forgotten when raw mode is left in the background,
// where it cannot be put back: it is after the next raw mode in the foreground.
#[cfg(unix)]
#[test]
fn raw_mode_after_the_background_restores_the_terminal() {
    let mut session = Session::start("console-back", BACK, &["back"]);
    session.wait_for(" is ready");
    fs::write(session.dir.join("move"), "").expect("move the program to the background");
    let end = session.end();
    assert_eq!(end.before, end.after, "{}", end.seen);
    assert_eq!(end.code, 0, "{}", end.seen);
}

#[cfg(unix)]
const REPLACED: &str = "program Replaced;
uses System.SysUtils, System.IOUtils, Puy.Console, Puy.Process;
begin
  TFile.WriteAllText('broken', '#!/nowhere/sh'#10);
  TCommand.Create('/bin/chmod').Args(['755', 'broken']).Output;
  TConsole.WithRawMode(
    procedure
    begin
      try
        TCommand.Create('./broken').Exec;
      except
        on EInOutError do
          TCommand.Create('stty').Arg('-a').Status;
      end;
      TCommand.Create('/bin/sh').Args(['-c', 'exit 5']).Exec;
    end
  );
end.
";

// The program that replaces this one gets the terminal as it was before the raw mode, which stays
// when there is no such program.
#[cfg(unix)]
#[test]
fn exec_restores_the_terminal() {
    let end = Session::start("console-exec", REPLACED, &["exec"]).end();
    assert!(end.seen.contains("-icanon"), "{}", end.seen);
    assert_eq!(end.before, end.after, "{}", end.seen);
    assert_eq!(end.code, 5, "{}", end.seen);
}
