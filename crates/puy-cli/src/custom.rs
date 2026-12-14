//! The custom `puy` and runtime of an application with native extensions (`docs/spec/build.md`
//! 6): `puy` makes a Cargo project that registers the extension crates of `[extensions]`, builds
//! it with Cargo into the cache, and hands what is asked to the custom `puy` it built.
//!
//! The project is in `extensions/<key of the project>/` of the cache, and Cargo's `target` is
//! shared by every project of a version of puy (`cargo-target/<version>/`). An artifact is built
//! again only when what it was built from changed: the files puy writes, the lock file, and the
//! local files Cargo read last time (its dep-info file lists them).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};

use crate::args::{Command as Cmd, Format, Options, Parsed};
use crate::extensions::LOCK_FILE;
use crate::manifest::{ExtensionCrate, ExtensionSource, GitRef};

/// The environment variable that marks a `puy` a custom one started (`docs/spec/build.md` 6.4):
/// its value is the path of the custom `puy`, which does not hand the command over again. Another
/// `puy` that a program starts with this environment still hands its command over.
pub const DELEGATED: &str = "PUY_DELEGATED";

/// The environment variable naming the folder of the sources of puy, for a development build
/// (`docs/spec/build.md` 6.2).
pub const SOURCE_DIR: &str = "PUY_SOURCE_DIR";

/// The Cargo profile of the custom `puy`: optimized, without LTO, built quickly again.
const DEV_PROFILE: &str = "puy-dev";

/// Hands the command to the custom `puy` of the project when it has extension crates
/// (`docs/spec/build.md` 6.4), building it (and the custom runtime for `puy build`) first. The
/// exit code, or `None` when this `puy` does the command itself.
pub fn delegate(parsed: &Parsed) -> Option<u8> {
    if is_delegated() {
        return None;
    }
    let opts = &parsed.options;
    let (path, runtime, compress) = match &parsed.command {
        Cmd::Run { source, .. } | Cmd::Check { source, .. } => (source_path(source), false, false),
        Cmd::Fix { file } => (file.as_str(), false, false),
        Cmd::Test(_) | Cmd::Extensions => ("<eval>", false, false),
        Cmd::Build(args) => {
            let path = match &args.what {
                Some(what) if what.ends_with(".pas") => what.as_str(),
                _ => "<eval>",
            };
            (path, !args.bytecode, args.compress && !args.bytecode)
        }
        _ => return None,
    };
    let (root, crates) = crate::manifest::project_extensions(path)?;
    let project = Project::new(root, crates);
    let built = project.and_then(|p| {
        let puy = p.ensure(Artifact::Puy, opts)?;
        if runtime {
            p.ensure(Artifact::Runtime, opts)?;
        }
        if compress {
            copy_stub(&puy)?;
        }
        p.write_lock(opts)?;
        Ok(puy)
    });
    Some(match built {
        Ok(puy) => hand_over(&puy, opts),
        Err(d) => {
            crate::output::emit_standalone_with_notes(&d, opts);
            1
        }
    })
}

/// Whether this `puy` is the custom one that `PUY_DELEGATED` names.
fn is_delegated() -> bool {
    let Some(named) = std::env::var_os(DELEGATED).filter(|v| !v.is_empty()) else {
        return false;
    };
    let canonical = |p: &Path| std::fs::canonicalize(p).ok();
    match std::env::current_exe() {
        Ok(exe) => canonical(&exe).is_some_and(|e| Some(e) == canonical(Path::new(&named))),
        Err(_) => false,
    }
}

/// The path `manifest::find_manifest` takes for a source.
fn source_path(source: &crate::Source) -> &str {
    match source {
        crate::Source::File(f) => f,
        crate::Source::Stdin => "<stdin>",
        crate::Source::Eval(_) => "<eval>",
    }
}

/// E2515 with `message`.
fn error(message: String) -> Diagnostic {
    Diagnostic::new(Code::E(2515), Severity::Error, message, Stage::Driver)
}

/// `Err` of `d`.
fn fail<T>(d: Diagnostic) -> Result<T, Box<Diagnostic>> {
    Err(Box::new(d))
}

/// The fixed text of an I/O error (`docs/spec/diagnostics.md` 10.5).
fn io_text(e: &std::io::Error) -> String {
    puy_host::HostError::from_io(e).fixed_text().to_string()
}

/// Runs the custom `puy` at `puy` with the arguments, environment and working directory of this
/// one; its exit code.
fn hand_over(puy: &Path, opts: &Options) -> u8 {
    let mut command = Command::new(puy);
    command
        .args(std::env::args_os().skip(1))
        .env(DELEGATED, puy);
    let failed = |e: std::io::Error| {
        let d = error(format!(
            "cannot run the custom puy `{}`: {}",
            puy.display(),
            io_text(&e)
        ));
        crate::output::emit_standalone_with_notes(&d, opts);
        1
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Returns only when it cannot run
        failed(command.exec())
    }
    #[cfg(not(unix))]
    match command.status() {
        // The low byte, as a Unix shell sees it
        Ok(status) => status.code().map_or(101, |c| (c & 0xff) as u8),
        Err(e) => failed(e),
    }
}

/// Where the crates of puy come from in the Cargo project.
enum PuySource {
    /// crates.io, at this version
    Registry,
    /// The folder of the sources of puy (`PUY_SOURCE_DIR`)
    Dir(PathBuf),
}

/// Whether this `puy` was built from a working tree of its repository rather than released
/// (`docs/spec/build.md` 6.2): its crates of this version on crates.io are not what it is.
fn development_build() -> bool {
    !env!("PUY_COMMIT").is_empty() && env!("PUY_PUBLISHED") != "1"
}

impl PuySource {
    fn find() -> Result<PuySource, Box<Diagnostic>> {
        match std::env::var_os(SOURCE_DIR).filter(|d| !d.is_empty()) {
            Some(dir) => {
                let dir = crate::manifest::absolute(Path::new(&dir));
                if !dir.join("crates/puy-cli/Cargo.toml").is_file() {
                    return fail(error(format!(
                        "`{SOURCE_DIR}` names `{}`, which has no sources of puy",
                        dir.display()
                    ))
                    .with_note("it is the folder of the repository of puy, with `crates/puy-cli/Cargo.toml`"));
                }
                Ok(PuySource::Dir(dir))
            }
            None if development_build() => fail(error(format!(
                "this puy is a development build, and building its extension crates needs `{SOURCE_DIR}`"
            ))
            .with_note(format!(
                "set `{SOURCE_DIR}` to the folder of the sources this puy was built from; \
                 a released puy takes its crates from crates.io"
            ))),
            None => Ok(PuySource::Registry),
        }
    }

    /// The dependency on the crate `name` (whose folder is `dir` under `crates/`).
    fn dependency(&self, name: &str, dir: &str) -> String {
        match self {
            PuySource::Registry => format!("{name} = \"={}\"", puy_core::VERSION),
            PuySource::Dir(src) => {
                format!(
                    "{name} = {{ path = {} }}",
                    toml_string(&path_text(&src.join("crates").join(dir)))
                )
            }
        }
    }
}

/// What is built: the custom `puy` or the custom runtime.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Artifact {
    Puy,
    Runtime,
}

impl Artifact {
    /// The package of the Cargo project and its folder.
    fn package(self) -> &'static str {
        match self {
            Artifact::Puy => "puy-custom",
            Artifact::Runtime => "puy-runtime-custom",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Artifact::Puy => "puy",
            Artifact::Runtime => "runtime",
        }
    }

    /// The name of the file it is copied to: `puy build` finds the runtime next to `puy`
    /// (`docs/spec/build.md` 2.5).
    fn file(self) -> String {
        let stem = match self {
            Artifact::Puy => "puy",
            Artifact::Runtime => "puy-runtime",
        };
        format!("{stem}{}", std::env::consts::EXE_SUFFIX)
    }

    /// The Cargo profile and the folder of `target` it builds into.
    fn profile(self) -> &'static str {
        match self {
            Artifact::Puy => DEV_PROFILE,
            Artifact::Runtime => "release",
        }
    }

    /// The crate of puy its `main` calls, as a Rust name, and its package and folder.
    fn library(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Artifact::Puy => ("puy", "puy", "puy-cli"),
            Artifact::Runtime => ("puy_runtime", "puy-runtime", "puy-runtime"),
        }
    }

    /// What is shown while it is built.
    fn shown(self) -> &'static str {
        match self {
            Artifact::Puy => "the custom puy",
            Artifact::Runtime => "the custom runtime",
        }
    }
}

/// The Cargo project of an application's extension crates.
struct Project {
    /// The root of the application (absolute): the paths of the crates are from it
    root: PathBuf,
    crates: Vec<ExtensionCrate>,
    source: PuySource,
    /// The key of the project: the first 16 hexadecimal digits of the SHA-256 of `root`
    key: String,
    /// The folder of the project in the cache
    dir: PathBuf,
    /// Cargo's `target`, shared by the projects of this version
    target: PathBuf,
}

impl Project {
    fn new(root: PathBuf, crates: Vec<ExtensionCrate>) -> Result<Project, Box<Diagnostic>> {
        let source = PuySource::find()?;
        let Some(cache) = crate::cache::dir() else {
            return fail(
                error("cannot build the extension crates: there is no home directory".to_string())
                    .with_note("set `PUY_HOME` to the directory for the cache of puy"),
            );
        };
        let key = crate::archive::sha256_hex(path_text(&root).as_bytes())[..16].to_string();
        Ok(Project {
            dir: cache.join("extensions").join(&key),
            target: cache.join("cargo-target").join(puy_core::VERSION),
            root,
            crates,
            source,
            key,
        })
    }

    /// The custom `puy` or runtime, built when what it is built from changed (or always with
    /// `--rebuild-extensions`).
    fn ensure(&self, artifact: Artifact, opts: &Options) -> Result<PathBuf, Box<Diagnostic>> {
        let written = self.write_project(opts)?;
        let out = self.dir.join("bin").join(artifact.file());
        let state = self.dir.join(format!("{}.state", artifact.folder()));
        let key = self.key_of(artifact, &written);
        crate::cache::touch_dir(&self.dir);
        crate::cache::touch_dir(&self.target);
        if !opts.rebuild_extensions && out.is_file() && up_to_date(&state, &key) {
            return Ok(out);
        }
        let bin = self.bin(artifact);
        let deps = self
            .target
            .join(artifact.profile())
            .join(format!("{bin}.d"));
        build_recorded(&state, &deps, &self.target, &self.dir, || {
            self.cargo_build(artifact, opts)?;
            let built = self
                .target
                .join(artifact.profile())
                .join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
            let copied = std::fs::create_dir_all(out.parent().expect("in `bin/`"))
                .and_then(|()| copy_executable(&built, &out));
            if let Err(e) = copied {
                return fail(error(format!(
                    "cannot write `{}`: {}",
                    out.display(),
                    io_text(&e)
                )));
            }
            // The key with the lock file Cargo may have written
            Ok(self.key_of(artifact, &self.read_written()))
        })?;
        Ok(out)
    }

    /// The name of the executable of `artifact` in Cargo's `target` (one per project, since
    /// `target` is shared).
    fn bin(&self, artifact: Artifact) -> String {
        format!(
            "{}-{}",
            artifact
                .file()
                .trim_end_matches(std::env::consts::EXE_SUFFIX),
            self.key
        )
    }

    /// Writes the files of the Cargo project that changed, and the lock file of the application
    /// as Cargo's. What was written: the files with their contents.
    fn write_project(&self, opts: &Options) -> Result<Vec<(String, Vec<u8>)>, Box<Diagnostic>> {
        let mut files = vec![("Cargo.toml".to_string(), self.workspace_toml().into_bytes())];
        for artifact in [Artifact::Puy, Artifact::Runtime] {
            let folder = artifact.folder();
            files.push((
                format!("{folder}/Cargo.toml"),
                self.package_toml(artifact).into_bytes(),
            ));
            files.push((
                format!("{folder}/main.rs"),
                self.main_rs(artifact).into_bytes(),
            ));
            files.push((
                format!("{folder}/build.rs"),
                build_rs(artifact).as_bytes().to_vec(),
            ));
        }
        for (name, bytes) in &files {
            write_if_changed(&self.dir.join(name), bytes)?;
        }
        let lock = self.root.join(LOCK_FILE);
        let cargo_lock = self.dir.join("Cargo.lock");
        match std::fs::read(&lock) {
            Ok(bytes) => write_if_changed(&cargo_lock, &bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if opts.locked {
                    return fail(error(format!(
                        "there is no `{LOCK_FILE}`, but `--locked` was given"
                    )));
                }
                // Resolved anew, as the application has no lock file: from the versions the
                // sources of puy are tested with, when it is built from them
                match &self.source {
                    PuySource::Dir(src) if src.join("Cargo.lock").is_file() => {
                        let bytes = std::fs::read(src.join("Cargo.lock")).map_err(|e| {
                            Box::new(error(format!(
                                "cannot read `{}`: {}",
                                src.join("Cargo.lock").display(),
                                io_text(&e)
                            )))
                        })?;
                        write_if_changed(&cargo_lock, &bytes)?;
                    }
                    _ => {
                        let _ = std::fs::remove_file(&cargo_lock);
                    }
                }
            }
            Err(e) => {
                return fail(error(format!(
                    "cannot read `{}`: {}",
                    lock.display(),
                    io_text(&e)
                )));
            }
        }
        Ok(self.read_written())
    }

    /// The files of the project as they are now, with Cargo's lock file.
    fn read_written(&self) -> Vec<(String, Vec<u8>)> {
        let mut names = vec!["Cargo.toml".to_string(), "Cargo.lock".to_string()];
        for artifact in [Artifact::Puy, Artifact::Runtime] {
            for file in ["Cargo.toml", "main.rs", "build.rs"] {
                names.push(format!("{}/{file}", artifact.folder()));
            }
        }
        names
            .into_iter()
            .map(|n| {
                let bytes = std::fs::read(self.dir.join(&n)).unwrap_or_default();
                (n, bytes)
            })
            .collect()
    }

    /// Copies Cargo's lock file to the root of the application when it changed.
    fn write_lock(&self, opts: &Options) -> Result<(), Box<Diagnostic>> {
        let Ok(bytes) = std::fs::read(self.dir.join("Cargo.lock")) else {
            return Ok(());
        };
        if opts.locked {
            return Ok(());
        }
        write_if_changed(&self.root.join(LOCK_FILE), &bytes)
    }

    /// The key of `artifact` without the local files: this puy, the target, and the files of the
    /// project.
    fn key_of(&self, artifact: Artifact, written: &[(String, Vec<u8>)]) -> String {
        let mut text = format!(
            "puy {}\ncommit {} {}\ntarget {}\nartifact {}\n",
            puy_core::VERSION,
            env!("PUY_COMMIT"),
            env!("PUY_DIRTY"),
            puy_host::runtime_target(),
            artifact.folder()
        );
        for (name, bytes) in written {
            text.push_str(&format!("{name} {}\n", crate::archive::sha256_hex(bytes)));
        }
        crate::archive::sha256_hex(text.as_bytes())
    }

    /// The `Cargo.toml` of the workspace: its members, the profiles, and the crate `puy-ext` of
    /// the sources for the extension crates that take it from crates.io.
    fn workspace_toml(&self) -> String {
        let mut s = format!(
            "# Written by puy for the extension crates of `{}` (docs/spec/build.md 6.2).\n\
             # puy writes it again: do not change it.\n\
             [workspace]\n\
             members = [\"puy\", \"runtime\"]\n\
             resolver = \"2\"\n\
             \n\
             [profile.release]\n\
             panic = \"abort\"\n\
             lto = true\n\
             codegen-units = 1\n\
             \n\
             [profile.release.package.libsqlite3-sys]\n\
             opt-level = 2\n\
             \n\
             [profile.{DEV_PROFILE}]\n\
             inherits = \"release\"\n\
             lto = false\n\
             codegen-units = 16\n\
             incremental = true\n",
            path_text(&self.root)
        );
        if let PuySource::Dir(_) = self.source {
            s.push_str("\n[patch.crates-io]\n");
            s.push_str(&self.source.dependency("puy-ext", "puy-ext"));
            s.push('\n');
        }
        s
    }

    /// The `Cargo.toml` of the package of `artifact`.
    fn package_toml(&self, artifact: Artifact) -> String {
        let (_, package, dir) = artifact.library();
        let mut s = format!(
            "# Written by puy (docs/spec/build.md 6.2).\n\
             [package]\n\
             name = \"{}\"\n\
             version = \"0.0.0\"\n\
             edition = \"2024\"\n\
             publish = false\n\
             \n\
             [[bin]]\n\
             name = \"{}\"\n\
             path = \"main.rs\"\n\
             \n\
             [dependencies]\n\
             {}\n",
            artifact.package(),
            self.bin(artifact),
            self.source.dependency(package, dir),
        );
        for c in &self.crates {
            s.push_str(&self.crate_dependency(c));
            s.push('\n');
        }
        s.push_str("\n[build-dependencies]\n");
        s.push_str(&self.source.dependency("puy-host", "puy-host"));
        s.push('\n');
        s
    }

    /// The dependency of `[extensions]` as Cargo writes it, its path made absolute.
    fn crate_dependency(&self, c: &ExtensionCrate) -> String {
        let mut keys = Vec::new();
        if let Some(v) = &c.version {
            keys.push(format!("version = {}", toml_string(v)));
        }
        match &c.source {
            ExtensionSource::Registry => {}
            ExtensionSource::Path(p) => {
                let path = crate::manifest::absolute(&self.root.join(p));
                keys.push(format!("path = {}", toml_string(&path_text(&path))));
            }
            ExtensionSource::Git { url, reference } => {
                keys.push(format!("git = {}", toml_string(url)));
                match reference {
                    GitRef::Head => {}
                    GitRef::Tag(t) => keys.push(format!("tag = {}", toml_string(t))),
                    GitRef::Rev(r) => keys.push(format!("rev = {}", toml_string(r))),
                    GitRef::Branch(b) => keys.push(format!("branch = {}", toml_string(b))),
                }
            }
        }
        if !c.features.is_empty() {
            let features: Vec<String> = c.features.iter().map(|f| toml_string(f)).collect();
            keys.push(format!("features = [{}]", features.join(", ")));
        }
        format!("{} = {{ {} }}", toml_string(&c.name), keys.join(", "))
    }

    /// The `main.rs` of `artifact`: the extensions of each crate after the standard library's.
    fn main_rs(&self, artifact: Artifact) -> String {
        let (lib, _, _) = artifact.library();
        let mut crates = String::new();
        for c in &self.crates {
            crates.push_str(&format!(
                "        {lib}::NativeCrate {{\n            name: {},\n            extensions: ::{}::extensions(),\n        }},\n",
                rust_string(&c.name),
                c.name.replace('-', "_")
            ));
        }
        format!(
            "// Written by puy (docs/spec/build.md 6.3).\n\
             \n\
             #[global_allocator]\n\
             static ALLOC: {lib}::CountingAlloc = {lib}::CountingAlloc;\n\
             \n\
             fn main() -> std::process::ExitCode {{\n    \
                 {lib}::main_with(vec![\n{crates}    ])\n\
             }}\n"
        )
    }

    /// Runs `cargo build` for `artifact`: its output goes to stderr, or is kept for the error with
    /// `--format json`.
    fn cargo_build(&self, artifact: Artifact, opts: &Options) -> Result<(), Box<Diagnostic>> {
        let cargo = std::env::var_os("CARGO")
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "cargo".into());
        let mut command = Command::new(&cargo);
        command
            .arg("build")
            .arg("--manifest-path")
            .arg(self.dir.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&self.target)
            .args(["-p", artifact.package(), "--profile", artifact.profile()]);
        if opts.locked {
            command.arg("--locked");
        }
        if opts.offline || crate::config::offline_by_environment() {
            command.arg("--offline");
        }
        let json = opts.format == Format::Json;
        if json {
            command.stdout(Stdio::piped()).stderr(Stdio::piped());
        } else {
            eprintln!(
                "building {} with the extension crates of this project (the first build takes a few minutes)",
                artifact.shown()
            );
            command
                .stdout(Stdio::from(std::io::stderr()))
                .stderr(Stdio::inherit());
        }
        let out = command.output().map_err(|e| {
            Box::new(if e.kind() == std::io::ErrorKind::NotFound {
                error("cannot find `cargo`: building the extension crates needs Rust".to_string())
                    .with_note(format!(
                        "install Rust {} or newer with rustup (https://rustup.rs)",
                        env!("CARGO_PKG_RUST_VERSION")
                    ))
                    .with_note(
                        "Windows also needs the C++ build tools of Visual Studio, and macOS the \
                         command line tools of Xcode",
                    )
            } else {
                error(format!(
                    "cannot run `{}`: {}",
                    Path::new(&cargo).display(),
                    io_text(&e)
                ))
            })
        })?;
        if out.status.success() {
            return Ok(());
        }
        let mut d = error(format!(
            "cannot build {} with the extension crates of this project",
            artifact.shown()
        ));
        if json {
            let text = String::from_utf8_lossy(&out.stderr);
            let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            let start = lines.len().saturating_sub(20);
            d = d.with_note(format!("Cargo said:\n{}", lines[start..].join("\n")));
        } else {
            d = d.with_note("Cargo's output is above");
        }
        fail(d)
    }
}

/// The `build.rs` of a package: links the application manifest on Windows, as the executables
/// of puy have it, and the runtime's reserved section for the program on macOS
/// (`docs/spec/build.md` 4.1), as `puy-runtime` has it.
fn build_rs(artifact: Artifact) -> &'static str {
    match artifact {
        Artifact::Puy => {
            "// Written by puy (docs/spec/build.md 6.2).\n\
             \n\
             fn main() {\n    puy_host::link_windows_manifest();\n}\n"
        }
        Artifact::Runtime => {
            "// Written by puy (docs/spec/build.md 6.2).\n\
             \n\
             fn main() {\n    puy_host::link_windows_manifest();\n    \
             puy_host::link_macos_payload_section();\n}\n"
        }
    }
}

/// A string as TOML writes it.
fn toml_string(s: &str) -> String {
    puy_core::diagnostics::json::json_string(s)
}

/// A string as Rust writes it.
fn rust_string(s: &str) -> String {
    format!("{s:?}")
}

/// A path as text, with `/` on every OS (Cargo takes both).
fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Writes `bytes` to `path` when it holds something else (its time stays when it does not
/// change).
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), Box<Diagnostic>> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    let written = match path.parent() {
        Some(dir) => std::fs::create_dir_all(dir),
        None => Ok(()),
    }
    .and_then(|()| std::fs::write(path, bytes));
    written.map_err(|e| {
        Box::new(error(format!(
            "cannot write `{}`: {}",
            path.display(),
            io_text(&e)
        )))
    })
}

/// Puts the stub of this `puy` next to the custom `puy`, where the custom `puy` looks for it
/// for `puy build --compress` (`docs/spec/build.md` 7.1). Without a stub here, the custom `puy`
/// reports that it finds none.
fn copy_stub(custom: &Path) -> Result<(), Box<Diagnostic>> {
    let file = crate::build::stub_file();
    let Some(stub) =
        crate::build::host_target().and_then(|target| crate::build::locate_tool(&file, target))
    else {
        return Ok(());
    };
    let to = custom.with_file_name(&file);
    if std::fs::read(&stub).ok() == std::fs::read(&to).ok() {
        return Ok(());
    }
    copy_executable(&stub, &to).or_else(|e| {
        fail(error(format!(
            "cannot write `{}`: {}",
            path_text(&to),
            io_text(&e)
        )))
    })
}

/// Copies the executable `from` to `to` (through a file next to it, so that a `puy` running from
/// `to` is not changed under it).
fn copy_executable(from: &Path, to: &Path) -> std::io::Result<()> {
    // One per process: two `puy` may copy at once
    let tmp = to.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::copy(from, &tmp)?;
    std::fs::rename(&tmp, to)
}

/// How long before the state was recorded a local file must have been written for its size and
/// time alone to show it unchanged. Two seconds is the tick of FAT, the coarsest file system
/// times in use, so it holds even when the state (under the cache) and the local files (under
/// the project) are on different file systems.
const RACY_WINDOW_NANOS: u128 = 2_000_000_000;

/// A local file an artifact was built from, as the state records it.
struct Input {
    path: PathBuf,
    size: u64,
    /// Its modification time in nanoseconds since the Unix epoch
    modified: u128,
    sha256: String,
}

/// The modification time in nanoseconds since the Unix epoch, `None` when it cannot be read.
fn time_nanos(m: &std::fs::Metadata) -> Option<u128> {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
}

/// The modification time as the state records it (0 when it cannot be read).
fn modified_nanos(m: &std::fs::Metadata) -> u128 {
    time_nanos(m).unwrap_or(0)
}

impl Input {
    fn read(path: PathBuf) -> Option<Input> {
        let m = std::fs::metadata(&path).ok()?;
        let bytes = std::fs::read(&path).ok()?;
        Some(Input {
            size: m.len(),
            modified: modified_nanos(&m),
            sha256: crate::archive::sha256_hex(&bytes),
            path,
        })
    }

    /// Whether the file still has what it had: by its size and time, else by its contents.
    /// `recorded_at` is when the state was recorded (the state file's modification time in
    /// nanoseconds since the Unix epoch, `None` when unknown): a file whose recorded time is not
    /// well before it is compared by its contents, as it may have been written again within the
    /// same tick of the clock without its time changing.
    fn unchanged(&self, recorded_at: Option<u128>) -> bool {
        let Ok(m) = std::fs::metadata(&self.path) else {
            return false;
        };
        let racy =
            recorded_at.is_none_or(|at| self.modified > at.saturating_sub(RACY_WINDOW_NANOS));
        if !racy && m.len() == self.size && modified_nanos(&m) == self.modified {
            return true;
        }
        std::fs::read(&self.path)
            .is_ok_and(|bytes| crate::archive::sha256_hex(&bytes) == self.sha256)
    }
}

/// The local files of the dep-info file `deps` Cargo wrote: those outside Cargo's registry and
/// Git checkouts and outside `target`.
fn local_inputs(deps: &Path, target: &Path) -> Vec<Input> {
    let Ok(text) = std::fs::read_to_string(deps) else {
        return Vec::new();
    };
    let cargo_home = std::env::var_os("CARGO_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(|| puy_host_home().map(|h| h.join(".cargo")));
    let outside: Vec<PathBuf> = cargo_home
        .iter()
        .flat_map(|h| [h.join("registry"), h.join("git")])
        .chain([target.to_path_buf()])
        .collect();
    let mut out: Vec<Input> = Vec::new();
    for line in text.lines() {
        let Some((_, list)) = line.split_once(": ") else {
            continue;
        };
        for path in dep_paths(list) {
            let path = PathBuf::from(path);
            if outside.iter().any(|o| path.starts_with(o)) || out.iter().any(|i| i.path == path) {
                continue;
            }
            if let Some(input) = Input::read(path) {
                out.push(input);
            }
        }
    }
    out
}

/// The home directory.
fn puy_host_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// The paths of the list of a dep-info line: separated by spaces, a space in a path written `\ `.
fn dep_paths(list: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = list.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&' ') => {
                current.push(' ');
                chars.next();
            }
            ' ' => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// What the state file holds while an artifact is being built: it matches no key, so an
/// interrupted build or one whose inputs changed meanwhile is built again.
const BUILDING_STATE: &str = "building\n";

/// Runs `build` (which builds the artifact and gives its key) and records the state of the
/// artifact from the dep-info file `deps` it leaves, unless a local file changed while it ran:
/// one whose contents differ from what it had before the build (as the previous dep-info file
/// lists it), or one written during the build, from shortly before it started to when it
/// ended (the state file's times when [`BUILDING_STATE`] was written before and after it). The
/// executable may have been built from what such a file had before, so the next run builds
/// again (`docs/spec/build.md` 6.5). The files under `generated` (the generated project, which
/// puy writes just before the build) are compared by their contents alone.
fn build_recorded(
    state: &Path,
    deps: &Path,
    target: &Path,
    generated: &Path,
    build: impl FnOnce() -> Result<String, Box<Diagnostic>>,
) -> Result<(), Box<Diagnostic>> {
    let before = local_inputs(deps, target);
    let started = mark_building(state);
    let key = build()?;
    let inputs = local_inputs(deps, target);
    let ended = mark_building(state);
    if settled(&inputs, &before, generated, started.zip(ended)) {
        write_state(state, &key, &inputs);
    }
    Ok(())
}

/// Writes [`BUILDING_STATE`] to the state file `state` and gives its modification time in
/// nanoseconds since the Unix epoch (`None` when it cannot be written or read).
fn mark_building(state: &Path) -> Option<u128> {
    std::fs::write(state, BUILDING_STATE)
        .ok()
        .and_then(|()| std::fs::metadata(state).ok())
        .and_then(|m| time_nanos(&m))
}

/// Whether the local files `inputs` read after a build are what the build read: none differs
/// from what it had in `before` (read before the build), and none outside `generated` was
/// written from [`RACY_WINDOW_NANOS`] before the build started to when it ended (`window`,
/// `None` when unknown). A time after the end is a clock out of step (a file unpacked from
/// another machine, a network file system), not a write during the build: such a file is
/// compared by its contents alone, else it would never be recorded.
fn settled(
    inputs: &[Input],
    before: &[Input],
    generated: &Path,
    window: Option<(u128, u128)>,
) -> bool {
    let Some((started, ended)) = window else {
        return false;
    };
    let from = started.saturating_sub(RACY_WINDOW_NANOS);
    inputs.iter().all(|i| {
        let during = i.modified > from && i.modified <= ended && !i.path.starts_with(generated);
        !during
            && before
                .iter()
                .find(|b| b.path == i.path)
                .is_none_or(|b| b.sha256 == i.sha256)
    })
}

/// Writes the state of an artifact: its key and the local files it was built from, one per line
/// (`file <sha256> <size> <time> <path>`).
fn write_state(path: &Path, key: &str, inputs: &[Input]) {
    let mut text = format!("key {key}\n");
    for i in inputs {
        // A path the line cannot hold as it is (not UTF-8, or with a line break) is not
        // recorded: it would read back as another path and build every time
        let Some(shown) = i.path.to_str().filter(|p| !p.contains('\n')) else {
            continue;
        };
        text.push_str(&format!(
            "file {} {} {} {shown}\n",
            i.sha256, i.size, i.modified
        ));
    }
    let _ = std::fs::write(path, text);
}

/// Whether the state at `path` has the key `key` and its local files are unchanged.
fn up_to_date(path: &Path, key: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let mut lines = text.lines();
    if lines.next() != Some(&format!("key {key}")) {
        return false;
    }
    let recorded_at = std::fs::metadata(path).ok().and_then(|m| time_nanos(&m));
    lines.all(|line| {
        let mut parts = line.splitn(5, ' ');
        let (Some("file"), Some(sha256), Some(size), Some(modified), Some(path)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return false;
        };
        let (Ok(size), Ok(modified)) = (size.parse(), modified.parse()) else {
            return false;
        };
        Input {
            path: PathBuf::from(path),
            size,
            modified,
            sha256: sha256.to_string(),
        }
        .unchanged(recorded_at)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // A dep-info line separates the paths by spaces and writes a space in a path as `\ `.
    #[test]
    fn dep_info_paths_with_spaces() {
        assert_eq!(
            dep_paths("/a/b.rs /c\\ d/e.rs  /f.rs"),
            vec!["/a/b.rs", "/c d/e.rs", "/f.rs"]
        );
    }

    /// Sets the modification time of `path` to `secs` seconds since the Unix epoch.
    fn set_time(path: &Path, secs: u64) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .expect("open to set the time")
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .expect("set the time");
    }

    /// Now in whole seconds since the Unix epoch.
    fn now_secs() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a time after the epoch")
            .as_secs()
    }

    /// A new empty folder for a test named `name`.
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("puy-custom-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("make the folder");
        dir
    }

    // The state of an artifact holds while its local files keep their contents, even when
    // their times change, and not after a file changes or goes; a file written within the
    // moment the state was recorded is compared by its contents even when its size and time
    // are the same (the time may not change on a coarse file system).
    #[test]
    fn state_follows_local_files() {
        let dir = test_dir("state");
        let file = dir.join("lib.rs");
        let state = dir.join("puy.state");
        let t = now_secs();
        std::fs::write(&file, "fn a() {}").expect("write");
        set_time(&file, t);
        let input = Input::read(file.clone()).expect("read the input");
        write_state(&state, "k1", &[input]);
        set_time(&state, t);
        assert!(up_to_date(&state, "k1"));
        assert!(!up_to_date(&state, "k2"));
        // The same contents again (a new time)
        std::fs::write(&file, "fn a() {}").expect("write");
        assert!(up_to_date(&state, "k1"));
        // Other contents of the same size with the recorded time
        std::fs::write(&file, "fn b() {}").expect("write");
        set_time(&file, t);
        assert!(!up_to_date(&state, "k1"));
        std::fs::remove_file(&file).expect("remove");
        assert!(!up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A file written well before the state was recorded is still taken as unchanged by its
    // size and time alone, without reading its contents.
    #[test]
    fn old_inputs_trust_size_and_time() {
        let dir = test_dir("old-inputs");
        let file = dir.join("lib.rs");
        let state = dir.join("puy.state");
        let t = now_secs();
        let old = t - 3600;
        std::fs::write(&file, "fn a() {}").expect("write");
        set_time(&file, old);
        let input = Input::read(file.clone()).expect("read the input");
        write_state(&state, "k1", &[input]);
        set_time(&state, t);
        std::fs::write(&file, "fn b() {}").expect("write");
        set_time(&file, old);
        assert!(up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder for a build test: `lib.rs` with `contents` written an hour ago, and the dep-info
    /// file listing it when `listed` (as a previous build would have left it).
    fn build_dir(name: &str, contents: &str, listed: bool) -> (PathBuf, PathBuf, PathBuf) {
        let dir = test_dir(name);
        let file = dir.join("lib.rs");
        let deps = dir.join("target").join("app.d");
        std::fs::create_dir_all(dir.join("target")).expect("make `target`");
        std::fs::write(&file, contents).expect("write");
        set_time(&file, now_secs() - 3600);
        if listed {
            write_deps(&deps, &file);
        }
        (dir, file, deps)
    }

    /// Writes the dep-info file `deps` listing `file`, as Cargo writes it after a build.
    fn write_deps(deps: &Path, file: &Path) {
        std::fs::write(deps, format!("/app: {}\n", file.display())).expect("write the dep-info");
    }

    // A build whose local files are untouched while it runs records the state.
    #[test]
    fn untouched_build_is_recorded() {
        let (dir, file, deps) = build_dir("untouched", "fn a() {}", true);
        let state = dir.join("puy.state");
        build_recorded(&state, &deps, &dir.join("target"), &dir.join("gen"), || {
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(up_to_date(&state, "k1"));
        assert!(file.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A local file rewritten while the build runs (after Cargo read it) is not recorded with
    // its new contents, even when it keeps its old size and time (as `tar` or `rsync -a`
    // leave it), so the next run builds again.
    #[test]
    fn rewrite_during_build_is_not_recorded() {
        let (dir, file, deps) = build_dir("rewrite", "fn a() {}", true);
        let state = dir.join("puy.state");
        let old = std::fs::metadata(&file)
            .expect("metadata")
            .modified()
            .expect("time");
        build_recorded(&state, &deps, &dir.join("target"), &dir.join("gen"), || {
            std::fs::write(&file, "fn b() {}").expect("write");
            std::fs::File::options()
                .write(true)
                .open(&file)
                .expect("open")
                .set_modified(old)
                .expect("set the time");
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(!up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A local file the previous build did not list (the first build, or a new dependency)
    // written while the build runs is not recorded either: its time is after the start.
    #[test]
    fn new_file_written_during_build_is_not_recorded() {
        let (dir, file, deps) = build_dir("new-file", "fn a() {}", false);
        let state = dir.join("puy.state");
        build_recorded(&state, &deps, &dir.join("target"), &dir.join("gen"), || {
            std::fs::write(&file, "fn b() {}").expect("write");
            write_deps(&deps, &file);
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(!up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A build that was not recorded because of a file written while it ran is recorded by the
    // next build once nothing changes meanwhile (Cargo's build that does nothing).
    #[test]
    fn next_build_records_after_a_skipped_one() {
        let (dir, file, deps) = build_dir("next-build", "fn a() {}", false);
        let state = dir.join("puy.state");
        let target = dir.join("target");
        build_recorded(&state, &deps, &target, &dir.join("gen"), || {
            std::fs::write(&file, "fn b() {}").expect("write");
            write_deps(&deps, &file);
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(!up_to_date(&state, "k1"));
        // The file as a save a while before the next run leaves it
        set_time(&file, now_secs() - 3600);
        build_recorded(&state, &deps, &target, &dir.join("gen"), || {
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A local file whose time is after the end of the build (a clock out of step) is not taken
    // as written during it: the build is recorded when its contents stay the same, rather
    // than never.
    #[test]
    fn future_time_is_compared_by_contents() {
        let (dir, file, deps) = build_dir("future", "fn a() {}", true);
        let state = dir.join("puy.state");
        set_time(&file, now_secs() + 3600);
        build_recorded(&state, &deps, &dir.join("target"), &dir.join("gen"), || {
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A file of the generated project, which puy writes just before the build, is compared by
    // its contents alone, so a build after it changes is recorded at once.
    #[test]
    fn generated_files_skip_the_time_check() {
        let (dir, _file, deps) = build_dir("generated", "fn a() {}", false);
        let state = dir.join("puy.state");
        let main = dir.join("gen").join("main.rs");
        std::fs::create_dir_all(dir.join("gen")).expect("make `gen`");
        std::fs::write(&main, "fn main() {}").expect("write");
        write_deps(&deps, &main);
        build_recorded(&state, &deps, &dir.join("target"), &dir.join("gen"), || {
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A failed build leaves no state that matches, though the previous one did.
    #[test]
    fn failed_build_drops_the_state() {
        let (dir, _file, deps) = build_dir("failed", "fn a() {}", true);
        let state = dir.join("puy.state");
        let target = dir.join("target");
        build_recorded(&state, &deps, &target, &dir.join("gen"), || {
            Ok("k1".to_string())
        })
        .expect("build");
        assert!(up_to_date(&state, "k1"));
        let failed = build_recorded(&state, &deps, &target, &dir.join("gen"), || {
            fail(error("no".to_string()))
        });
        assert!(failed.is_err());
        assert!(!up_to_date(&state, "k1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A crate of `[extensions]` is written as the dependency Cargo takes, its path made absolute
    // from the root and its Git reference and features kept.
    #[cfg(unix)]
    #[test]
    fn crate_dependency_rows() {
        let project = Project {
            root: PathBuf::from("/app"),
            crates: Vec::new(),
            source: PuySource::Registry,
            key: "0".repeat(16),
            dir: PathBuf::from("/cache"),
            target: PathBuf::from("/target"),
        };
        let row = |version: Option<&str>, source: ExtensionSource, features: &[&str]| {
            project.crate_dependency(&ExtensionCrate {
                name: "my-zip".to_string(),
                version: version.map(str::to_string),
                source,
                features: features.iter().map(|f| f.to_string()).collect(),
            })
        };
        assert_eq!(
            row(Some("0.3"), ExtensionSource::Registry, &[]),
            r#""my-zip" = { version = "0.3" }"#
        );
        assert_eq!(
            row(
                None,
                ExtensionSource::Path("native/../zip".into()),
                &["fast"]
            ),
            r#""my-zip" = { path = "/app/zip", features = ["fast"] }"#
        );
        assert_eq!(
            row(
                None,
                ExtensionSource::Git {
                    url: "https://example.com/z.git".into(),
                    reference: GitRef::Tag("v1".into())
                },
                &[]
            ),
            r#""my-zip" = { git = "https://example.com/z.git", tag = "v1" }"#
        );
    }
}
