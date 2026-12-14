//! `puy-stub`: the outer executable of a compressed executable (`docs/spec/build.md` 7). The
//! bundle attached to it holds the runtime compressed with Zstandard and the program (`.puyc`);
//! the stub unpacks the runtime and starts it, and the runtime reads the program from the
//! stub's file (`PUY_PAYLOAD_FROM`).
//!
//! - Linux: unpacked into memory (`memfd_create`) at every start and run in this process
//!   (`fexecve`), or from the cache where the memory cannot be run.
//! - macOS: unpacked once into the cache and run in this process (`execve`).
//! - Windows: unpacked once into the cache and run as a child process, whose exit code becomes
//!   the stub's.
//!
//! Without a bundle attached, the stub answers `--describe` for `puy build`.

mod cache;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::borrow::Cow;
use std::process::ExitCode;

use puy_host::payload::bundle::{self, Header};

/// Why the stub cannot start the program.
#[derive(Debug)]
enum Failure {
    /// The bundle attached to the stub cannot be read or is broken (F0004).
    Broken(String),
    /// The runtime cannot be unpacked or started (F0008), with the notes to write after it.
    Start(String, Vec<String>),
}

impl Failure {
    /// The failure to start for `why`, without notes.
    fn start(why: impl Into<String>) -> Failure {
        Failure::Start(why.into(), Vec::new())
    }
}

/// The bundle attached to this executable: its header and the compressed runtime.
struct Attached {
    header: Header,
    packed: Cow<'static, [u8]>,
    /// The stub's own file, open for reading, on Linux (the runtime reads the program from it).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    file: Option<std::fs::File>,
}

fn main() -> ExitCode {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let attached = match attached() {
        Ok(Some(attached)) => attached,
        Ok(None) => return ExitCode::from(dispatch()),
        Err(why) => return fatal("F0004", &cannot_read(&exe, &why), &[]),
    };
    // The runtime is told the path of this executable (`PUY_PAYLOAD_FROM`); without it, it
    // could neither read the program nor report `GetExecutablePath`
    let failure = if exe.is_empty() {
        Failure::start("cannot find the path of this executable")
    } else {
        start(attached, &exe)
    };
    match failure {
        Failure::Broken(why) => fatal("F0004", &cannot_read(&exe, &why), &[]),
        Failure::Start(why, notes) => fatal(
            "F0008",
            &format!("cannot start the compressed executable `{exe}`: {why}"),
            &notes,
        ),
    }
}

fn cannot_read(exe: &str, why: &str) -> String {
    format!("cannot read the program attached to `{exe}`: {why}")
}

/// Writes the fatal error `code` (`docs/spec/diagnostics.md` 4.9) with its `notes`, as the
/// diagnostics without a location are written, and returns the exit code 101.
fn fatal(code: &str, message: &str, notes: &[String]) -> ExitCode {
    eprintln!("fatal[{code}]: {message}");
    for note in notes {
        eprintln!("  = note: {note}");
    }
    ExitCode::from(101)
}

/// The interface of the stub without a bundle attached: `--describe` writes the version and
/// target of the stub as one line of JSON (`docs/spec/build.md` 7.1), for `puy build`.
fn dispatch() -> u8 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--describe"] {
        println!(
            "{{\"schema\":\"puy.stub-description/1\",\"version\":\"{}\",\"target\":\"{}\"}}",
            env!("CARGO_PKG_VERSION"),
            puy_host::runtime_target()
        );
        return 0;
    }
    eprintln!("usage: puy-stub --describe");
    eprintln!("note: this is the stub `puy build --compress` makes executables from");
    2
}

/// The bundle attached to this executable (`Ok(None)` without one).
fn attached() -> Result<Option<Attached>, String> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        #[cfg(windows)]
        let image = puy_host::payload::pe::attached_in_this_image()?;
        #[cfg(target_os = "macos")]
        let image = puy_host::payload::macho::attached_in_this_image()?;
        let Some(image) = image else {
            return Ok(None);
        };
        let header = bundle::parse(image, image.len() as u64)?;
        let (at, len) = header.packed;
        let packed = &image[at as usize..(at + len) as usize];
        Ok(Some(Attached {
            header,
            packed: Cow::Borrowed(packed),
            file: None,
        }))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        use puy_host::payload;
        let host = |e: std::io::Error| puy_host::HostError::from_io(&e).fixed_text().to_string();
        // `/proc/self/exe` opens the running file even when its path has changed
        let mut file = std::fs::File::open("/proc/self/exe")
            .or_else(|_| std::env::current_exe().and_then(std::fs::File::open))
            .map_err(host)?;
        let Some((start, len)) = payload::locate_in_file(&mut file)? else {
            return Ok(None);
        };
        let head = payload::read_range(&mut file, start, len.min(bundle::HEADER_LEN as u64))?;
        if !bundle::is_bundle(&head) {
            return Err("it is not a compressed program".to_string());
        }
        let header = bundle::parse(&head, len)?;
        let (at, n) = header.packed;
        let packed = payload::read_range(&mut file, start + at, n)?;
        Ok(Some(Attached {
            header,
            packed: Cow::Owned(packed),
            file: Some(file),
        }))
    }
}

/// The runtime of `attached` unpacked and checked against the length and SHA-256 of its header.
fn unpack(attached: &Attached) -> Result<Vec<u8>, Failure> {
    let broken = || Failure::Broken("the compressed runtime is broken".to_string());
    let runtime = shiguredo_zstd::decoder::decode(&attached.packed).map_err(|_| broken())?;
    if runtime.len() as u64 != attached.header.runtime_len
        || sha256(&runtime) != attached.header.runtime_sha256
    {
        return Err(broken());
    }
    Ok(runtime)
}

/// The SHA-256 of `bytes`.
fn sha256(bytes: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 has 32 bytes")
}

/// Starts the runtime of `attached` with the arguments of this process; returns only when it
/// cannot (on Windows, the stub exits with the runtime's exit code).
fn start(attached: Attached, exe: &str) -> Failure {
    #[cfg(unix)]
    {
        unix::start(attached, exe)
    }
    #[cfg(windows)]
    {
        windows::start(attached, exe)
    }
}
