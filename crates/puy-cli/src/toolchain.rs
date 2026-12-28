//! The toolchains of `PUY_HOME` (`docs/spec/build.md` 8.5–8.8): the runtimes of the targets, and the
//! `puy` of other versions. The archive of a target's runtime
//! (`puy-runtime-<version>-<target>.tar.gz`) or of a whole release for this computer
//! (`puy-<version>-<target>.tar.gz`, `.zip` for Windows) is fetched from the releases
//! (`PUY_TOOLCHAIN_MIRROR`, a URL or a directory), checked against `SHA256SUMS` and unpacked into
//! `$PUY_HOME/toolchains/<version>/<target>/`, where `puy build` and `switch.rs` find it.
//! `puy toolchain install` fetches ahead of time, `puy toolchain list` shows what is there, and
//! `puy toolchain remove` and `prune` remove it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use puy_core::diagnostics::json::json_string;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};

use crate::args::{Format, Options, ToolchainCommand, Wanted};
use crate::manifest::Version;
use crate::prebuilt::link::{Libc, Linking, split_target};

/// The targets the releases of puy have a runtime for (`docs/spec/build.md` 8.1), in the order
/// of the table. `scripts/export-public.py` checks them against the targets of the releases.
pub const RELEASE_TARGETS: &[&str] = &[
    "linux-x64",
    "linux-arm64",
    "macos-x64",
    "macos-arm64",
    "windows-x64",
    "windows-arm64",
    "linux-x64-musl",
    "linux-arm64-musl",
    "linux-x64-gnu",
    "linux-arm64-gnu",
    "web",
];

/// The dynamic loader of musl (which is its libc too) in the archives of the runtimes linked with
/// it, which it starts (`docs/spec/build.md` 6.11, 8.5).
pub const LOADER: &str = "ld-musl.so";

/// The files the archive of the runtime of `target` holds for `puy`, besides the notices.
fn archive_files(target: &str) -> Vec<String> {
    let mut files = vec![
        tool_file("puy-runtime", target),
        tool_file("puy-stub", target),
        DESCRIPTION.to_string(),
    ];
    if target == "web" {
        files.extend([WEB_GLUE, WEB_PAGE, WEB_STANDALONE].map(str::to_string));
    }
    // The runtimes that load libraries: `puy run` and `puy test` need a `puy` that does too
    if let (_, Some(libc)) = split_target(target) {
        files.push("puy".to_string());
        if libc == Libc::Musl {
            files.push(LOADER.to_string());
        }
    }
    files
}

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

/// `libc` of the description of the runtime of the toolchain `target`, when its name says it
/// (`docs/spec/build.md` 1.3).
pub fn described_libc(target: &str) -> Option<&'static str> {
    let linking = match split_target(target).1? {
        Libc::Musl => Linking::Musl,
        Libc::Gnu => Linking::Gnu,
    };
    Some(linking.described())
}

/// The directory of `target` of `version` in the toolchains of `PUY_HOME`, as given (for the
/// messages) and absolute, `None` without a home directory.
fn dir_of(version: &str, target: &str) -> Option<(String, PathBuf)> {
    let given = crate::config::puy_home_as_given()?;
    let path = format!("toolchains/{version}/{target}");
    Some((
        crate::deps::join(&given.to_string_lossy(), &path),
        crate::config::puy_home()?.join(path),
    ))
}

/// The directory of the runtime of `target` for this puy in the toolchains of `PUY_HOME`, as given
/// and absolute.
#[cfg(not(target_os = "wasi"))]
pub fn target_dir(target: &str) -> Option<(String, PathBuf)> {
    dir_of(puy_core::VERSION, target)
}

/// The file in the folder of a version whose modification time is when the version was last used
/// (`docs/spec/build.md` 8.7).
const LAST_USED: &str = "last-used";

/// Records that `version`, in the toolchains of `PUY_HOME`, was used now (at most once a day). That
/// it cannot be recorded is no error: the toolchains may be read-only.
pub fn used(version: &str) {
    if let Some(home) = crate::config::puy_home() {
        crate::cache::touch_in(&home.join("toolchains").join(version), LAST_USED);
    }
}

/// The `puy` of `version` for this computer in the toolchains of `PUY_HOME`, whether it is there or
/// not: its path as given and absolute (`docs/spec/build.md` 8.8).
#[cfg(not(target_os = "wasi"))]
pub fn puy_of(version: &str) -> Option<(String, PathBuf)> {
    let target = crate::build::host_target()?;
    let (shown, dir) = dir_of(version, target)?;
    let file = tool_file("puy", target);
    Some((format!("{shown}/{file}"), dir.join(file)))
}

/// The versions whose `puy` for this computer is in the toolchains of `PUY_HOME`, newest first. A
/// version with runtimes only is not one of them.
#[cfg(not(target_os = "wasi"))]
pub fn installed_puys() -> Vec<Version> {
    let Some(entries) =
        crate::config::puy_home().and_then(|home| std::fs::read_dir(home.join("toolchains")).ok())
    else {
        return Vec::new();
    };
    let mut versions: Vec<_> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|name| puy_of(name).is_some_and(|(_, path)| path.is_file()))
        .filter_map(|name| Version::parse(&name))
        .collect();
    versions.sort_by(|a, b| b.cmp(a));
    versions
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

    /// The bytes of the file at `rel` (`download/v<version>/<file>` or `latest/download/<file>`,
    /// as on GitHub Releases; `docs/spec/build.md` 8.3), with `scratch` the directory for a file
    /// fetched over HTTP, which is made when it is not there.
    fn read(&self, rel: &str, offline: bool, scratch: &Path) -> Result<Vec<u8>, String> {
        match self {
            Mirror::Dir(given, path) => std::fs::read(path.join(rel)).map_err(|e| {
                format!(
                    "cannot read `{}`: {}",
                    crate::deps::join(given, rel),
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
                std::fs::create_dir_all(scratch).map_err(|e| cannot_write(scratch, &e))?;
                let file = rel.rsplit('/').next().unwrap_or(rel);
                let dest = scratch.join(format!(
                    ".fetch-{}-{file}",
                    crate::temporary::process_number()
                ));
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

/// The SHA-256 that `sums` (the lines of `sha256sum`) gives for `file`.
fn sum_of<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(' ')?;
        let name = name.trim_start_matches([' ', '*']).trim_end();
        (name == file && hash.len() == 64).then_some(hash)
    })
}

/// Checks that `description` (what `puy-runtime --describe` writes), which `says` names in the
/// error, is of a runtime of `version` for `target`.
fn check_description(
    description: &[u8],
    says: &str,
    version: &str,
    target: &str,
) -> Result<(), String> {
    let parsed = std::str::from_utf8(description)
        .ok()
        .and_then(|t| crate::json::parse(t.trim()).ok());
    let field = |name: &str| parsed.as_ref()?.get(name)?.as_str().map(str::to_owned);
    if field("version").as_deref() == Some(version)
        && field("target").as_deref() == Some(described_target(target).as_str())
        && described_libc(target).is_none_or(|libc| field("libc").as_deref() == Some(libc))
    {
        Ok(())
    } else {
        Err(format!(
            "its `{says}` does not describe the runtime of puy {version} for `{target}`"
        ))
    }
}

/// What an archive of a release is unpacked for.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The runtime of a target, for `puy build`
    Runtime,
    /// The `puy` for this computer, with its runtime
    Puy,
}

impl Kind {
    /// The folder in the archive for `version` and `target`, and the suffix that makes it the name
    /// of the archive (`docs/spec/build.md` 8.2, 8.5).
    fn folder(self, version: &str, target: &str) -> (String, &'static str) {
        match self {
            Kind::Runtime => (format!("puy-runtime-{version}-{target}"), ".tar.gz"),
            Kind::Puy => (format!("puy-{version}-{target}"), archive_suffix(target)),
        }
    }

    /// The files the archive must hold. For the runtimes of another version, which knows better
    /// what it needs, only what tells that it is one.
    fn files(self, version: &str, target: &str) -> Vec<String> {
        match self {
            Kind::Runtime if version == puy_core::VERSION => archive_files(target),
            Kind::Runtime => vec![tool_file("puy-runtime", target), DESCRIPTION.to_string()],
            Kind::Puy => ["puy-runtime", "puy-stub", "puy"]
                .map(|name| tool_file(name, target))
                .to_vec(),
        }
    }

    /// The file whose presence says that this is installed.
    fn mark(self, target: &str) -> String {
        match self {
            Kind::Runtime => tool_file("puy-runtime", target),
            Kind::Puy => tool_file("puy", target),
        }
    }
}

/// The suffix of the archives of whole releases for `target`.
fn archive_suffix(target: &str) -> &'static str {
    if target.starts_with("windows-") {
        ".zip"
    } else {
        ".tar.gz"
    }
}

/// A release to fetch from.
struct Release<'a> {
    /// The text of a [`Version`], which can be a part of paths and URLs
    version: &'a str,
    mirror: &'a Mirror,
    offline: bool,
}

/// What the runtime of `target` of `version` is called in the messages.
fn runtime_of(version: &str, target: &str) -> String {
    if version == puy_core::VERSION {
        format!("the runtime for `{target}`")
    } else {
        format!("the runtime of puy `{version}` for `{target}`")
    }
}

/// The targets whose runtime the release has.
fn targets_of(release: &Release) -> Result<Vec<&'static str>, String> {
    let scratch = crate::config::puy_home().ok_or(NO_HOME)?.join("toolchains");
    let rel = format!("download/v{}/SHA256SUMS", release.version);
    let sums = release.mirror.read(&rel, release.offline, &scratch)?;
    let sums = String::from_utf8_lossy(&sums);
    let has = |target: &&str| {
        let (folder, suffix) = Kind::Runtime.folder(release.version, target);
        sum_of(&sums, &format!("{folder}{suffix}")).is_some()
    };
    Ok(RELEASE_TARGETS.iter().copied().filter(has).collect())
}

/// Fetches the archive of `kind` for `target` and unpacks it into `dir` (`docs/spec/build.md` 8.6),
/// or says why it cannot be done. Whether this process put it there: another one may have, meanwhile.
/// `downloading` is called before the archive, which takes the time, is read.
fn fetch(
    kind: Kind,
    target: &str,
    dir: &Path,
    release: &Release,
    downloading: impl FnOnce(),
) -> Result<bool, String> {
    let version = release.version;
    let parent = dir
        .parent()
        .expect("a target directory is in a version directory");
    let scratch = parent
        .parent()
        .expect("a version directory is in the toolchains");
    let read = |file: &str| {
        let rel = format!("download/v{version}/{file}");
        release.mirror.read(&rel, release.offline, scratch)
    };
    let (folder, suffix) = kind.folder(version, target);
    let name = format!("{folder}{suffix}");
    let sums = read("SHA256SUMS")?;
    let sums = String::from_utf8_lossy(&sums);
    let Some(expected) = sum_of(&sums, &name) else {
        return Err(format!("`SHA256SUMS` has no line for `{name}`"));
    };
    downloading();
    let bytes = read(&name)?;
    if !crate::archive::sha256_hex(&bytes).eq_ignore_ascii_case(expected) {
        return Err(format!(
            "`{name}` does not match its SHA-256 in `SHA256SUMS`"
        ));
    }
    let archive = if suffix == ".zip" {
        crate::archive::Archive::read_zip(&bytes, MAX_ARCHIVE_BYTES)
    } else {
        crate::archive::Archive::read_limited(&bytes, MAX_ARCHIVE_BYTES)
    }
    .map_err(|why| format!("`{name}` is not a valid archive: {why}"))?;
    let folder = format!("{folder}/");
    let mut files = Vec::new();
    for (path, data) in &archive.files {
        let Some(file) = path.strip_prefix(&folder) else {
            return Err(format!(
                "`{name}` has `{path}` outside the folder `{folder}`"
            ));
        };
        files.push((file, data));
    }
    for required in kind.files(version, target) {
        if !files.iter().any(|(f, _)| *f == required) {
            return Err(format!("`{name}` has no `{folder}{required}`"));
        }
    }
    if let Some((_, description)) = files.iter().find(|(f, _)| *f == DESCRIPTION) {
        check_description(description, DESCRIPTION, version, target)
            .map_err(|why| format!("`{name}`: {why}"))?;
    }
    // Written next to the directory and renamed into place: an interrupted fetch leaves no
    // directory that looks installed
    let partial = parent.join(format!(
        ".{target}.{}.partial",
        crate::temporary::process_number()
    ));
    let _ = std::fs::remove_dir_all(&partial);
    let mut names: Vec<&str> = files.iter().map(|(f, _)| *f).collect();
    let placed = write_files(&partial, &files, exe_suffix(target))
        .and_then(|()| {
            if kind == Kind::Puy {
                // Its archive has no description: the runtime gives it, and shows that the files
                // run on this computer
                describe(&partial, version, target).map_err(|why| format!("`{name}`: {why}"))?;
                names.push(DESCRIPTION);
            }
            Ok(())
        })
        .and_then(|()| place(&partial, &names, dir, kind, target));
    let _ = std::fs::remove_dir_all(&partial);
    if placed.is_err() {
        // Only when they are empty
        let _ = std::fs::remove_dir(dir);
        let _ = std::fs::remove_dir(parent);
    }
    placed
}

/// Writes `describe.json` for the runtime of `target` in `dir`, which must run on this computer and
/// be of `version`.
fn describe(dir: &Path, version: &str, target: &str) -> Result<(), String> {
    let runtime = tool_file("puy-runtime", target);
    let out = std::process::Command::new(dir.join(&runtime))
        .arg("--describe")
        // Were it a `puy`, it would choose a version, and fetch this one again, for ever
        .env("PUY_TOOLCHAIN", "local")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| {
            format!(
                "cannot run its `{runtime}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            )
        })?;
    let says = format!("{runtime} --describe");
    check_description(&out.stdout, &says, version, target)?;
    let path = dir.join(DESCRIPTION);
    std::fs::write(&path, &out.stdout).map_err(|e| cannot_write(&path, &e))
}

/// Moves `files` from `partial` to `dir`, unless another puy did: what is there may be in use, and
/// stays. Whether this process installed it.
fn place(
    partial: &Path,
    files: &[&str],
    dir: &Path,
    kind: Kind,
    target: &str,
) -> Result<bool, String> {
    let is_there = |kind: Kind| dir.join(kind.mark(target)).is_file();
    if is_there(kind) {
        return Ok(false);
    }
    if !dir.exists() && rename(partial, dir).is_ok() {
        return Ok(true);
    }
    // There is a folder, or the system would not move this one as a whole: the files go one by one.
    // Next to an installed runtime or `puy`, only those that are missing; else they replace what is
    // left there. The folder is never removed, as another puy may be filling it
    std::fs::create_dir_all(dir).map_err(|e| cannot_write(dir, &e))?;
    let keep = is_there(Kind::Runtime) || is_there(Kind::Puy);
    // The files whose presence says that something is installed go last
    let marks = [Kind::Runtime, Kind::Puy].map(|kind| kind.mark(target));
    let is_mark = |file: &str| marks.iter().any(|m| m == file);
    let others = files.iter().copied().filter(|f| !is_mark(f));
    let last = marks.iter().map(String::as_str);
    let last = last.filter(|m| files.contains(m));
    let mut installed = false;
    for file in others.chain(last) {
        let to = dir.join(file);
        if (keep || is_mark(file)) && to.is_file() {
            continue;
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| cannot_write(parent, &e))?;
        }
        match rename(&partial.join(file), &to) {
            Ok(()) => installed |= file == kind.mark(target),
            Err(_) if to.is_file() => {}
            Err(e) => return Err(cannot_write(&to, &e)),
        }
    }
    Ok(installed)
}

/// Renames `from` to `to`. On Windows, what checks new files for viruses may hold them for a
/// moment: it is tried again for up to half a second.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 10 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Err(e)
                if tries > 0
                    && e.kind() == std::io::ErrorKind::PermissionDenied
                    && !to.exists() =>
            {
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

/// Writes the files of an archive into the new directory `dir`, the executables executable. The
/// directory is made once: when `puy toolchain remove` takes it away meanwhile, with the folder of
/// the version, the next file fails, rather than start a directory without those before it.
fn write_files(dir: &Path, files: &[(&str, &Vec<u8>)], exe: &str) -> Result<(), String> {
    let executables = ["puy-runtime", "puy-stub", "puy"].map(|name| format!("{name}{exe}"));
    std::fs::create_dir_all(dir).map_err(|e| cannot_write(dir, &e))?;
    for (file, data) in files {
        let path = dir.join(file);
        make_folders(dir, file)?;
        std::fs::write(&path, data).map_err(|e| cannot_write(&path, &e))?;
        if executables.iter().any(|x| x == file) || *file == LOADER {
            make_executable(&path).map_err(|e| cannot_write(&path, &e))?;
        }
    }
    Ok(())
}

/// Makes the folders of `file` in `dir`, but never `dir` itself.
fn make_folders(dir: &Path, file: &str) -> Result<(), String> {
    for (end, _) in file.match_indices('/') {
        let folder = dir.join(&file[..end]);
        if !folder.is_dir() {
            std::fs::create_dir(&folder).map_err(|e| cannot_write(&folder, &e))?;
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
#[cfg(not(target_os = "wasi"))]
pub fn ensure(target: &str, offline: bool, for_build: bool) -> Result<Ensured, Box<Diagnostic>> {
    ensure_of(puy_core::VERSION, target, offline, for_build)
}

/// [`ensure`] for the runtime of `version`.
fn ensure_of(
    version: &str,
    target: &str,
    offline: bool,
    for_build: bool,
) -> Result<Ensured, Box<Diagnostic>> {
    let mirror = Mirror::get();
    let fail = |why: String| {
        let mut d = error(format!(
            "cannot fetch {} from `{}`: {why}",
            runtime_of(version, target),
            mirror.shown()
        ));
        if for_build {
            d = d.with_note(format!(
                "the runtime for `{target}` is not in the toolchains of `PUY_HOME`; \
                 `puy toolchain install --target {target}` installs it"
            ));
        }
        Box::new(d.with_note(MIRROR_NOTE))
    };
    if !RELEASE_TARGETS.contains(&target) {
        return Err(fail(format!(
            "the releases of puy have no runtime for `{target}`"
        )));
    }
    let Some((_, dir)) = dir_of(version, target) else {
        return Err(fail(NO_HOME.to_string()));
    };
    if installed(&dir, target) {
        used(version);
        return Ok(Ensured::Present(dir));
    }
    let release = Release {
        version,
        mirror: &mirror,
        offline,
    };
    let fetched = fetch(Kind::Runtime, target, &dir, &release, || ()).map_err(fail)?;
    used(version);
    Ok(if fetched {
        Ensured::Fetched(dir)
    } else {
        Ensured::Present(dir)
    })
}

/// `PUY_TOOLCHAIN_FETCH=0`: a `puy` that a command needs is not fetched for it
/// (`docs/spec/build.md` 8.8). `puy toolchain install` fetches it all the same.
#[cfg(not(target_os = "wasi"))]
pub fn fetches_by_itself() -> bool {
    std::env::var_os("PUY_TOOLCHAIN_FETCH").is_none_or(|v| v != "0")
}

/// Fetches the `puy` of `version` for this computer, unless it is there: whether it was fetched, or
/// where from it cannot be and why. `downloading` is called with its target before the download.
pub fn ensure_puy(
    version: &Version,
    offline: bool,
    downloading: impl FnOnce(&str),
) -> Result<bool, NotFetched> {
    let mirror = Mirror::get();
    let version = version.to_string();
    let release = Release {
        version: &version,
        mirror: &mirror,
        offline,
    };
    let fetched = host().and_then(|target| {
        let (_, dir) = dir_of(&version, target).ok_or(NO_HOME)?;
        if dir.join(Kind::Puy.mark(target)).is_file() {
            return Ok(false);
        }
        fetch(Kind::Puy, target, &dir, &release, || downloading(target))
    });
    if fetched.is_ok() {
        used(&version);
    }
    fetched.map_err(|why| NotFetched::new(&mirror, offline, why))
}

/// The version of the latest release, by the names of its archives.
pub fn latest(offline: bool) -> Result<Version, NotFetched> {
    let mirror = Mirror::get();
    let find = || {
        let target = host()?;
        let scratch = crate::config::puy_home().ok_or(NO_HOME)?.join("toolchains");
        let sums = mirror.read("latest/download/SHA256SUMS", offline, &scratch)?;
        latest_in(&String::from_utf8_lossy(&sums), target)
            .ok_or_else(|| format!("`SHA256SUMS` has no line for a puy for `{target}`"))
    };
    find().map_err(|why| NotFetched::new(&mirror, offline, why))
}

/// The version of the archive of a whole release for `target` in `sums`.
fn latest_in(sums: &str, target: &str) -> Option<Version> {
    let end = format!("-{target}{}", archive_suffix(target));
    sums.lines().find_map(|line| {
        let (_, name) = line.split_once(' ')?;
        let name = name.trim_start_matches([' ', '*']).trim_end();
        Version::parse(name.strip_prefix("puy-")?.strip_suffix(&end)?)
    })
}

/// The target of this computer, when the releases have a puy for it.
fn host() -> Result<&'static str, String> {
    #[cfg(not(target_os = "wasi"))]
    let target = crate::build::host_target();
    #[cfg(target_os = "wasi")]
    let target = None;
    target.ok_or_else(|| "the releases of puy have none for this computer".to_string())
}

/// Why a `puy`, or the version of the latest, was not fetched.
pub struct NotFetched {
    /// The mirror as the messages show it
    pub from: String,
    pub why: String,
    /// It would be tried without `--offline`
    #[cfg_attr(
        target_os = "wasi",
        expect(dead_code, reason = "for the switching, which WASI has not")
    )]
    pub offline: bool,
}

impl NotFetched {
    fn new(mirror: &Mirror, offline: bool, why: String) -> NotFetched {
        NotFetched {
            offline: offline && matches!(mirror, Mirror::Url(url) if url.starts_with("https://")),
            from: mirror.shown().to_string(),
            why,
        }
    }
}

const NO_HOME: &str = "there is no home directory to put it in";

/// The note of a runtime that cannot be fetched.
const MIRROR_NOTE: &str = "`PUY_TOOLCHAIN_MIRROR` names where the runtimes are fetched from \
     (a URL or a directory)";

/// The note of a `puy` that cannot be fetched or looked up.
pub const PUY_MIRROR_NOTE: &str =
    "`PUY_TOOLCHAIN_MIRROR` names where puy is fetched from (a URL or a directory)";

fn error(message: String) -> Diagnostic {
    Diagnostic::new(Code::E(2515), Severity::Error, message, Stage::Driver)
}

/// `puy toolchain install` / `list` / `remove` / `prune` (`docs/spec/build.md` 8.7). Returns the
/// exit code.
pub fn run(command: &ToolchainCommand, opts: &Options) -> u8 {
    match command {
        ToolchainCommand::Install { version, target } => {
            install(version.as_ref(), target.as_deref(), opts)
        }
        ToolchainCommand::List => list(opts),
        ToolchainCommand::Remove { versions } => remove(versions, opts),
        ToolchainCommand::Prune { max_age } => {
            prune(max_age.unwrap_or(crate::cache::DEFAULT_MAX_AGE_DAYS), opts)
        }
    }
}

/// Installs the runtime of `target` (of this version when `wanted` is `None`), or the `puy` of
/// `wanted`.
fn install(wanted: Option<&Wanted>, target: Option<&str>, opts: &Options) -> u8 {
    let offline = opts.offline || crate::config::offline_by_environment();
    let version = match wanted {
        None => Version::current(),
        Some(Wanted::Version(version)) => version.clone(),
        Some(Wanted::Latest) => match latest(offline) {
            Ok(version) => version,
            Err(e) => {
                let message = format!("cannot look up the latest puy in `{}`: {}", e.from, e.why);
                return fail(&error(message).with_note(PUY_MIRROR_NOTE), opts);
            }
        },
    };
    let mut done = Installed {
        version: version.to_string(),
        targets: Vec::new(),
    };
    let Some(target) = target else {
        return install_puy(&version, done, offline, opts);
    };
    let targets: Vec<&str> = if target != "all" {
        vec![target]
    } else if version == Version::current() {
        RELEASE_TARGETS.to_vec()
    } else {
        // Another version may have others
        let mirror = Mirror::get();
        let release = Release {
            version: &done.version,
            mirror: &mirror,
            offline,
        };
        match targets_of(&release) {
            Ok(targets) => targets,
            Err(why) => {
                let message = format!(
                    "cannot fetch the runtimes of puy `{version}` from `{}`: {why}",
                    mirror.shown()
                );
                return fail(&error(message).with_note(MIRROR_NOTE), opts);
            }
        }
    };
    for t in targets {
        let (dir, fetched) = match ensure_of(&done.version, t, offline, false) {
            Ok(Ensured::Present(dir)) => (dir, false),
            Ok(Ensured::Fetched(dir)) => (dir, true),
            Err(d) => return fail(&d, opts),
        };
        let shown = dir_of(&done.version, t).map_or_else(|| dir.display().to_string(), |(s, _)| s);
        done.add(
            &runtime_of(&version.to_string(), t),
            t,
            &shown,
            fetched,
            opts,
        );
    }
    done.report(opts)
}

/// Installs the `puy` of `version` for this computer. This `puy` needs no other of its version.
fn install_puy(version: &Version, mut done: Installed, offline: bool, opts: &Options) -> u8 {
    let target = host().unwrap_or_default();
    if *version == Version::current() {
        if opts.format == Format::Text {
            eprintln!("puy `{version}` is this puy");
        }
        return done.report(opts);
    }
    let fetched = match ensure_puy(version, offline, |_| ()) {
        Ok(fetched) => fetched,
        Err(e) => {
            let message = format!("cannot fetch puy `{version}` from `{}`: {}", e.from, e.why);
            return fail(&error(message).with_note(PUY_MIRROR_NOTE), opts);
        }
    };
    let shown = dir_of(&done.version, target).map_or_else(String::new, |(s, _)| s);
    done.add(&format!("puy `{version}`"), target, &shown, fetched, opts);
    done.report(opts)
}

fn fail(d: &Diagnostic, opts: &Options) -> u8 {
    crate::output::emit_standalone_with_notes(d, opts);
    1
}

/// What `puy toolchain install` installed, or found there.
struct Installed {
    version: String,
    /// The objects of `targets` in the JSON
    targets: Vec<String>,
}

impl Installed {
    /// Adds `what`, for `target` in the directory `shown`.
    fn add(&mut self, what: &str, target: &str, shown: &str, fetched: bool, opts: &Options) {
        if opts.format == Format::Text {
            if fetched {
                eprintln!("installed {what} in `{shown}`");
            } else {
                eprintln!("{what} is already in `{shown}`");
            }
        }
        self.targets.push(format!(
            "{{\"target\":{},\"path\":{},\"fetched\":{fetched}}}",
            json_string(target),
            json_string(shown)
        ));
    }

    /// Writes the JSON of the command; the exit code.
    fn report(&self, opts: &Options) -> u8 {
        if opts.format == Format::Json {
            println!(
                "{{\"schema\":\"puy.toolchain/1\",\"command\":\"install\",\"version\":{},\"targets\":[{}]}}",
                json_string(&self.version),
                self.targets.join(",")
            );
        }
        0
    }
}

/// The toolchains of `PUY_HOME`, as given and absolute. Without a home directory, says so.
fn toolchains() -> Option<(String, PathBuf)> {
    let (Some(given), Some(home)) = (
        crate::config::puy_home_as_given(),
        crate::config::puy_home(),
    ) else {
        eprintln!(
            "error: the toolchains have no directory: there is no home directory\n  = note: set `PUY_HOME` to the directory of the files of puy"
        );
        return None;
    };
    Some((
        crate::deps::join(&given.to_string_lossy(), "toolchains"),
        home.join("toolchains"),
    ))
}

/// The folders of versions in `toolchains`, newest first, by their names.
fn folders(toolchains: &Path) -> Vec<(Version, String)> {
    let Ok(entries) = std::fs::read_dir(toolchains) else {
        return Vec::new();
    };
    let mut folders: Vec<(Version, String)> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|name| toolchains.join(name).is_dir())
        .filter_map(|name| Some((Version::parse(&name)?, name)))
        .collect();
    folders.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    folders
}

/// A version `puy toolchain list` shows.
struct Listed {
    name: String,
    /// Its `puy` for this computer is there
    puy: bool,
    /// The targets whose runtime is there, in the order of [`RELEASE_TARGETS`]
    targets: Vec<&'static str>,
}

/// The versions at hand, newest first: this one, and those with a `puy` or a runtime in
/// `toolchains`.
fn listed(toolchains: &Path) -> Vec<Listed> {
    let mut folders = folders(toolchains);
    if !folders.iter().any(|(_, name)| name == puy_core::VERSION) {
        let current = Version::current();
        let at = folders.partition_point(|(v, _)| *v > current);
        folders.insert(at, (current, puy_core::VERSION.to_string()));
    }
    folders
        .into_iter()
        .map(|(_, name)| {
            let dir = toolchains.join(&name);
            let has_puy = |target| dir.join(target).join(Kind::Puy.mark(target)).is_file();
            Listed {
                puy: name == puy_core::VERSION || host().is_ok_and(has_puy),
                targets: RELEASE_TARGETS
                    .iter()
                    .copied()
                    .filter(|t| installed(&dir.join(t), t))
                    .collect(),
                name,
            }
        })
        .filter(|v| v.puy || !v.targets.is_empty())
        .collect()
}

/// What the commands about the project around the working directory run with
/// (`docs/spec/build.md` 8.8).
pub enum Chosen {
    /// This version, which `by` asks for (`None`: nothing does, and it is this puy)
    Version {
        version: Version,
        by: Option<String>,
    },
    /// The newest release, which `by` asks for: it is not looked up
    #[cfg_attr(
        target_os = "wasi",
        expect(dead_code, reason = "of the switching, which WASI has not")
    )]
    Latest { by: String },
    /// This puy, a development build, whatever the project asks for
    #[cfg_attr(
        target_os = "wasi",
        expect(dead_code, reason = "of the switching, which WASI has not")
    )]
    Development,
}

#[cfg(not(target_os = "wasi"))]
use crate::switch::chosen_here;

/// On WASI, `puy` hands no command over.
#[cfg(target_os = "wasi")]
fn chosen_here() -> Result<Chosen, u8> {
    Ok(Chosen::Version {
        version: Version::current(),
        by: None,
    })
}

impl Chosen {
    /// The version, what asks for it, and whether its `puy` is one of `versions`.
    fn parts(&self, versions: &[Listed]) -> (Option<String>, Option<&str>, Option<bool>) {
        let current = Version::current();
        let (version, by) = match self {
            Chosen::Version { version, by } => (version, by.as_deref()),
            Chosen::Latest { by } => return (None, Some(by), None),
            Chosen::Development => (&current, None),
        };
        let name = version.to_string();
        let at_hand = *version == current || versions.iter().any(|v| v.puy && v.name == name);
        (Some(name), by, Some(at_hand))
    }

    /// The line of `puy toolchain list`.
    fn text(&self, versions: &[Listed]) -> String {
        let (version, by, at_hand) = self.parts(versions);
        let why = match (self, by) {
            (Chosen::Development, _) => "this puy, a development build".to_string(),
            (_, Some(by)) => format!("required by `{by}`"),
            (_, None) => "this puy".to_string(),
        };
        let state = match at_hand {
            None => ", not looked up",
            Some(false) => ", not installed",
            Some(true) => "",
        };
        let version = version.unwrap_or_else(|| "latest".to_string());
        format!("chosen here: {version} ({why}){state}")
    }

    /// The value of `chosen` in the JSON of `puy toolchain list`.
    fn json(&self, versions: &[Listed]) -> String {
        let (version, by, at_hand) = self.parts(versions);
        let text = |t: Option<&str>| t.map_or_else(|| "null".to_string(), json_string);
        format!(
            "{{\"version\":{},\"by\":{},\"installed\":{}}}",
            text(version.as_deref()),
            text(by),
            at_hand.map_or_else(|| "null".to_string(), |there| there.to_string())
        )
    }
}

fn list(opts: &Options) -> u8 {
    let Some((shown, dir)) = toolchains() else {
        return 1;
    };
    let chosen = match chosen_here() {
        Ok(chosen) => chosen,
        Err(code) => return code,
    };
    let versions = listed(&dir);
    match opts.format {
        Format::Json => {
            let list: Vec<String> = versions
                .iter()
                .map(|v| {
                    let targets: Vec<String> = v.targets.iter().map(|t| json_string(t)).collect();
                    format!(
                        "{{\"version\":{},\"current\":{},\"puy\":{},\"targets\":[{}]}}",
                        json_string(&v.name),
                        v.name == puy_core::VERSION,
                        v.puy,
                        targets.join(",")
                    )
                })
                .collect();
            println!(
                "{{\"schema\":\"puy.toolchain/1\",\"command\":\"list\",\"toolchains\":{},\"versions\":[{}],\"chosen\":{}}}",
                json_string(&shown),
                list.join(","),
                chosen.json(&versions)
            );
        }
        Format::Text => {
            println!("toolchains `{shown}`");
            for v in &versions {
                let current = if v.name == puy_core::VERSION {
                    " (this puy)"
                } else {
                    ""
                };
                let puy = if v.puy { "puy" } else { "no puy" };
                let has: Vec<&str> = [puy].into_iter().chain(v.targets.iter().copied()).collect();
                println!("  {}{current}: {}", v.name, has.join(", "));
            }
            println!("{}", chosen.text(&versions));
        }
    }
    0
}

/// The internal environment variable with the version of the `puy` the user started, for the one it
/// handed the command over to, and what that one starts (`docs/spec/build.md` 8.8).
pub const ENTRY: &str = "PUY_ENTRY_VERSION";

/// The puy `version` is of, when its folder is not to be removed: this one, or the one the user
/// started, which may have handed the command over to this one.
fn in_use(version: &Version) -> Option<&'static str> {
    if *version == Version::current() {
        return Some("this puy");
    }
    let entry = Version::parse(&std::env::var(ENTRY).ok()?)?;
    (*version == entry).then_some("the puy that started this one")
}

/// Removes `versions`, or nothing when one of them cannot be.
fn remove(versions: &[Version], opts: &Options) -> u8 {
    let Some((shown, dir)) = toolchains() else {
        return 1;
    };
    let there = folders(&dir);
    let mut names: Vec<String> = Vec::new();
    let mut code = 0;
    for version in versions {
        let name = version.to_string();
        if names.contains(&name) {
            continue;
        }
        if let Some(puy) = in_use(version) {
            let message =
                format!("cannot remove `{name}` from `{shown}`: it is the version of {puy}");
            code = fail(&error(message), opts);
        } else if !there.iter().any(|(_, n)| *n == name) {
            let at_hand: Vec<String> = there.iter().map(|(_, n)| format!("`{n}`")).collect();
            let at_hand = if at_hand.is_empty() {
                "no version is there".to_string()
            } else {
                format!("the versions there are {}", at_hand.join(", "))
            };
            let message = format!("cannot remove `{name}` from `{shown}`: it is not there");
            code = fail(&error(message).with_note(at_hand), opts);
        }
        names.push(name);
    }
    if code != 0 {
        return code;
    }
    Removed::new("remove", shown, dir).remove(&names, |_| true, opts)
}

/// Removes the versions not used for `days` days, but for those [`in_use`].
fn prune(days: u64, opts: &Options) -> u8 {
    let Some((shown, dir)) = toolchains() else {
        return 1;
    };
    let now = SystemTime::now();
    let folder_of = dir.clone();
    let old = |name: &str| {
        let time = |path: PathBuf| std::fs::metadata(path).and_then(|m| m.modified());
        let folder = folder_of.join(name);
        time(folder.join(LAST_USED))
            .or_else(|_| time(folder))
            .is_ok_and(|t| crate::cache::age(t, now) >= crate::cache::days_of(days))
    };
    let names: Vec<String> = folders(&dir)
        .into_iter()
        .filter(|(version, _)| in_use(version).is_none())
        .map(|(_, name)| name)
        .filter(|name| old(name))
        .collect();
    if names.is_empty() && opts.format == Format::Text {
        eprintln!("no version in `{shown}` has been unused for {days} days");
    }
    Removed::new("prune", shown, dir).remove(&names, old, opts)
}

/// What `puy toolchain remove` and `prune` removed.
struct Removed {
    command: &'static str,
    /// The toolchains as given and absolute
    shown: String,
    dir: PathBuf,
}

impl Removed {
    fn new(command: &'static str, shown: String, dir: PathBuf) -> Removed {
        Removed {
            command,
            shown,
            dir,
        }
    }

    /// Removes the folders `names`, and reports each; the exit code. One that is not `unwanted` any
    /// more when its turn comes, as another puy uses it by then, stays.
    fn remove(&self, names: &[String], unwanted: impl Fn(&str) -> bool, opts: &Options) -> u8 {
        self.sweep();
        let mut code = 0;
        let mut removed: Vec<String> = Vec::new();
        for name in names {
            let folder = self.dir.join(name);
            if !unwanted(name) {
                continue;
            }
            let removal = remove_folder(&folder, name);
            if let Err(e) = &removal {
                let mut d = error(format!(
                    "cannot remove `{name}` from `{}`: {}",
                    self.shown,
                    puy_host::HostError::from_io(e).fixed_text()
                ));
                if cfg!(windows) {
                    d = d.with_note(
                        "Windows does not move a folder with an open file: end what uses it, and \
                         try again",
                    );
                }
                code = fail(&d, opts);
            }
            let Ok((bytes, whole)) = removal else {
                continue;
            };
            if opts.format == Format::Text {
                eprintln!(
                    "removed `{name}` ({}) from `{}`",
                    crate::cache::shown_bytes(bytes),
                    self.shown
                );
                if !whole {
                    eprintln!(
                        "  = note: files of `{name}` that are in use stay until the next \
                         `puy toolchain remove` or `prune`"
                    );
                }
            }
            removed.push(format!(
                "{{\"version\":{},\"bytes\":{bytes}}}",
                json_string(name)
            ));
        }
        if opts.format == Format::Json {
            println!(
                "{{\"schema\":\"puy.toolchain/1\",\"command\":\"{}\",\"toolchains\":{},\"removed\":[{}]}}",
                self.command,
                json_string(&self.shown),
                removed.join(",")
            );
        }
        code
    }

    /// Removes what an earlier removal left ([`remove_folder`]).
    fn sweep(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name();
            let left = name.to_str().and_then(|n| n.strip_prefix('.'));
            if left.is_some_and(crate::cache::is_removed_name) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// Removes the folder of the version `name`, and gives the bytes removed, and whether that is all of it: renamed first, so that no puy finds half of a version
/// under its name. What cannot be removed under the new name, which is no version's, is left for a
/// later removal.
fn remove_folder(folder: &Path, name: &str) -> std::io::Result<(u64, bool)> {
    let gone = folder.with_file_name(format!(".{}", crate::cache::removed_name(name)));
    rename(folder, &gone)?;
    let bytes = crate::cache::size(&gone);
    // On Windows, the file of a program that runs can be moved, but not removed
    if std::fs::remove_dir_all(&gone).is_ok() {
        return Ok((bytes, true));
    }
    let left = crate::cache::size(&gone);
    Ok((bytes.saturating_sub(left), !gone.exists()))
}

#[cfg(test)]
mod tests {
    use super::{Kind, archive_files, described_target, latest_in, make_folders, sum_of};

    // The archives of the runtimes that load libraries also hold a `puy`, and the loader of musl.
    #[test]
    fn files_of_the_archives() {
        let common = ["puy-runtime", "puy-stub", "describe.json"];
        assert_eq!(archive_files("linux-x64"), common);
        assert_eq!(
            archive_files("linux-x64-gnu"),
            [&common[..], &["puy"]].concat()
        );
        assert_eq!(
            archive_files("linux-arm64-musl"),
            [&common[..], &["puy", "ld-musl.so"]].concat()
        );
        assert_eq!(archive_files("windows-x64")[0], "puy-runtime.exe");
    }

    // The folders of a file are made, but not the directory they are in: one that was removed while an
    // archive was written into it does not come back with a part of the files.
    #[test]
    fn folders_of_a_file() {
        let dir = std::env::temp_dir().join(format!("puy-make-folders-{}", std::process::id()));
        assert!(make_folders(&dir, "a/b/file").is_err());
        assert!(!dir.exists());
        std::fs::create_dir(&dir).expect("a new directory");
        for file in ["a/b/file", "a/c/file", "file"] {
            assert_eq!(make_folders(&dir, file), Ok(()), "{file}");
        }
        assert!(dir.join("a/b").is_dir() && dir.join("a/c").is_dir());
        std::fs::remove_dir_all(&dir).expect("remove the directory");
    }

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

    // The archives of whole releases are named and packed as the releases make them, and those of
    // the runtimes are `.tar.gz` on every target.
    #[test]
    fn names_of_the_archives() {
        for (kind, target, expected) in [
            (Kind::Puy, "linux-x64", ("puy-0.4.0-linux-x64", ".tar.gz")),
            (Kind::Puy, "windows-x64", ("puy-0.4.0-windows-x64", ".zip")),
            (
                Kind::Runtime,
                "windows-x64",
                ("puy-runtime-0.4.0-windows-x64", ".tar.gz"),
            ),
        ] {
            let (folder, suffix) = kind.folder("0.4.0", target);
            assert_eq!((folder.as_str(), suffix), expected);
        }
    }

    // The latest version is that of the archive of a whole release for the target.
    #[test]
    fn latest_version_by_the_archives() {
        let sums = "0  puy-runtime-0.5.0-linux-x64.tar.gz\n0  puy-0.5.0-linux-arm64.tar.gz\n\
                    0  puy-0.5.0-rc.1-linux-x64.tar.gz\n0 *puy-0.5.0-windows-x64.zip\n\
                    0  puy-../x-macos-x64.tar.gz\n";
        let latest = |target| latest_in(sums, target).map(|v| v.to_string());
        assert_eq!(latest("linux-x64").as_deref(), Some("0.5.0-rc.1"));
        assert_eq!(latest("linux-arm64").as_deref(), Some("0.5.0"));
        assert_eq!(latest("windows-x64").as_deref(), Some("0.5.0"));
        assert_eq!(latest("macos-x64"), None);
        assert_eq!(latest("macos-arm64"), None);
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
