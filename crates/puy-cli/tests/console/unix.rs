use super::*;

use std::ffi::OsString;
use std::fs::File;
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::Child;

/// The exit code a shell shows for a program SIGINT ended.
pub const CTRL_C_CODE: i64 = 128 + 2;

/// Runs the program between two looks at the settings of the terminal. The shell takes the
/// SIGINT of Ctrl+C, which reaches it too, and goes on.
const SCRIPT: &str = "trap : INT
stty -a > before
\"$@\"
echo $? > code
stty -a > after
: > done";

/// The settings to compare, as `stty -a` wrote them. macOS sets `pendin` when line editing comes
/// back, until the next read of a line: it tells of the input, not of a setting.
pub fn settings(written: &str) -> String {
    let words = written.split_whitespace();
    let words: Vec<&str> = words
        .filter(|word| !matches!(word.trim_matches(['-', ';']), "pendin"))
        .collect();
    words.join(" ")
}

/// The parameter of the program, for [`job_helper`].
const HELPER_ARG: &str = "PUY_TEST_CONSOLE_ARG";

/// The command that runs the program with `args`.
fn program(args: &[&str]) -> Vec<OsString> {
    let puy = env!("CARGO_BIN_EXE_puy");
    [puy, "run", "--color", "never", "app.pas"]
        .iter()
        .chain(args)
        .map(OsString::from)
        .collect()
}

/// Waits until the test or the program makes the file `name`.
fn wait_for_file(name: &str) {
    let deadline = Instant::now() + LIMIT;
    while !Path::new(name).exists() {
        assert!(Instant::now() < deadline, "no file {name}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

// Not a test by itself: at the pseudo-terminal, runs the program as a job, as a shell with job
// control does (the shells differ in it, and set the terminal themselves). Once the test makes
// `move`, the job is in the background: `background` is sent SIGTERM there, and `back` comes back
// to the foreground after it made `left`.
#[test]
fn job_helper() {
    let Ok(arg) = std::env::var(HELPER_ARG) else {
        return;
    };
    let command = program(&[&arg]);
    let mut job = Command::new(&command[0])
        .args(&command[1..])
        .process_group(0)
        .spawn()
        .expect("start puy");
    let id = job.id() as i32;
    // SAFETY: plain calls on this terminal and the program started here. Ignored only after the
    // start, SIGTTOU does not stop this process when it takes the terminal back, and the program
    // does not inherit that.
    let foreground = |group: i32| unsafe {
        libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        assert_eq!(libc::tcsetpgrp(0, group), 0);
        if group == id {
            // It may have been stopped for using the terminal from the background
            libc::kill(id, libc::SIGCONT);
        }
    };
    foreground(id);
    wait_for_file("move");
    // SAFETY: a plain call.
    foreground(unsafe { libc::getpgrp() });
    if arg == "back" {
        fs::write("background", "").expect("tell the program");
        wait_for_file("left");
        foreground(id);
    } else {
        // SAFETY: sends a signal to the program started here.
        assert_eq!(unsafe { libc::kill(id, libc::SIGTERM) }, 0);
    }
    let status = job.wait().expect("wait for puy");
    // SAFETY: a plain call.
    foreground(unsafe { libc::getpgrp() });
    let code = status
        .signal()
        .map_or(status.code(), |signal| Some(128 + signal));
    std::process::exit(code.expect("an exit code"));
}

/// A pseudo-terminal, and the shell that has it as its controlling terminal.
pub struct Terminal {
    shell: Child,
}

impl Terminal {
    pub fn start(dir: &Path, args: &[&str]) -> (Terminal, Box<dyn Read + Send>, Box<dyn Write>) {
        let mut size = libc::winsize {
            ws_row: ROWS,
            ws_col: COLUMNS,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let (mut master, mut slave) = (-1, -1);
        // SAFETY: the call opens both ends, which are owned from here on.
        let (master, slave) = unsafe {
            let result = libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut size,
            );
            assert_eq!(result, 0, "{}", std::io::Error::last_os_error());
            // The other programs the tests start at the same time do not keep it open
            libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(slave, libc::F_SETFD, libc::FD_CLOEXEC);
            (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
        };
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", SCRIPT, "sh"])
            .args(match args {
                // The program is a job of `job_helper`
                ["background" | "back"] => vec![
                    std::env::current_exe().expect("the test program").into(),
                    "platform::job_helper".into(),
                    "--exact".into(),
                    "--nocapture".into(),
                ],
                _ => program(args),
            })
            .env(HELPER_ARG, args.first().unwrap_or(&""))
            .current_dir(dir)
            .env("PUY_HOME", dir.join("puy-home"))
            .env("PUY_SHUTDOWN_GRACE", "300")
            .envs(crate::toolchain_of(dir))
            .stdin(slave.try_clone().expect("the terminal"))
            .stdout(slave.try_clone().expect("the terminal"))
            .stderr(slave);
        // SAFETY: both calls are async-signal-safe.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let shell = command.spawn().expect("start the shell");
        // This process holds no end of the program's side
        drop(command);
        let master = File::from(master);
        let input = master.try_clone().expect("the terminal");
        (Terminal { shell }, Box::new(master), Box::new(input))
    }

    pub fn close(&mut self) {
        let _ = self.shell.wait();
    }
}

impl Drop for Terminal {
    /// After a failure, the program is stopped with the shell: its group is the terminal's.
    fn drop(&mut self) {
        if self.shell.try_wait().ok().flatten().is_none() {
            // SAFETY: the shell leads a session and a group of its own.
            unsafe { libc::kill(-(self.shell.id() as i32), libc::SIGKILL) };
            let _ = self.shell.wait();
        }
    }
}
