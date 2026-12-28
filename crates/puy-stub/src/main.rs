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
//! The program can also use prebuilt extensions (`docs/spec/build.md` 6.11): then the parts
//! attached in place of the bundle hold the runtime, for musl also the dynamic loader that starts
//! it, compressed or not, and the libraries, which the runtime loads.
//!
//! Without a bundle attached, the stub answers `--describe` for `puy build`.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::borrow::Cow;
use std::process::ExitCode;

use puy_host::payload::{bundle, parts};
use puy_unpack::{Content, cache};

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

/// What is attached to this executable: the runtime, and what starts it.
struct Attached {
    runtime: Piece,
    /// The dynamic loader the runtime is started with (musl), else the system starts it
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    loader: Option<Piece>,
    /// The stub's own file, open for reading, on Linux (the runtime reads the program from it).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    file: Option<std::fs::File>,
}

/// A file to unpack.
struct Piece {
    content: Content,
    stored: Stored,
}

/// How a piece is stored.
enum Stored {
    /// Compressed with Zstandard
    Packed(Cow<'static, [u8]>),
    /// As it is, at this offset of the stub's own file (Linux)
    Plain(u64),
}

impl Attached {
    fn is_compressed(&self) -> bool {
        matches!(self.runtime.stored, Stored::Packed(_))
    }

    /// The bytes of `piece`: a compressed one is checked against its length and SHA-256.
    fn unpack(&self, piece: &Piece) -> Result<Vec<u8>, Failure> {
        match &piece.stored {
            Stored::Packed(packed) => piece
                .content
                .unpack(packed)
                .ok_or_else(|| Failure::Broken("the compressed runtime is broken".to_string())),
            Stored::Plain(at) => {
                let mut file = self.file.as_ref().expect("the stub's file on Linux");
                puy_host::payload::read_range(&mut file, *at, piece.content.len)
                    .map_err(Failure::Broken)
            }
        }
    }

    /// The file of `piece` in the cache.
    fn cached(&self, piece: &Piece) -> Result<std::path::PathBuf, Failure> {
        let no_folder = |why| Failure::Start(why, vec![self.remedy("a writable folder")]);
        let dir = cache::dir("the runtime").map_err(no_folder)?;
        let suffix = std::env::consts::EXE_SUFFIX;
        cache::file(&dir, &piece.content, suffix, || self.unpack(piece)).map_err(|e| match e {
            cache::Failure::Content(f) => f,
            cache::Failure::Write(why) => no_folder(why),
        })
    }

    /// The failure to start the runtime in the cache (a folder mounted `noexec`, say).
    fn cannot_run(&self, path: &std::path::Path, e: &std::io::Error) -> Failure {
        let why = format!(
            "cannot run `{}`: {}",
            path.display(),
            puy_host::HostError::from_io(e).fixed_text()
        );
        Failure::Start(why, vec![self.remedy("a folder where programs can run")])
    }

    /// The note that tells to point the folder of the cache at `folder`, or, where that helps, to
    /// build without compressing (`docs/spec/build.md` 7.3).
    fn remedy(&self, folder: &str) -> String {
        let mut note = format!("set `{}` to {folder}", cache::FOLDER_VAR);
        if self.loader.is_none() {
            note.push_str(", or build the executable without `--compress`");
        }
        note
    }
}

fn main() -> ExitCode {
    puy_unpack::executable::claim();
    let exe = puy_unpack::executable::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let attached = match attached() {
        Ok(Some(attached)) => attached,
        Ok(None) => return ExitCode::from(dispatch()),
        Err(why) => return fatal("F0004", &cannot_read(&exe, &why), &[]),
    };
    // The runtime is told the path of this executable (`PUY_PAYLOAD_FROM`); without it, it
    // could neither read the program nor report `GetExecutablePath`
    let what = if attached.is_compressed() {
        "compressed executable"
    } else {
        "executable"
    };
    let failure = if exe.is_empty() {
        Failure::start("cannot find the path of this executable")
    } else {
        start(attached, &exe)
    };
    match failure {
        Failure::Broken(why) => fatal("F0004", &cannot_read(&exe, &why), &[]),
        Failure::Start(why, notes) => fatal(
            "F0008",
            &format!("cannot start the {what} `{exe}`: {why}"),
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
        let libc = puy_host::runtime_libc()
            .map(|libc| format!(",\"libc\":\"{libc}\""))
            .unwrap_or_default();
        println!(
            "{{\"schema\":\"puy.stub-description/1\",\"version\":\"{}\",\"target\":\"{}\"{libc}}}",
            env!("CARGO_PKG_VERSION"),
            puy_host::runtime_target()
        );
        return 0;
    }
    eprintln!("usage: puy-stub --describe");
    eprintln!("note: this is the stub `puy build --compress` makes executables from");
    2
}

/// The bundle or the parts attached to this executable (`Ok(None)` without them).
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
        let len = image.len() as u64;
        let packed = |at: u64, n: u64| Cow::Borrowed(&image[at as usize..(at + n) as usize]);
        if parts::is_parts(image) {
            let found = parts::read(&mut std::io::Cursor::new(image), 0, len)?;
            let attached = of_parts(&found, 0, |at, n| Ok(packed(at, n)))?;
            // Only what is compressed needs the stub here
            if !attached.is_compressed() {
                return Err("it is not a compressed program".to_string());
            }
            return Ok(Some(attached));
        }
        let header = bundle::parse(image, len)?;
        let (at, n) = header.packed;
        Ok(Some(of_bundle(&header, packed(at, n))))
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
        let mut attached = if parts::is_parts(&head) {
            let found = parts::read(&mut file, start, len)?;
            of_parts(&found, start, |at, n| {
                payload::read_range(&mut file, at, n).map(Cow::Owned)
            })?
        } else if bundle::is_bundle(&head) {
            let header = bundle::parse(&head, len)?;
            let (at, n) = header.packed;
            let packed = payload::read_range(&mut file, start + at, n)?;
            of_bundle(&header, Cow::Owned(packed))
        } else {
            return Err("it is not a compressed program".to_string());
        };
        attached.file = Some(file);
        Ok(Some(attached))
    }
}

/// The runtime of a bundle with `header`, compressed as `packed`.
fn of_bundle(header: &bundle::Header, packed: Cow<'static, [u8]>) -> Attached {
    Attached {
        runtime: Piece {
            content: Content {
                len: header.runtime_len,
                sha256: header.runtime_sha256,
            },
            stored: Stored::Packed(packed),
        },
        loader: None,
        file: None,
    }
}

/// The runtime and its loader among the parts `found`, which start at `start`; `read` gives the
/// bytes at an offset with a length.
fn of_parts(
    found: &[parts::Part],
    start: u64,
    mut read: impl FnMut(u64, u64) -> Result<Cow<'static, [u8]>, String>,
) -> Result<Attached, String> {
    let mut piece = |kind| {
        let Some(p) = found.iter().find(|p| p.kind == kind) else {
            return Ok(None);
        };
        let at = start + p.stored.0;
        Ok::<_, String>(Some(Piece {
            content: Content {
                len: p.len,
                sha256: p.sha256,
            },
            stored: if p.packed {
                Stored::Packed(read(at, p.stored.1)?)
            } else {
                Stored::Plain(at)
            },
        }))
    };
    Ok(Attached {
        runtime: piece(parts::Kind::Runtime)?.ok_or("it has no runtime")?,
        loader: piece(parts::Kind::Loader)?,
        file: None,
    })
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
