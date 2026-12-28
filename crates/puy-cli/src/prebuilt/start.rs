//! Running a program that uses prebuilt extensions with `puy run`, `puy test` and `puy bench`
//! (`docs/spec/build.md` 6.11). A `puy` that is linked for the libraries loads them itself.
//! Another one (the released one is linked statically) hands the command over to the `puy` of the
//! runtime that loads them, in the toolchains of `PUY_HOME`: everything the command does is done
//! there, in the same way. On Windows and macOS every `puy` loads them.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};

use super::link::{Linked, Linking};
use crate::args::Options;
use crate::toolchain::{self, Ensured};

/// The internal environment variable that names the `puy` that handed the command over.
const HANDED_OVER_BY: &str = "PUY_HANDED_OVER_BY";

/// The internal environment variable of the tests that are left for the `puy` the command is
/// handed over to, at the root of a workspace ([`Progress::member`]): `<member>:<exit code>`.
const TESTS_LEFT: &str = "PUY_HANDED_OVER_TESTS";

/// The `puy` that handed the command over to this one, and the tests it left.
static HANDED_OVER: OnceLock<(PathBuf, Option<(usize, u8)>)> = OnceLock::new();

/// What of a command was done before it is handed over.
#[derive(Debug, Default, Clone, Copy)]
pub struct Progress<'a> {
    /// What was read of the standard input, for the other `puy` to read
    pub stdin: Option<&'a [u8]>,
    /// The member of the workspace whose tests are next (`puy test` at the root), and the exit
    /// code of those before it: they are not run again
    pub member: Option<(usize, u8)>,
}

/// Takes over the command another `puy` handed over: that one is the running executable for the
/// program (`GetExecutablePath`, `TRuntime.SelfCommand`) and for the commands this one starts.
/// The variable is removed, so that the program and its children do not see it.
pub fn take_over() {
    let Some(by) = std::env::var_os(HANDED_OVER_BY) else {
        return;
    };
    // SAFETY: called at the start of `main`, before the process has another thread.
    let left = unsafe {
        std::env::remove_var(HANDED_OVER_BY);
        let left = std::env::var(TESTS_LEFT).ok();
        std::env::remove_var(TESTS_LEFT);
        left
    };
    let left = left.and_then(|l| {
        let (member, code) = l.split_once(':')?;
        Some((member.parse().ok()?, code.parse().ok()?))
    });
    let by = PathBuf::from(by);
    let _ = HANDED_OVER.set((by.clone(), left));
    crate::runtime::set_outer_executable(by);
}

/// Whether another `puy` handed the command over to this one.
pub fn was_handed_over() -> bool {
    HANDED_OVER.get().is_some()
}

/// The member of the workspace this `puy` goes on with the tests of, and the exit code of those
/// before it ([`Progress::member`]).
pub fn tests_left() -> Option<(usize, u8)> {
    HANDED_OVER.get()?.1
}

/// This `puy` as the user started it, to start it again: the one that handed the command over,
/// if one did (this one may not start without its loader).
pub fn executable() -> std::io::Result<PathBuf> {
    match HANDED_OVER.get() {
        Some((by, _)) => Ok(by.clone()),
        None => crate::current_exe(),
    }
}

fn error(message: String) -> Diagnostic {
    Diagnostic::new(Code::E(2515), Severity::Error, message, Stage::Driver)
}

/// The command that starts the `puy` linked as `linking` for this computer, and whether it is
/// this one: another one is that of its toolchain, fetched when it is not there.
pub fn puy(linking: Linking, offline: bool) -> Result<(Command, bool), Box<Diagnostic>> {
    if Linking::of_this_puy() == Some(linking) {
        let exe = crate::current_exe().map_err(|e| {
            Box::new(error(format!(
                "cannot find this puy: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            )))
        })?;
        return Ok((Command::new(exe), true));
    }
    let host = crate::build::host_target().unwrap_or("this computer");
    let target = linking.toolchain(host);
    let (Ensured::Present(dir) | Ensured::Fetched(dir)) =
        toolchain::ensure(&target, offline, false)?;
    crate::build::check_toolchain(&dir, &target)?;
    let puy = dir.join("puy");
    if linking != Linking::Musl {
        return Ok((Command::new(puy), false));
    }
    let mut command = Command::new(dir.join(toolchain::LOADER));
    // Without the libraries of `LD_PRELOAD`, which are for the libc of the system
    command.args(["--preload=", "--argv0", "puy"]).arg(puy);
    Ok((command, false))
}

impl Linked<'_> {
    /// Whether this `puy` loads the libraries itself.
    pub fn here(&self) -> bool {
        self.linking.is_none() || Linking::of_this_puy() == self.linking
    }

    /// Hands this command over to the `puy` that loads the libraries, in this process; returns
    /// only when it cannot, with why.
    pub fn hand_over(&self, progress: Progress, opts: &Options) -> Box<Diagnostic> {
        let offline = opts.offline || crate::config::offline_by_environment();
        let linking = self.linking.expect("handed over on Linux only");
        let (mut command, _) = match puy(linking, offline) {
            Ok(command) => command,
            Err(d) => return d,
        };
        let shown = command.get_program().to_string_lossy().into_owned();
        // Again, and nothing done since: it would be handed over for ever. The next member of a
        // workspace may need another one
        if HANDED_OVER
            .get()
            .is_some_and(|(_, left)| *left == progress.member)
        {
            return Box::new(error(format!(
                "the puy that `{shown}` is for was handed a program it cannot run"
            )));
        }
        let failed = |e: std::io::Error| {
            let why = puy_host::HostError::from_io(&e);
            let d = error(format!("cannot run `{shown}`: {}", why.fixed_text()));
            Box::new(match (linking, why.kind) {
                // The file is there: its interpreter is not
                (Linking::Gnu, puy_host::HostErrorKind::NotFound) => d.with_note(
                    "the prebuilt extensions of the program are loaded with glibc, which this \
                     system does not have",
                ),
                _ => d,
            })
        };
        let by = match executable() {
            Ok(by) => by,
            Err(e) => return failed(e),
        };
        command
            .args(crate::switch::arguments())
            .env(HANDED_OVER_BY, by);
        if let Some((member, code)) = progress.member {
            command.env(TESTS_LEFT, format!("{member}:{code}"));
        }
        if let Some(text) = progress.stdin {
            match file_of(text) {
                Ok(file) => command.stdin(file),
                Err(e) => return failed(e),
            };
        }
        exec(command, failed)
    }

    /// Loads the libraries into this process, for the program it runs next. The error is the F0009
    /// or E2517 to report, with the exit code.
    #[cfg(target_pointer_width = "64")]
    pub fn load(&self) -> Result<(), (Box<Diagnostic>, u8)> {
        use crate::runtime::c_abi::{Library, LoadError, Stored};
        let host = crate::build::host_target().unwrap_or_default();
        let files = self.libraries(host).map_err(|d| (d, 1))?;
        let libraries: Vec<Library> = files
            .iter()
            .map(|l| Library {
                name: &l.name,
                glibc: l.glibc,
                content: puy_unpack::Content::of(&l.bytes),
                stored: Stored::Bytes(&l.bytes),
            })
            .collect();
        crate::runtime::install_libraries(&libraries).map_err(|e| {
            let code = Code::parse(LoadError::FATAL_CODE).expect("a code");
            let d = Diagnostic::new(code, Severity::Fatal, e.to_string(), Stage::Driver);
            (Box::new(d), 101)
        })
    }

    /// No target of 32 bits has a runtime that loads libraries (`docs/spec/c-abi.md` 2.2).
    #[cfg(not(target_pointer_width = "64"))]
    pub fn load(&self) -> Result<(), (Box<Diagnostic>, u8)> {
        let why = "prebuilt extensions need a 64-bit system";
        Err((Box::new(error(why.to_string())), 1))
    }
}

/// `text` as a file to read from its start.
#[cfg(target_os = "linux")]
fn file_of(text: &[u8]) -> std::io::Result<std::fs::File> {
    use std::io::{Seek, Write};
    let mut file = puy_unpack::memory_file(c"puy-stdin", false)?;
    file.write_all(text)?;
    file.rewind()?;
    Ok(file)
}

#[cfg(not(target_os = "linux"))]
fn file_of(_: &[u8]) -> std::io::Result<std::fs::File> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Runs `command` in place of this process; returns only when it cannot.
#[cfg(unix)]
fn exec(
    mut command: Command,
    failed: impl Fn(std::io::Error) -> Box<Diagnostic>,
) -> Box<Diagnostic> {
    use std::os::unix::process::CommandExt;
    failed(command.exec())
}

/// The commands are handed over on Linux only.
#[cfg(not(unix))]
fn exec(_: Command, failed: impl Fn(std::io::Error) -> Box<Diagnostic>) -> Box<Diagnostic> {
    failed(std::io::ErrorKind::Unsupported.into())
}
