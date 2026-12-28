//! A deterministic child for the process golden cases.

use std::io::{self, Read, Write};
use std::time::Duration;

fn line(mut writer: impl Write, text: &str) -> io::Result<()> {
    writeln!(writer, "{text}")?;
    writer.flush()
}

/// Writes `count` bytes of `fill` with a newline every 64 bytes, so a parent that does not read
/// the stream fills the pipe.
fn spew(mut writer: impl Write, count: usize, fill: u8) -> io::Result<()> {
    let mut bytes = vec![fill; count];
    for (idx, byte) in bytes.iter_mut().enumerate() {
        if idx % 64 == 63 {
            *byte = b'\n';
        }
    }
    writer.write_all(&bytes)?;
    writer.flush()
}

/// Ignores SIGTERM (Ctrl+Break and the other console events on Windows) from here on, like a
/// child that hangs and does not stop when asked.
#[cfg(unix)]
fn ignore_term() {
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    // SIGTERM is 15 and SIG_IGN is 1 on Linux and macOS.
    // SAFETY: installs the ignore disposition, which runs no handler code in this process.
    unsafe { signal(15, 1) };
}

#[cfg(windows)]
fn ignore_term() {
    extern "system" fn handled(_event: u32) -> i32 {
        1
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }
    // SAFETY: registers a handler that only returns TRUE (the event is handled), for the whole
    // life of the process.
    unsafe { SetConsoleCtrlHandler(Some(handled), 1) };
}

#[cfg(not(any(unix, windows)))]
fn ignore_term() {}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    while let Some(step) = args.next() {
        match step.as_str() {
            "args" => {
                for arg in args {
                    line(io::stdout(), &format!("[{arg}]"))?;
                }
                break;
            }
            "late-write" => {
                // Sleeps, then opens the FIFO (Unix) or named pipe (Windows) at the path and
                // writes one line: a parent that killed this child must never receive it.
                let millis: u64 = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .expect("late-write takes milliseconds");
                let path = args.next().expect("late-write takes a path");
                std::thread::sleep(Duration::from_millis(millis));
                let pipe = std::fs::OpenOptions::new().write(true).open(path)?;
                line(pipe, "late")?;
            }
            "cwd" => line(io::stdout(), &std::env::current_dir()?.to_string_lossy())?,
            "ignore-term" => ignore_term(),
            "cat" => {
                let mut stdout = io::stdout().lock();
                let mut stdin = io::stdin().lock();
                let mut bytes = [0; 8192];
                loop {
                    let count = stdin.read(&mut bytes)?;
                    if count == 0 {
                        break;
                    }
                    stdout.write_all(&bytes[..count])?;
                    stdout.flush()?;
                }
            }
            _ => {
                let (name, value) = step.split_once('=').unwrap_or(("", ""));
                match name {
                    "out" => line(io::stdout(), value)?,
                    "err" => line(io::stderr(), value)?,
                    "env" => match std::env::var(value) {
                        Ok(var) => line(io::stdout(), &format!("{value}={var}"))?,
                        Err(_) => line(io::stdout(), &format!("{value} is not set"))?,
                    },
                    "spew" => {
                        let count: usize = value.parse().expect("spew takes a byte count");
                        spew(io::stderr().lock(), count, b'e')?;
                        spew(io::stdout().lock(), count, b'o')?;
                    }
                    "crlf" => {
                        let mut stdout = io::stdout().lock();
                        write!(stdout, "{value}\r\n")?;
                        stdout.flush()?;
                    }
                    "tail" => {
                        let mut stdout = io::stdout().lock();
                        write!(stdout, "{value}")?;
                        stdout.flush()?;
                    }
                    "long" => {
                        // `count` ASCII bytes and a two-byte character, so a reader that cuts
                        // the line after `count + 1` bytes splits the character.
                        let count: usize = value.parse().expect("long takes a byte count");
                        let mut stdout = io::stdout().lock();
                        stdout.write_all(&vec![b'x'; count])?;
                        stdout.write_all("é\n".as_bytes())?;
                        stdout.flush()?;
                    }
                    "crsplit" => {
                        // `count` bytes and a CR, then the LF in a later write: a reader sees
                        // the CR at the end of what it has before the line ends.
                        let count: usize = value.parse().expect("crsplit takes a byte count");
                        let mut stdout = io::stdout().lock();
                        stdout.write_all(&vec![b'x'; count])?;
                        stdout.write_all(b"\r")?;
                        stdout.flush()?;
                        std::thread::sleep(Duration::from_millis(100));
                        stdout.write_all(b"\n")?;
                        stdout.flush()?;
                    }
                    // "spawn_id" also writes the process ID of the descendant.
                    "spawn" | "spawn_id" => {
                        // The descendant deliberately outlives this step and owns the same stdio.
                        let started = std::env::current_exe().and_then(|program| {
                            std::process::Command::new(program).arg(value).spawn()
                        });
                        match started {
                            Ok(child) if name == "spawn_id" => {
                                line(io::stdout(), &child.id().to_string())?;
                            }
                            Ok(_) => {}
                            Err(_) => {
                                line(
                                    io::stderr(),
                                    &format!("puy-test-child: cannot spawn {value}"),
                                )?;
                                std::process::exit(101);
                            }
                        }
                    }
                    "sleep" | "ready_sleep" => {
                        if name == "ready_sleep" {
                            line(io::stdout(), "ready")?;
                        }
                        std::thread::sleep(Duration::from_millis(
                            value.parse().expect("sleep takes milliseconds"),
                        ));
                    }
                    "exit" => std::process::exit(value.parse().expect("exit takes a code")),
                    _ => {
                        line(
                            io::stderr(),
                            &format!("puy-test-child: unknown step {step}"),
                        )?;
                        std::process::exit(101);
                    }
                }
            }
        }
    }
    Ok(())
}
