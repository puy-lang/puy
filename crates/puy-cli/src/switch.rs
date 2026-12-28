//! The version of `puy` that does a command (`docs/spec/build.md` 8.8): the one named on the spot
//! (`+<version>`, `PUY_TOOLCHAIN`), the one in the lock file of the project, or one that
//! `toolchain` of its manifest allows. When that is not this `puy`, the command is handed over to
//! the one in the toolchains of `PUY_HOME`, fetched when it is not there, before anything else is
//! done.
//!
//! Of the files, which a newer puy may have written, only the versions and the members of the
//! workspace are read. What cannot be read leaves the command here, where the usual checks report
//! it.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_toml::Table;

use crate::Source;
use crate::args::{self, Command as Cmd, Format, I18nCommand, Options, Parsed};
use crate::manifest::{self, Version};
use crate::toolchain;

/// The environment variable that names the version, as `+<version>` does; that one becomes it, for
/// the `puy` the command starts.
const TOOLCHAIN: &str = "PUY_TOOLCHAIN";

/// The internal environment variable for the `puy` a command is handed over to:
/// `<times handed over>:<its path>`. With the path, a `puy` that does not know the variable can
/// leave it to its children: it counts for the `puy` at the path only.
const SWITCHED: &str = "PUY_SWITCHED";

/// The most times a command is handed over: once more when the chosen `puy`, which knows its own
/// options, finds that the command is about another project.
const MOST_SWITCHES: u8 = 2;

/// Makes a development build choose as a released `puy` does, for the tests (`1`). A released
/// `puy` does not read it.
const TEST_AS_RELEASED: &str = "PUY_TEST_AS_RELEASED";

/// The arguments of this process after the program, as written.
fn written_arguments() -> impl Iterator<Item = OsString> {
    std::env::args_os().skip(1)
}

/// The value of `+<version>`, when it is the first argument.
fn plus() -> Option<OsString> {
    written_arguments().next().filter(is_plus)
}

fn is_plus(first: &OsString) -> bool {
    first.as_encoded_bytes().first() == Some(&b'+')
}

/// The arguments of the command: those of this process without `+<version>`.
pub fn arguments() -> impl Iterator<Item = OsString> {
    written_arguments()
        .enumerate()
        .filter(|(i, a)| *i > 0 || !is_plus(a))
        .map(|(_, a)| a)
}

/// The version named on the spot.
#[derive(Debug, PartialEq)]
enum Spot {
    Version(Version),
    /// The newest release
    Latest,
    /// This `puy`
    Local,
}

impl Spot {
    fn parse(text: &str) -> Option<Spot> {
        match text {
            "latest" => Some(Spot::Latest),
            "local" => Some(Spot::Local),
            _ => Version::parse(text).map(Spot::Version),
        }
    }
}

/// What the project a command is about is found from.
#[derive(Debug, PartialEq)]
enum Target {
    /// The command stays here, whatever is named on the spot (`toolchain`)
    Never,
    /// The command is about no project: only what is named on the spot counts
    NoProject,
    /// The package around the working directory
    Here,
    /// The package of the file, or its inline metadata
    File(String),
    /// The script whose lock file is written (`puy lock <script>`)
    LockScript(String),
    /// The package around the working directory, or the script next to these tests
    Tests(Vec<String>),
}

/// A version, and what asks for it, for the messages.
#[derive(Debug, Clone, PartialEq)]
struct Choice {
    version: Version,
    by: String,
}

/// Hands the command over to the `puy` of the version it needs. The exit code when that `puy`
/// cannot be used, `None` when this one goes on. `argv` is [`arguments`] and `parsed` what became of
/// them. Called at the start of `main`, while the process has one thread.
pub fn switch(argv: &[OsString], parsed: &Result<Parsed, String>) -> Option<u8> {
    let switches = take_switches();
    // The internal commands fetch and describe for a `puy` that runs: they take its environment,
    // and fetching a version must not need that version
    if argv
        .first()
        .is_some_and(|a| a == crate::http::COMMAND || a == crate::prebuilt::DESCRIBE_COMMAND)
    {
        return None;
    }
    let plus = plus();
    let mut spot = None;
    if let Some(given) = &plus {
        let shown = given.to_string_lossy();
        let Some(s) = Spot::parse(&shown[1..]) else {
            return Some(usage_error(&format!("invalid toolchain `{shown}`")));
        };
        spot = Some((s, shown.into_owned()));
    }
    // The chosen `puy` handed over to these
    if switches >= MOST_SWITCHES
        || crate::prebuilt::start::was_handed_over()
        || crate::custom::is_delegated()
    {
        return None;
    }
    let (target, rough_options);
    let opts = match parsed {
        Ok(p) => {
            target = target_of(&p.command);
            &p.options
        }
        // Perhaps an option of the version the command is for
        Err(_) => {
            (target, rough_options) = read_roughly(argv);
            &rough_options
        }
    };
    if target == Target::Never {
        return None;
    }
    if let Some((_, shown)) = &spot {
        // SAFETY: the process has one thread, so nothing reads the environment meanwhile.
        unsafe { std::env::set_var(TOOLCHAIN, &shown[1..]) };
    }
    if spot.is_none() {
        spot = match spot_of_environment() {
            Ok(spot) => spot,
            Err(code) => return Some(code),
        };
    }
    let choice = match spot {
        Some((Spot::Local, _)) => return None,
        Some((Spot::Latest, by)) => {
            let version = match latest(&by, opts) {
                Ok(version) => version,
                Err(d) => return Some(fail(&d, opts)),
            };
            // What this command starts takes the same version, whatever is the latest by then.
            // SAFETY: the process has one thread, so nothing reads the environment meanwhile.
            unsafe { std::env::set_var(TOOLCHAIN, version.to_string()) };
            Choice { version, by }
        }
        Some((Spot::Version(version), by)) => Choice { version, by },
        None if stays_by_itself() => return None,
        None => choose(&target)?,
    };
    if choice.version == Version::current() {
        return None;
    }
    let d = match install(&choice, opts) {
        Ok(()) => hand_over(&choice, switches, plus.is_some())?,
        Err(d) => *d,
    };
    Some(fail(&d, opts))
}

/// The version `PUY_TOOLCHAIN` names, and what asks for it; the exit code when it names none.
fn spot_of_environment() -> Result<Option<(Spot, String)>, u8> {
    let Some(given) = std::env::var_os(TOOLCHAIN).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let shown = given.to_string_lossy();
    match Spot::parse(&shown) {
        Some(spot) => Ok(Some((spot, format!("{TOOLCHAIN}={shown}")))),
        None => Err(usage_error(&format!(
            "invalid value `{shown}` for `{TOOLCHAIN}`"
        ))),
    }
}

/// The version the commands about the project around the working directory run with, for
/// `puy toolchain list`: nothing is fetched or looked up. The exit code when `PUY_TOOLCHAIN` is
/// wrong.
pub fn chosen_here() -> Result<toolchain::Chosen, u8> {
    use toolchain::Chosen;
    Ok(match spot_of_environment()? {
        Some((Spot::Latest, by)) => Chosen::Latest { by },
        Some((Spot::Local, by)) => Chosen::Version {
            version: Version::current(),
            by: Some(by),
        },
        Some((Spot::Version(version), by)) => Chosen::Version {
            version,
            by: Some(by),
        },
        None if stays_by_itself() => Chosen::Development,
        None => match choose(&Target::Here) {
            Some(Choice { version, by }) => Chosen::Version {
                version,
                by: Some(by),
            },
            None => Chosen::Version {
                version: Version::current(),
                by: None,
            },
        },
    })
}

fn offline(opts: &Options) -> bool {
    opts.offline || crate::config::offline_by_environment()
}

/// Why nothing is fetched or looked up.
const TURNED_OFF: &str = "`PUY_TOOLCHAIN_FETCH=0` turns off fetching";

/// The version of the latest release, which `by` asks for.
fn latest(by: &str, opts: &Options) -> Result<Version, Box<Diagnostic>> {
    let found = if toolchain::fetches_by_itself() {
        toolchain::latest(offline(opts)).map_err(|e| (format!(" in `{}`", e.from), e.why))
    } else {
        Err((String::new(), TURNED_OFF.to_string()))
    };
    found.map_err(|(place, why)| {
        let d = error(format!(
            "cannot look up the latest puy{place} (required by `{by}`): {why}"
        ))
        .with_note(use_local());
        Box::new(if place.is_empty() {
            d
        } else {
            d.with_note(toolchain::PUY_MIRROR_NOTE)
        })
    })
}

/// Makes sure that the `puy` of `choice` is in the toolchains of `PUY_HOME`: fetches it when it is
/// not.
fn install(choice: &Choice, opts: &Options) -> Result<(), Box<Diagnostic>> {
    let Choice { version, by } = choice;
    if toolchain::puy_of(&version.to_string()).is_some_and(|(_, path)| path.is_file()) {
        return Ok(());
    }
    // `later`: it was not tried, so the command that does is worth a note
    let (why, mirror, later) = if toolchain::fetches_by_itself() {
        let downloading = |target: &str| {
            if opts.format == Format::Text {
                eprintln!("downloading puy {version} for `{target}` (required by `{by}`)");
            }
        };
        match toolchain::ensure_puy(version, offline(opts), downloading) {
            Ok(_) => return Ok(()),
            Err(e) => (
                format!("it cannot be fetched from `{}`: {}", e.from, e.why),
                Some(toolchain::PUY_MIRROR_NOTE),
                e.offline,
            ),
        }
    } else {
        (TURNED_OFF.to_string(), None, true)
    };
    let installed: Vec<String> = toolchain::installed_puys()
        .iter()
        .map(|v| format!("`{v}`"))
        .collect();
    let installed = match installed.as_slice() {
        [] => "the toolchains of `PUY_HOME` have no puy".to_string(),
        list => format!("the toolchains of `PUY_HOME` have puy {}", list.join(", ")),
    };
    let mut d = error(format!(
        "puy `{version}` is not installed (required by `{by}`), and {why}"
    ));
    if later {
        d = d.with_note(format!("`puy toolchain install {version}` installs it"));
    }
    d = d.with_note(installed).with_note(use_local());
    if let Some(note) = mirror {
        d = d.with_note(note);
    }
    Err(Box::new(d))
}

/// Whether this is a development build, which goes on with the project of any version: it is there
/// to be tried.
fn stays_by_itself() -> bool {
    crate::custom::development_build()
        && std::env::var_os(TEST_AS_RELEASED).is_none_or(|v| v != "1")
}

fn usage_error(what: &str) -> u8 {
    let message = format!("{what}: expected a version (`0.4.0`), `latest` or `local`");
    eprintln!("{}", args::usage_text(None, &message));
    2
}

fn error(message: String) -> Diagnostic {
    Diagnostic::new(Code::E(2515), Severity::Error, message, Stage::Driver)
}

fn use_local() -> String {
    format!(
        "`puy +local …` runs the command with this puy (`{}`)",
        puy_core::VERSION
    )
}

fn fail(d: &Diagnostic, opts: &Options) -> u8 {
    crate::output::emit_standalone_with_notes(d, opts);
    1
}

/// How many times the command was handed over to get here. The variable is removed, so that a
/// `puy` this one starts chooses again.
fn take_switches() -> u8 {
    let Some(given) = std::env::var_os(SWITCHED) else {
        return 0;
    };
    // SAFETY: the process has one thread, so nothing reads the environment meanwhile.
    unsafe { std::env::remove_var(SWITCHED) };
    let Ok(exe) = crate::current_exe() else {
        return 0;
    };
    let exe = canonical(&exe);
    (1..=MOST_SWITCHES)
        .find(|n| switched(*n, &exe) == given)
        .unwrap_or(0)
}

/// The value of [`SWITCHED`] for the `puy` at `path` (canonical).
fn switched(times: u8, path: &Path) -> OsString {
    let mut value = OsString::from(format!("{times}:"));
    value.push(path);
    value
}

/// `path` as every process sees it; as it is when the system cannot say.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Hands the command over to the installed `puy` of `choice`; returns only when it cannot, with
/// why, or with `None` when this is that `puy`.
fn hand_over(choice: &Choice, switches: u8, plus: bool) -> Option<Diagnostic> {
    let version = &choice.version;
    let (shown, path) = toolchain::puy_of(&version.to_string())?;
    let real = canonical(&path);
    if crate::current_exe().is_ok_and(|exe| canonical(&exe) == real) {
        return None;
    }
    let why = match is_native(&path) {
        Ok(false) => "it is not an executable of this system".to_string(),
        native => {
            let e = match native {
                Ok(_) => {
                    toolchain::used(&version.to_string());
                    if std::env::var_os(toolchain::ENTRY).is_none() {
                        // SAFETY: the process has one thread, so nothing reads the environment
                        // meanwhile.
                        unsafe { std::env::set_var(toolchain::ENTRY, puy_core::VERSION) };
                    }
                    start(&path, &switched(switches + 1, &real), plus)
                }
                Err(e) => e,
            };
            puy_host::HostError::from_io(&e).fixed_text().to_string()
        }
    };
    Some(
        error(format!(
            "cannot run puy `{version}` (`{shown}`, required by `{}`): {why}",
            choice.by,
        ))
        .with_note(format!(
            "if the file is broken, remove it with `puy toolchain remove {version}`, and install \
             it again with `puy toolchain install {version}`"
        ))
        .with_note(use_local()),
    )
}

/// Whether the file at `path` starts as an executable of this system. `execvp` gives any other file
/// to the shell: an empty one would do nothing, and succeed. A script that starts a `puy` is refused
/// too: that `puy`, not at the path of [`SWITCHED`], would hand the command over to the script again.
fn is_native(path: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut start = Vec::new();
    std::fs::File::open(path)?.take(4).read_to_end(&mut start)?;
    Ok(if cfg!(windows) {
        start.starts_with(b"MZ")
    } else if cfg!(target_os = "macos") {
        // Mach-O of 64 bits, or with the code of several CPUs
        start == [0xCF, 0xFA, 0xED, 0xFE] || start == [0xCA, 0xFE, 0xBA, 0xBE]
    } else {
        start == *b"\x7FELF"
    })
}

/// Runs the `puy` at `path` in this process, with its arguments (without `+<version>`: a `puy` from
/// before it would not know it); returns only when it cannot.
#[cfg(unix)]
fn start(path: &Path, switched: &OsStr, _plus: bool) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(path);
    if let Some(name) = std::env::args_os().next() {
        command.arg0(name);
    }
    command.args(arguments()).env(SWITCHED, switched).exec()
}

/// Runs the `puy` at `path` as a child process that stands for this one, and ends with its exit
/// code; returns only when it cannot. `plus`: the first argument is `+<version>`, which is left out.
#[cfg(windows)]
fn start(path: &Path, switched: &OsStr, plus: bool) -> std::io::Error {
    // SAFETY: the process has one thread, so nothing reads the environment meanwhile.
    unsafe { std::env::set_var(SWITCHED, switched) };
    match puy_unpack::child::run(path, plus) {
        Ok(code) => std::process::exit(code as i32),
        Err(e) => e,
    }
}

/// What the project of `command` is found from (`docs/spec/build.md` 8.8).
fn target_of(command: &Cmd) -> Target {
    let source_of = |source: &Source| match source {
        Source::File(path) => Target::File(path.clone()),
        Source::Stdin | Source::Eval(_) => Target::Here,
    };
    let file_or_here = |path: Option<&String>| match path {
        Some(path) => Target::File(path.clone()),
        None => Target::Here,
    };
    match command {
        Cmd::Run { source, .. } | Cmd::Check { source, .. } => source_of(source),
        Cmd::Fix { file } => Target::File(file.clone()),
        // The first path stands for all of them
        Cmd::Fmt(args) => match args.paths.first() {
            Some(path) if path == "-" => file_or_here(args.stdin_path.as_ref()),
            Some(path) if Path::new(path).is_dir() => in_folder(path),
            path => file_or_here(path),
        },
        Cmd::Build(args) => file_or_here(args.what.as_ref().filter(|w| w.ends_with(".pas"))),
        Cmd::Licenses(args) => file_or_here(args.file.as_ref()),
        Cmd::I18n(args) if args.command != I18nCommand::Init => file_or_here(args.operands.first()),
        Cmd::Lock {
            script: Some(path), ..
        } => Target::LockScript(path.clone()),
        Cmd::Test(args) => Target::Tests(args.paths.clone()),
        Cmd::I18n(_)
        | Cmd::Lock { script: None, .. }
        | Cmd::Sync
        | Cmd::Add(_)
        | Cmd::Remove { .. }
        | Cmd::Publish(_)
        | Cmd::Task { .. }
        | Cmd::Doc { .. }
        | Cmd::ApiDump
        | Cmd::Extensions
        | Cmd::ExtensionsPack(_) => Target::Here,
        Cmd::Toolchain(_) | Cmd::Fetch(_) | Cmd::DescribeExtension(_) => Target::Never,
        Cmd::Help(_)
        | Cmd::HelpDiff(_)
        | Cmd::Version
        | Cmd::Explain { .. }
        | Cmd::Init(_)
        | Cmd::Serve(_)
        | Cmd::Cache(_)
        | Cmd::Unavailable(_) => Target::NoProject,
    }
}

/// The project of the folder `path`: as that of a file in it.
fn in_folder(path: &str) -> Target {
    Target::File(format!("{}/puy.toml", path.trim_end_matches('/')))
}

/// [`target_of`] for arguments this `puy` does not know (`docs/spec/build.md` 8.8): the first
/// `.pas` file (for `fmt`, also folder) that is there, before a `--`, for the commands that take a
/// file, else the working directory. With the options that count for the messages, when they are before the file.
fn read_roughly(argv: &[OsString]) -> (Target, Options) {
    // Wherever it is: a command that is not to use the network never fetches
    let options = argv.iter().take_while(|a| *a != "--");
    let mut opts = Options {
        offline: options.clone().any(|a| a == "--offline"),
        ..Options::default()
    };
    let mut command: Option<String> = None;
    let mut tests = Vec::new();
    let mut previous = String::new();
    for a in options {
        let a = a.to_string_lossy().into_owned();
        let takes_file = command.as_deref().is_none_or(|c| {
            matches!(
                c,
                "run" | "check" | "fix" | "fmt" | "build" | "licenses" | "lock" | "i18n"
            )
        });
        let is_test = matches!(command.as_deref(), Some("test" | "bench"));
        if a == "json" && previous == "--format" {
            opts.format = Format::Json;
        } else if (a == "-e" || a == "-" && command.as_deref() != Some("fmt")) && takes_file {
            return (Target::Here, opts);
        } else if command.is_none() && (a == "help" || args::is_command(&a)) {
            command = Some(a.clone());
        } else if command.as_deref() == Some("fmt") && Path::new(&a).is_dir() {
            return (in_folder(&a), opts);
        } else if a.ends_with(".pas") && (takes_file || is_test) && Path::new(&a).is_file() {
            if !is_test {
                let target = if command.as_deref() == Some("lock") {
                    Target::LockScript(a)
                } else {
                    Target::File(a)
                };
                return (target, opts);
            }
            tests.push(a.clone());
        }
        previous = a;
    }
    let target = match command.as_deref() {
        Some("toolchain") => Target::Never,
        Some("test" | "bench") => Target::Tests(tests),
        Some("help" | "explain" | "init" | "serve" | "cache") => Target::NoProject,
        None if argv.is_empty() => Target::NoProject,
        _ => Target::Here,
    };
    (target, opts)
}

/// The version the project of `target` needs, or `None` when nothing asks for one or what does
/// cannot be read.
fn choose(target: &Target) -> Option<Choice> {
    let (path, script) = match target {
        Target::Never | Target::NoProject => return None,
        Target::Here => ("<eval>", None),
        Target::File(path) | Target::LockScript(path) => (path.as_str(), Some(path.clone())),
        Target::Tests(_) => ("<eval>", None),
    };
    if let Some((shown, bytes)) = manifest::find_manifest(path) {
        return of_project(&shown, &bytes);
    }
    let script = match target {
        Target::Tests(paths) => crate::test::script_beside(paths)?,
        // The metadata of a test is not followed (`docs/spec/packages.md` 12)
        _ => script.filter(|p| !puy_core::driver::is_test_file(p))?,
    };
    of_script(&script, matches!(target, Target::LockScript(_)))
}

/// The version for the package whose `puy.toml` is `bytes`, at `shown` from the working directory.
fn of_project(shown: &str, bytes: &[u8]) -> Option<Choice> {
    let prefix = shown.strip_suffix("puy.toml").unwrap_or("");
    let own = parse(bytes)?;
    // The root of the workspace: this package's own `puy.toml`, or one above it
    let (root, table) = if own.get("workspace").is_some() {
        (prefix.to_string(), own)
    } else {
        match manifest::find_workspace(prefix) {
            Some((root, bytes, _)) => (root, parse(&bytes)?),
            None => (prefix.to_string(), own),
        }
    };
    let mut lowest: Option<Choice> = None;
    let mut add = |table: &Table, shown: &str| {
        for version in lowest_versions(table)? {
            if lowest.as_ref().is_none_or(|l| version > l.version) {
                lowest = Some(Choice {
                    version,
                    by: shown.to_string(),
                });
            }
        }
        Some(())
    };
    add(&table, &format!("{root}puy.toml"))?;
    for dir in manifest::members_of(&table).unwrap_or_default() {
        let shown = format!("{root}{dir}/puy.toml");
        add(&parse(&std::fs::read(&shown).ok()?)?, &shown)?;
    }
    let locked = locked(&format!("{root}{}", crate::deps::LOCK_FILE)).ok()?;
    match (locked, lowest) {
        // A lock file from before `toolchain` was raised does not count
        (Some(locked), lowest) if lowest.as_ref().is_none_or(|l| locked.version >= l.version) => {
            Some(locked)
        }
        (_, Some(lowest)) => Some(newest(
            lowest,
            &Version::current(),
            toolchain::installed_puys(),
        )),
        (_, None) => None,
    }
}

/// The version for the script at `path`: that of the lock file next to it, else that of its inline
/// metadata; the other way round to write the lock file (`metadata_first`), so that it can be
/// written again after the metadata changed.
fn of_script(path: &str, metadata_first: bool) -> Option<Choice> {
    let bytes = std::fs::read(path).ok()?;
    let (_, text) = manifest::inline_metadata(&bytes)?;
    let table = puy_toml::parse(text).ok()?;
    let metadata = crate::deps::toolchain_of(&table)
        .ok()?
        .map(|version| Choice {
            version,
            by: path.to_string(),
        });
    let lock = locked(&crate::deps::script_lock_path(path)).ok()?;
    if metadata_first {
        metadata.or(lock)
    } else {
        lock.or(metadata)
    }
}

/// The newest of `current` and `installed` that is not older than `lowest`, or `lowest` itself when
/// there is none. Of the installed ones, no prerelease is taken.
fn newest(lowest: Choice, current: &Version, installed: Vec<Version>) -> Choice {
    let mut best = (*current >= lowest.version).then(|| current.clone());
    for v in installed {
        if v.pre.is_empty() && v >= lowest.version && best.as_ref().is_none_or(|b| v > *b) {
            best = Some(v);
        }
    }
    Choice {
        version: best.unwrap_or(lowest.version),
        by: lowest.by,
    }
}

fn parse(bytes: &[u8]) -> Option<Table> {
    puy_toml::parse(std::str::from_utf8(bytes).ok()?).ok()
}

/// The versions of `[package]` and `[workspace.package]` of a `puy.toml`; `None` when one is not a
/// version.
fn lowest_versions(root: &Table) -> Option<Vec<Version>> {
    let package = manifest::table_in(root, "package");
    let shared =
        manifest::table_in(root, "workspace").and_then(|w| manifest::table_in(w, "package"));
    let mut versions = Vec::new();
    for t in [package, shared].into_iter().flatten() {
        versions.extend(crate::deps::toolchain_of(t).ok()?);
    }
    Some(versions)
}

/// The version in the lock file at `path`: `None` without the file or the version, `Err` when it
/// cannot be read.
fn locked(path: &str) -> Result<Option<Choice>, ()> {
    Ok(crate::deps::locked_toolchain(path)?.map(|version| Choice {
        version,
        by: path.to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).expect("a version")
    }

    fn newest_of(lowest: &str, current: &str, installed: &[&str]) -> String {
        let lowest = Choice {
            version: v(lowest),
            by: "puy.toml".to_string(),
        };
        let installed = installed.iter().map(|t| v(t)).collect();
        newest(lowest, &v(current), installed).version.to_string()
    }

    // The newest version at hand that the manifest allows is taken, and the lowest one when none
    // is at hand.
    #[test]
    fn newest_version_at_hand() {
        for (lowest, current, installed, expected) in [
            ("0.3.0", "0.4.0", &["0.3.0", "0.5.0"][..], "0.5.0"),
            ("0.3.0", "0.4.0", &["0.3.0"], "0.4.0"),
            ("0.5.0", "0.4.0", &["0.3.0", "0.5.1"], "0.5.1"),
            ("0.6.0", "0.4.0", &["0.5.0"], "0.6.0"),
            // A prerelease counts only as this puy
            ("0.3.0", "0.4.0", &["0.5.0-rc.1"], "0.4.0"),
            ("0.3.0", "0.5.0-rc.1", &["0.4.0"], "0.5.0-rc.1"),
            // A prerelease of the lowest version is older than it
            ("0.5.0", "0.5.0-rc.1", &[], "0.5.0"),
        ] {
            assert_eq!(
                newest_of(lowest, current, installed),
                expected,
                "{lowest} {current} {installed:?}"
            );
        }
    }

    fn rough(argv: &[&str]) -> (Target, bool) {
        let argv: Vec<OsString> = argv.iter().map(OsString::from).collect();
        let (target, opts) = read_roughly(&argv);
        (target, opts.format == Format::Json)
    }

    // The file of arguments with an unknown option is the first `.pas` file that is there, for the
    // commands that take one. (The working directory is that of the crate.)
    #[test]
    fn files_of_unknown_arguments() {
        const FILE: &str = "src/fetch.pas";
        let file = || Target::File(FILE.to_string());
        for (argv, expected) in [
            (
                &["run", "--new", "no.pas", FILE, "src/serve.pas"][..],
                file(),
            ),
            (&["--new", FILE, "test"], file()),
            (
                &["lock", "--new", FILE],
                Target::LockScript(FILE.to_string()),
            ),
            (
                &["test", "--new", FILE],
                Target::Tests(vec![FILE.to_string()]),
            ),
            (&["run", "--new", "--", FILE], Target::Here),
            (&["--new", "-e", "WriteLn", FILE], Target::Here),
            (&["add", "--new", FILE], Target::Here),
            (&["serve", "--new", FILE], Target::NoProject),
            (&["toolchain", "--new"], Target::Never),
            (&["fmt", "--new", "src"], in_folder("src")),
            (&["fmt", "--new", "-", "--stdin-path", FILE], file()),
            (&["help", "typo"], Target::NoProject),
            (&[], Target::NoProject),
        ] {
            assert_eq!(rough(argv).0, expected, "{argv:?}");
        }
    }

    // `--offline` counts also after the file, up to a `--`.
    #[test]
    fn offline_of_unknown_arguments() {
        let offline = |argv: &[&str]| {
            let argv: Vec<OsString> = argv.iter().map(OsString::from).collect();
            read_roughly(&argv).1.offline
        };
        let file = "src/fetch.pas";
        assert!(offline(&["check", "--offline", file, "--new"]));
        assert!(offline(&["check", file, "--offline", "--new"]));
        assert!(!offline(&["run", "--new", file, "--", "--offline"]));
    }

    // `--format json` counts before the file, where it is an option of `puy`.
    #[test]
    fn format_of_unknown_arguments() {
        let file = "src/fetch.pas";
        assert!(rough(&["run", "--new", "--format", "json", file]).1);
        assert!(!rough(&["run", "--new", file, "--format", "json"]).1);
    }
}
