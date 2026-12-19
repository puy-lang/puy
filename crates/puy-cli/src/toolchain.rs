//! The runtimes of the targets in the toolchains of `PUY_HOME` (`docs/spec/build.md` 8.5–8.7):
//! the archive of a target's runtime (`puy-runtime-<version>-<target>.tar.gz`) is fetched from
//! the releases (`PUY_TOOLCHAIN_MIRROR`, a URL or a directory), checked against `SHA256SUMS` and
//! unpacked into `$PUY_HOME/toolchains/<version>/<target>/`, where `puy build` finds it.
//! `puy toolchain install` fetches ahead of time and `puy toolchain list` shows what is there.

use std::path::{Path, PathBuf};

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};

use crate::args::{Format, Options, ToolchainCommand};

/// The targets the releases of puy have a runtime for (`docs/spec/build.md` 8.1), in the order
/// of the table. `scripts/export-public.py` checks them against the targets of the releases.
pub const RELEASE_TARGETS: &[&str] = &[
    "linux-x64",
    "linux-arm64",
    "macos-x64",
    "macos-arm64",
    "windows-x64",
    "windows-arm64",
    "web",
];

/// Where the runtimes are fetched from without `PUY_TOOLCHAIN_MIRROR` (requirements §9.2).
pub const DEFAULT_MIRROR: &str = "https://github.com/puy-lang/puy/releases";

/// The name of the file of an archive that holds the runtime's description
/// (`puy-runtime --describe`; `docs/spec/build.md` 1.3, 8.5).
pub const DESCRIPTION: &str = "describe.json";

/// The most bytes the files of the archive of a runtime may hold, decompressed: room for a
/// runtime built in debug (over 100 MB), which the tests of a development build use.
const MAX_ARCHIVE_BYTES: usize = 1024 * 1024 * 1024;

/// The name of the tool `name` (`puy-runtime`, `puy-stub`) of `target`: the module
/// `<name>.wasm` for `web` (`docs/spec/build.md` 8.5; `puy-stub.wasm` is the unpacker of
/// `--compress`, 7.5), else the executable.
pub fn tool_file(name: &str, target: &str) -> String {
    if target == "web" && name == "puy-stub" {
        // The same name in the folder of `puy build` as next to the runtime
        puy_core::web::UNPACKER.to_string()
    } else if target == "web" {
        format!("{name}.wasm")
    } else {
        format!("{name}{}", exe_suffix(target))
    }
}

/// The files besides the runtime that the archive of `web` holds and `puy build --target web`
/// copies: the glue and the template of the page (`docs/spec/build.md` 2.9, 8.5).
pub const WEB_GLUE: &str = puy_core::web::GLUE;
pub const WEB_PAGE: &str = puy_core::web::PAGE;

/// The template of the page that opens from `file://` in the archive of `web`, which
/// `puy build --target web-standalone` fills (`docs/spec/build.md` 2.10, 8.5).
pub const WEB_STANDALONE: &str = "standalone.html";

/// The file name suffix of the executables of `target`.
pub fn exe_suffix(target: &str) -> &'static str {
    if target.starts_with("windows-") {
        ".exe"
    } else {
        ""
    }
}

/// The target a runtime of `target` reports in its description (`puy_host::runtime_target`):
/// `native-<OS>-<CPU>` with the names of Rust (`std::env::consts`), and `web` for `web`. The
/// glibc targets of Linux report the same as the musl ones.
pub fn described_target(target: &str) -> String {
    if target == "web" {
        return target.to_string();
    }
    let (os, cpu) = target.split_once('-').unwrap_or((target, ""));
    let cpu = match cpu.split('-').next() {
        Some("x64") => "x86_64",
        Some("arm64") => "aarch64",
        other => other.unwrap_or(""),
    };
    format!("native-{os}-{cpu}")
}

/// `$PUY_HOME/toolchains/<version>` as given (for the messages) and absolute, `None` without a
/// home directory.
fn version_dir() -> Option<(String, PathBuf)> {
    let given = crate::config::puy_home_as_given()?;
    let home = crate::config::puy_home()?;
    let shown = crate::deps::join(
        &given.to_string_lossy(),
        &format!("toolchains/{}", puy_core::VERSION),
    );
    Some((shown, home.join("toolchains").join(puy_core::VERSION)))
}

/// The directory of the runtime of `target` in the toolchains of `PUY_HOME`, as given and
/// absolute.
pub fn target_dir(target: &str) -> Option<(String, PathBuf)> {
    let (shown, dir) = version_dir()?;
    Some((format!("{shown}/{target}"), dir.join(target)))
}

/// Whether `dir` holds the runtime of `target` (`docs/spec/build.md` 8.6). A directory with a
/// runtime is never replaced by a fetch, even one put there by hand.
fn installed(dir: &Path, target: &str) -> bool {
    dir.join(tool_file("puy-runtime", target)).is_file()
}

/// Where the archives are fetched from: `PUY_TOOLCHAIN_MIRROR`, or the releases on GitHub.
enum Mirror {
    Url(String),
    /// A directory, as given and absolute
    Dir(String, PathBuf),
}

impl Mirror {
    fn get() -> Mirror {
        let given = std::env::var("PUY_TOOLCHAIN_MIRROR")
            .ok()
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| DEFAULT_MIRROR.to_string());
        if given.starts_with("https://") || given.starts_with("http://") {
            return Mirror::Url(given.trim_end_matches('/').to_string());
        }
        let path = PathBuf::from(&given);
        let path = if path.is_absolute() {
            path
        } else {
            std::env::current_dir().map_or(path.clone(), |cwd| cwd.join(&path))
        };
        Mirror::Dir(given, path)
    }

    /// The mirror as the messages show it.
    fn shown(&self) -> &str {
        match self {
            Mirror::Url(url) => url,
            Mirror::Dir(given, _) => given,
        }
    }

    /// The bytes of `file` of this release (`download/v<version>/<file>`, as on GitHub
    /// Releases; `docs/spec/build.md` 8.3), with `scratch` the directory for a file fetched
    /// over HTTP.
    fn read(&self, file: &str, offline: bool, scratch: &Path) -> Result<Vec<u8>, String> {
        let rel = format!("download/v{}/{file}", puy_core::VERSION);
        match self {
            Mirror::Dir(given, path) => std::fs::read(path.join(&rel)).map_err(|e| {
                format!(
                    "cannot read `{}`: {}",
                    crate::deps::join(given, &rel),
                    puy_host::HostError::from_io(&e).fixed_text()
                )
            }),
            // `SHA256SUMS` comes the same way as the archive: over plain HTTP it vouches for
            // nothing
            Mirror::Url(base) if base.starts_with("http://") => Err(
                "a mirror over plain HTTP is not used (use `https://` or a directory)".to_string(),
            ),
            Mirror::Url(_) if offline => Err("the network is not used (`--offline`)".to_string()),
            Mirror::Url(base) => {
                let url = format!("{base}/{rel}");
                let dest = scratch.join(format!(".fetch-{}-{file}", std::process::id()));
                let request = crate::http::Request {
                    url: url.clone(),
                    dest: dest.clone(),
                    etag: String::new(),
                    last_modified: String::new(),
                };
                let response = crate::http::get(std::slice::from_ref(&request))
                    .map_err(|why| format!("cannot fetch `{url}`: {why}"))?
                    .into_iter()
                    .next()
                    .ok_or_else(|| format!("cannot fetch `{url}`: no response"))?;
                let bytes = if response.status == 200 {
                    std::fs::read(&dest).map_err(|e| {
                        format!(
                            "cannot fetch `{url}`: {}",
                            puy_host::HostError::from_io(&e).fixed_text()
                        )
                    })
                } else {
                    Err(format!("cannot fetch `{url}`: {}", response.failure()))
                };
                let _ = std::fs::remove_file(&dest);
                bytes
            }
        }
    }
}

/// The name of the archive of the runtime of `target` in this release.
pub fn archive_name(target: &str) -> String {
    format!("puy-runtime-{}-{target}.tar.gz", puy_core::VERSION)
}

/// The SHA-256 that `sums` (the lines of `sha256sum`) gives for `file`.
fn sum_of<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(' ')?;
        let name = name.trim_start_matches([' ', '*']).trim_end();
        (name == file && hash.len() == 64).then_some(hash)
    })
}

/// Checks that `description` (the text of `describe.json`) is of a runtime of this release
/// for `target`.
fn check_description(description: &[u8], target: &str) -> Result<(), String> {
    let parsed = std::str::from_utf8(description)
        .ok()
        .and_then(|t| crate::json::parse(t.trim()).ok());
    let field = |name: &str| parsed.as_ref()?.get(name)?.as_str().map(str::to_owned);
    if field("version").as_deref() == Some(puy_core::VERSION)
        && field("target").as_deref() == Some(described_target(target).as_str())
    {
        Ok(())
    } else {
        Err(format!(
            "its `{DESCRIPTION}` does not describe the runtime of puy {} for `{target}`",
            puy_core::VERSION
        ))
    }
}

/// Fetches the archive of `target` and unpacks it into `dir` (`docs/spec/build.md` 8.6), or
/// says why it cannot be done.
fn fetch(target: &str, dir: &Path, mirror: &Mirror, offline: bool) -> Result<(), String> {
    let parent = dir
        .parent()
        .expect("a target directory is in a version directory");
    std::fs::create_dir_all(parent).map_err(|e| cannot_write(parent, &e))?;
    let sums = mirror.read("SHA256SUMS", offline, parent)?;
    let name = archive_name(target);
    let sums = String::from_utf8_lossy(&sums);
    let Some(expected) = sum_of(&sums, &name) else {
        return Err(format!("`SHA256SUMS` has no line for `{name}`"));
    };
    let bytes = mirror.read(&name, offline, parent)?;
    if !crate::archive::sha256_hex(&bytes).eq_ignore_ascii_case(expected) {
        return Err(format!(
            "`{name}` does not match its SHA-256 in `SHA256SUMS`"
        ));
    }
    let archive = crate::archive::Archive::read_limited(&bytes, MAX_ARCHIVE_BYTES)
        .map_err(|why| format!("`{name}` is not a valid archive: {why}"))?;
    let folder = format!("{}/", name.trim_end_matches(".tar.gz"));
    let mut files = Vec::new();
    for (path, data) in &archive.files {
        let Some(file) = path.strip_prefix(&folder) else {
            return Err(format!(
                "`{name}` has `{path}` outside the folder `{folder}`"
            ));
        };
        files.push((file, data));
    }
    let exe = exe_suffix(target);
    let required = if target == "web" {
        vec![
            tool_file("puy-runtime", target),
            tool_file("puy-stub", target),
            WEB_GLUE.to_string(),
            WEB_PAGE.to_string(),
            WEB_STANDALONE.to_string(),
            DESCRIPTION.to_string(),
        ]
    } else {
        vec![
            tool_file("puy-runtime", target),
            tool_file("puy-stub", target),
            DESCRIPTION.to_string(),
        ]
    };
    for required in required {
        if !files.iter().any(|(f, _)| *f == required) {
            return Err(format!("`{name}` has no `{folder}{required}`"));
        }
    }
    let description = files
        .iter()
        .find(|(f, _)| *f == DESCRIPTION)
        .map(|(_, d)| d.as_slice())
        .expect("checked above");
    check_description(description, target).map_err(|why| format!("`{name}`: {why}"))?;
    // Written next to the directory and renamed into place: an interrupted fetch leaves no
    // directory that looks installed
    let partial = parent.join(format!(".{target}.{}.partial", std::process::id()));
    let _ = std::fs::remove_dir_all(&partial);
    let written = write_files(&partial, &files, exe);
    let renamed = written.and_then(|()| {
        // Another puy may have installed it meanwhile and be using it: keep that one
        if installed(dir, target) {
            return Ok(false);
        }
        if dir.exists() {
            std::fs::remove_dir_all(dir).map_err(|e| cannot_write(dir, &e))?;
        }
        match std::fs::rename(&partial, dir) {
            Ok(()) => Ok(true),
            Err(_) if installed(dir, target) => Ok(false),
            Err(e) => Err(cannot_write(dir, &e)),
        }
    });
    if !matches!(renamed, Ok(true)) {
        let _ = std::fs::remove_dir_all(&partial);
    }
    renamed.map(|_| ())
}

/// Writes the files of an archive into `dir`, the executables (`puy-runtime`, `puy-stub`)
/// executable.
fn write_files(dir: &Path, files: &[(&str, &Vec<u8>)], exe: &str) -> Result<(), String> {
    let executables = [format!("puy-runtime{exe}"), format!("puy-stub{exe}")];
    for (file, data) in files {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| cannot_write(parent, &e))?;
        }
        std::fs::write(&path, data).map_err(|e| cannot_write(&path, &e))?;
        if executables.iter().any(|x| x == file) {
            make_executable(&path).map_err(|e| cannot_write(&path, &e))?;
        }
    }
    Ok(())
}

/// Gives the file at `path` the permissions of an executable (`rwxr-xr-x`).
#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

/// Elsewhere a file is run by its name.
#[cfg(not(unix))]
fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn cannot_write(path: &Path, e: &std::io::Error) -> String {
    format!(
        "cannot write `{}`: {}",
        path.display(),
        puy_host::HostError::from_io(e).fixed_text()
    )
}

/// What [`ensure`] did.
pub enum Ensured {
    /// The runtime was there already
    Present(PathBuf),
    /// It was fetched now
    Fetched(PathBuf),
}

/// The directory of the runtime of `target` in the toolchains of `PUY_HOME`, fetched first when
/// it is not there (`docs/spec/build.md` 8.6). The error is E2515; `for_build` adds the note of
/// `puy toolchain install`.
pub fn ensure(target: &str, offline: bool, for_build: bool) -> Result<Ensured, Box<Diagnostic>> {
    let mirror = Mirror::get();
    let fail = |why: String| {
        let mut d = Diagnostic::new(
            Code::E(2515),
            Severity::Error,
            format!(
                "cannot fetch the runtime for `{target}` from `{}`: {why}",
                mirror.shown()
            ),
            Stage::Driver,
        );
        if for_build {
            d = d.with_note(format!(
                "the runtime for `{target}` is not in the toolchains of `PUY_HOME`; \
                 `puy toolchain install --target {target}` installs it"
            ));
        }
        Box::new(d.with_note(
            "`PUY_TOOLCHAIN_MIRROR` names where the runtimes are fetched from \
             (a URL or a directory)",
        ))
    };
    if !RELEASE_TARGETS.contains(&target) {
        return Err(fail(format!(
            "the releases of puy have no runtime for `{target}`"
        )));
    }
    let Some((_, dir)) = target_dir(target) else {
        return Err(fail("there is no home directory to put it in".to_string()));
    };
    if installed(&dir, target) {
        return Ok(Ensured::Present(dir));
    }
    fetch(target, &dir, &mirror, offline).map_err(fail)?;
    Ok(Ensured::Fetched(dir))
}

/// `puy toolchain install` / `list` (`docs/spec/build.md` 8.7). Returns the exit code.
pub fn run(command: &ToolchainCommand, opts: &Options) -> u8 {
    match command {
        ToolchainCommand::Install { target } => install(target, opts),
        ToolchainCommand::List => list(opts),
    }
}

fn install(target: &str, opts: &Options) -> u8 {
    use puy_core::diagnostics::json::json_string;
    let targets: Vec<&str> = if target == "all" {
        RELEASE_TARGETS.to_vec()
    } else {
        vec![target]
    };
    let offline = opts.offline || crate::config::offline_by_environment();
    let mut done = Vec::new();
    for t in targets {
        let (dir, fetched) = match ensure(t, offline, false) {
            Ok(Ensured::Present(dir)) => (dir, false),
            Ok(Ensured::Fetched(dir)) => (dir, true),
            Err(d) => {
                crate::output::emit_standalone_with_notes(&d, opts);
                return 1;
            }
        };
        let shown = target_dir(t).map_or_else(|| dir.display().to_string(), |(s, _)| s);
        if opts.format == Format::Text {
            if fetched {
                eprintln!("installed the runtime for `{t}` in `{shown}`");
            } else {
                eprintln!("the runtime for `{t}` is already in `{shown}`");
            }
        }
        done.push(format!(
            "{{\"target\":{},\"path\":{},\"fetched\":{fetched}}}",
            json_string(t),
            json_string(&shown)
        ));
    }
    if opts.format == Format::Json {
        println!(
            "{{\"schema\":\"puy.toolchain/1\",\"command\":\"install\",\"version\":{},\"targets\":[{}]}}",
            json_string(puy_core::VERSION),
            done.join(",")
        );
    }
    0
}

/// The versions in the toolchains of `PUY_HOME`, newest first, each with the targets installed
/// for it (in the order of [`RELEASE_TARGETS`]); the versions without one are left out.
fn installed_versions(toolchains: &Path) -> Vec<(String, Vec<&'static str>)> {
    let Ok(entries) = std::fs::read_dir(toolchains) else {
        return Vec::new();
    };
    let mut versions: Vec<(crate::manifest::Version, String, Vec<&'static str>)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|name| {
            let version = crate::manifest::Version::parse(&name)?;
            let dir = toolchains.join(&name);
            let targets: Vec<&'static str> = RELEASE_TARGETS
                .iter()
                .copied()
                .filter(|t| installed(&dir.join(t), t))
                .collect();
            (!targets.is_empty()).then_some((version, name, targets))
        })
        .collect();
    versions.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    versions.into_iter().map(|(_, n, t)| (n, t)).collect()
}

fn list(opts: &Options) -> u8 {
    use puy_core::diagnostics::json::json_string;
    let (Some(given), Some(home)) = (
        crate::config::puy_home_as_given(),
        crate::config::puy_home(),
    ) else {
        eprintln!(
            "error: the toolchains have no directory: there is no home directory\n  = note: set `PUY_HOME` to the directory of the files of puy"
        );
        return 1;
    };
    let shown = crate::deps::join(&given.to_string_lossy(), "toolchains");
    let versions = installed_versions(&home.join("toolchains"));
    match opts.format {
        Format::Json => {
            let list: Vec<String> = versions
                .iter()
                .map(|(v, targets)| {
                    let targets: Vec<String> = targets.iter().map(|t| json_string(t)).collect();
                    format!(
                        "{{\"version\":{},\"current\":{},\"targets\":[{}]}}",
                        json_string(v),
                        v == puy_core::VERSION,
                        targets.join(",")
                    )
                })
                .collect();
            println!(
                "{{\"schema\":\"puy.toolchain/1\",\"command\":\"list\",\"toolchains\":{},\"versions\":[{}]}}",
                json_string(&shown),
                list.join(",")
            );
        }
        Format::Text => {
            println!("toolchains `{shown}`");
            if versions.is_empty() {
                println!("  no runtimes are installed");
            }
            for (v, targets) in &versions {
                let current = if v == puy_core::VERSION {
                    " (this puy)"
                } else {
                    ""
                };
                println!("  {v}{current}: {}", targets.join(", "));
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::{described_target, sum_of};

    // The targets of the releases map to the names their runtimes describe themselves with.
    #[test]
    fn described_targets() {
        for (target, described) in [
            ("linux-x64", "native-linux-x86_64"),
            ("linux-arm64-gnu", "native-linux-aarch64"),
            ("macos-arm64", "native-macos-aarch64"),
            ("windows-x64", "native-windows-x86_64"),
        ] {
            assert_eq!(described_target(target), described, "{target}");
        }
    }

    // A line of `SHA256SUMS` is found by its file name, in text or binary mode.
    #[test]
    fn sums_by_file_name() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let sums = format!("{a}  puy-runtime-1.0.0-linux-x64.tar.gz\n{b} *x.tar.gz\n");
        assert_eq!(
            sum_of(&sums, "puy-runtime-1.0.0-linux-x64.tar.gz"),
            Some(a.as_str())
        );
        assert_eq!(sum_of(&sums, "x.tar.gz"), Some(b.as_str()));
        assert_eq!(sum_of(&sums, "linux-x64.tar.gz"), None);
    }
}
