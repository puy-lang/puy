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
use crate::prebuilt::link::split_target;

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
        Cmd::Doc { name } if crate::doc::names_library_unit(name) => return None,
        Cmd::Test(_) | Cmd::Extensions | Cmd::Doc { .. } => ("<eval>", false, false),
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
    // The runtime with the extension crates for `puy build`: built with Cargo for this computer,
    // or for `web` (`docs/spec/build.md` 6.4, 6.8)
    let mut runtime = runtime.then_some(Artifact::Runtime);
    if let Cmd::Build(args) = &parsed.command
        && runtime.is_some()
    {
        match args.target.as_deref() {
            // The page of `web-standalone` holds the runtime of `web` (`docs/spec/build.md` 2.10)
            Some("web" | "web-standalone") => runtime = Some(Artifact::Web),
            // A target of the releases that is not this computer's stops here, before Cargo
            // builds what would not be used
            Some(target)
                if crate::toolchain::RELEASE_TARGETS.contains(&target)
                    && crate::build::host_target() != Some(split_target(target).0) =>
            {
                let d = error(format!(
                    "cannot build for `{target}`: the custom runtime of `[extensions]` is built only for the target of this computer"
                ))
                .with_note("build on a computer of that target, or without `--target`, or for `web`");
                crate::output::emit_standalone_with_notes(&d, opts);
                return Some(1);
            }
            _ => {}
        }
    }
    let project = Project::new(root, crates);
    let built = project.and_then(|p| {
        let puy = p.ensure(Artifact::Puy, opts)?;
        if let Some(runtime) = runtime {
            p.ensure(runtime, opts)?;
        }
        // `web` takes the unpacker of its toolchain (`docs/spec/build.md` 7.5)
        if compress && runtime == Some(Artifact::Runtime) {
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
pub fn is_delegated() -> bool {
    let Some(named) = std::env::var_os(DELEGATED).filter(|v| !v.is_empty()) else {
        return false;
    };
    let canonical = |p: &Path| std::fs::canonicalize(p).ok();
    match crate::current_exe() {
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
    command.args(crate::switch::arguments()).env(DELEGATED, puy);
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

/// Whether this `puy` was built in its repository workspace without the release flag
/// (`docs/spec/build.md` 6.2): the workspace can differ from the same version on crates.io.
pub fn development_build() -> bool {
    env!("PUY_WORKSPACE") == "1" && env!("PUY_PUBLISHED") != "1"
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

/// What is built: the custom `puy`, the custom runtime, or the custom runtime of `web`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Artifact {
    Puy,
    Runtime,
    Web,
}

/// The Rust target the runtime of `web` is built for (`docs/spec/build.md` 6.8).
const WEB_TRIPLE: &str = "wasm32-unknown-unknown";

/// The flags of rustc the runtime of `web` of the releases is built with: the stack of the
/// runtime (`docs/spec/build.md` 6.8).
const WEB_STACK: &[&str] = &["-C", "link-arg=-zstack-size=16777216"];

/// A table of rustflags of `.cargo/config.toml` of the repository of puy, which Cargo does not
/// read for the generated project, so that it is passed with `--config` (`docs/spec/build.md`
/// 6.2).
struct Rustflags {
    /// The key of the table after `target.`: a Rust target, or `'cfg(…)'`
    table: &'static str,
    flags: &'static [&'static str],
    /// Whether it is for the runtime of `web`, or else for this computer's target
    web: bool,
    /// Whether the table applies to the target this `puy` was built for (the same condition as
    /// `table`): Cargo chooses the tables of `--config` by itself, but the encoded flags
    /// ([`encoded_rustflags`]) are chosen by this
    here: bool,
}

/// The tables of rustflags the executables and the runtime of `web` of the releases are built
/// with, in the order of `.cargo/config.toml` (Cargo joins every table that applies). Not
/// `wasm32-wasip2`: there is no custom runtime of `wasi` yet.
const RUSTFLAGS: &[Rustflags] = &[
    Rustflags {
        table: "x86_64-pc-windows-msvc",
        flags: &["-C", "target-feature=+crt-static"],
        web: false,
        here: cfg!(all(
            target_arch = "x86_64",
            target_os = "windows",
            target_env = "msvc"
        )),
    },
    Rustflags {
        table: "aarch64-pc-windows-msvc",
        flags: &["-C", "target-feature=+crt-static"],
        web: false,
        here: cfg!(all(
            target_arch = "aarch64",
            target_os = "windows",
            target_env = "msvc"
        )),
    },
    Rustflags {
        table: WEB_TRIPLE,
        flags: WEB_STACK,
        web: true,
        here: false,
    },
    Rustflags {
        table: "'cfg(not(target_family = \"wasm\"))'",
        flags: &["-C", "llvm-args=-align-all-functions=6"],
        web: false,
        here: cfg!(not(target_family = "wasm")),
    },
    Rustflags {
        table: "'cfg(not(any(target_family = \"wasm\", all(target_os = \"windows\", target_arch = \"aarch64\"))))'",
        flags: &[
            "-C",
            "llvm-args=-align-all-nofallthru-blocks=4",
            "-C",
            "llvm-args=-align-loops=64",
        ],
        web: false,
        here: cfg!(not(any(
            target_family = "wasm",
            all(target_os = "windows", target_arch = "aarch64")
        ))),
    },
];

/// The environment the executables and the runtime of `web` of the releases are built with
/// (`[env]` of `.cargo/config.toml` of the repository of puy, which applies to every target): the
/// options of SQLite, native and the browser's, so that the same SQL runs on every target.
const ENV: &[(&str, &str)] = &[
    (
        "LIBSQLITE3_FLAGS",
        "-USQLITE_ENABLE_LOAD_EXTENSION -DSQLITE_OMIT_LOAD_EXTENSION",
    ),
    (
        "SQLITE_WASM_RS_FLAGS",
        "-DSQLITE_DEFAULT_FOREIGN_KEYS=1 -DSQLITE_ENABLE_FTS3 -DSQLITE_ENABLE_FTS3_PARENTHESIS \
         -DSQLITE_ENABLE_STAT4 -DSQLITE_SOUNDEX -USQLITE_ENABLE_MATH_FUNCTIONS \
         -USQLITE_ENABLE_SESSION -USQLITE_ENABLE_PREUPDATE_HOOK -USQLITE_ENABLE_BYTECODE_VTAB \
         -USQLITE_ENABLE_DBPAGE_VTAB -USQLITE_ENABLE_STMTVTAB -USQLITE_ENABLE_OFFSET_SQL_FUNC \
         -USQLITE_ENABLE_UNKNOWN_SQL_FUNCTION -USQLITE_ENABLE_UNLOCK_NOTIFY -USQLITE_OMIT_DEPRECATED \
         -USQLITE_OMIT_SHARED_CACHE -USQLITE_DEFAULT_PAGE_SIZE -USQLITE_DEFAULT_CACHE_SIZE \
         -USQLITE_TEMP_STORE",
    ),
];

impl Artifact {
    const ALL: [Artifact; 3] = [Artifact::Puy, Artifact::Runtime, Artifact::Web];

    /// The package of the Cargo project and its folder.
    fn package(self) -> &'static str {
        match self {
            Artifact::Puy => "puy-custom",
            Artifact::Runtime => "puy-runtime-custom",
            Artifact::Web => "puy-runtime-web-custom",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Artifact::Puy => "puy",
            Artifact::Runtime => "runtime",
            Artifact::Web => "web",
        }
    }

    /// The path under `bin/` it is copied to: `puy build` finds the runtime next to `puy`
    /// (`docs/spec/build.md` 2.5, 6.8).
    fn file(self) -> String {
        match self {
            Artifact::Puy => format!("puy{}", std::env::consts::EXE_SUFFIX),
            Artifact::Runtime => format!("puy-runtime{}", std::env::consts::EXE_SUFFIX),
            Artifact::Web => crate::build::CUSTOM_WEB_RUNTIME.to_string(),
        }
    }

    /// The Cargo profile and the folder of `target` it builds into.
    fn profile(self) -> &'static str {
        match self {
            Artifact::Puy => DEV_PROFILE,
            Artifact::Runtime | Artifact::Web => "release",
        }
    }

    /// The Rust target it is built for (`--target`), `None` for this computer's.
    fn triple(self) -> Option<&'static str> {
        match self {
            Artifact::Web => Some(WEB_TRIPLE),
            Artifact::Puy | Artifact::Runtime => None,
        }
    }

    /// The crate of puy its `main` (`lib.rs` for `web`) calls, as a Rust name, and its package
    /// and folder.
    fn library(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Artifact::Puy => ("puy", "puy", "puy-cli"),
            Artifact::Runtime => ("puy_runtime", "puy-runtime", "puy-runtime"),
            Artifact::Web => ("puy_runtime_web", "puy-runtime-web", "puy-runtime-web"),
        }
    }

    /// The files of its package besides `Cargo.toml`, with what writes each.
    fn sources(self) -> &'static [(&'static str, SourceText)] {
        match self {
            Artifact::Puy | Artifact::Runtime => {
                &[("main.rs", main_text), ("build.rs", build_text)]
            }
            Artifact::Web => &[("lib.rs", lib_text)],
        }
    }

    /// The tables of rustflags of the releases it is built with: that of `web`, or the native
    /// ones, which Cargo applies when they match the target it builds for.
    fn rustflags(self) -> impl Iterator<Item = &'static Rustflags> {
        let web = self == Artifact::Web;
        RUSTFLAGS.iter().filter(move |t| t.web == web)
    }

    /// The flags of [`Artifact::rustflags`] that apply, as Cargo would choose them, for the
    /// encoded flags ([`encoded_rustflags`]): the native ones are chosen by the target this `puy`
    /// was built for, which is that of Cargo but where one runs under emulation.
    fn applied_rustflags(self) -> Vec<&'static str> {
        self.rustflags()
            .filter(|t| t.web || t.here)
            .flat_map(|t| t.flags.iter().copied())
            .collect()
    }

    /// What is shown while it is built.
    fn shown(self) -> &'static str {
        match self {
            Artifact::Puy => "the custom puy",
            Artifact::Runtime => "the custom runtime",
            Artifact::Web => "the custom runtime of `web`",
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
        let built_dir = match artifact.triple() {
            Some(triple) => self.target.join(triple),
            None => self.target.clone(),
        }
        .join(artifact.profile());
        let deps = built_dir.join(format!("{bin}.d"));
        build_recorded(&state, &deps, &self.target, &self.dir, || {
            self.cargo_build(artifact, opts)?;
            let built = match artifact {
                Artifact::Web => built_dir.join(format!("{bin}.wasm")),
                Artifact::Puy | Artifact::Runtime => {
                    built_dir.join(format!("{bin}{}", std::env::consts::EXE_SUFFIX))
                }
            };
            if artifact == Artifact::Web {
                check_web_imports(&built)?;
            }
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

    /// The name of the executable of `artifact` in Cargo's `target`, the name of the library of
    /// `web` (one per project, since `target` is shared).
    fn bin(&self, artifact: Artifact) -> String {
        match artifact {
            Artifact::Puy => format!("puy-{}", self.key),
            Artifact::Runtime => format!("puy-runtime-{}", self.key),
            Artifact::Web => format!("puy_runtime_web_{}", self.key),
        }
    }

    /// Writes the files of the Cargo project that changed, and the lock file of the application
    /// as Cargo's. What was written: the files with their contents.
    fn write_project(&self, opts: &Options) -> Result<Vec<(String, Vec<u8>)>, Box<Diagnostic>> {
        let mut files = vec![("Cargo.toml".to_string(), self.workspace_toml().into_bytes())];
        for artifact in Artifact::ALL {
            let folder = artifact.folder();
            files.push((
                format!("{folder}/Cargo.toml"),
                self.package_toml(artifact).into_bytes(),
            ));
            for (file, text) in artifact.sources() {
                files.push((
                    format!("{folder}/{file}"),
                    text(self, artifact).into_bytes(),
                ));
            }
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
        for artifact in Artifact::ALL {
            names.push(format!("{}/Cargo.toml", artifact.folder()));
            for (file, _) in artifact.sources() {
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
            match artifact {
                Artifact::Web => "web".to_string(),
                Artifact::Puy | Artifact::Runtime => puy_host::runtime_target(),
            },
            artifact.folder()
        );
        for (name, bytes) in written {
            text.push_str(&format!("{name} {}\n", crate::archive::sha256_hex(bytes)));
        }
        crate::archive::sha256_hex(text.as_bytes())
    }

    /// The `Cargo.toml` of the workspace: its members, the profiles (`release` as the releases
    /// are built with, which the one of the custom `puy` inherits), and the crate `puy-ext` of
    /// the sources for the extension crates that take it from crates.io.
    fn workspace_toml(&self) -> String {
        let mut s = format!(
            "# Written by puy for the extension crates of `{}` (docs/spec/build.md 6.2).\n\
             # puy writes it again: do not change it.\n\
             [workspace]\n\
             members = [\"puy\", \"runtime\", \"web\"]\n\
             resolver = \"2\"\n\
             \n\
             [profile.release]\n\
             panic = \"abort\"\n\
             lto = true\n\
             codegen-units = 1\n\
             strip = \"symbols\"\n\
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
        // The runtime of `web` is a library the glue loads (`docs/spec/build.md` 6.8)
        let target = match artifact {
            Artifact::Web => format!(
                "[lib]\n\
                 name = \"{}\"\n\
                 path = \"lib.rs\"\n\
                 crate-type = [\"cdylib\"]\n",
                self.bin(artifact)
            ),
            Artifact::Puy | Artifact::Runtime => format!(
                "[[bin]]\n\
                 name = \"{}\"\n\
                 path = \"main.rs\"\n",
                self.bin(artifact)
            ),
        };
        let mut s = format!(
            "# Written by puy (docs/spec/build.md 6.2).\n\
             [package]\n\
             name = \"{}\"\n\
             version = \"0.0.0\"\n\
             edition = \"2024\"\n\
             publish = false\n\
             \n\
             {target}\
             \n\
             [dependencies]\n\
             {}\n",
            artifact.package(),
            self.source.dependency(package, dir),
        );
        for c in &self.crates {
            s.push_str(&self.crate_dependency(c));
            s.push('\n');
        }
        if artifact
            .sources()
            .iter()
            .any(|(file, _)| *file == "build.rs")
        {
            s.push_str("\n[build-dependencies]\n");
            s.push_str(&self.source.dependency("puy-host", "puy-host"));
            s.push('\n');
        }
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

    /// The `lib.rs` of the runtime of `web`: the export `puy_init`, which the glue calls first,
    /// registers the extensions of each crate after the runtime's (`docs/spec/build.md` 6.8,
    /// `docs/spec/web.md` 3.1).
    fn lib_rs(&self) -> String {
        let mut crates = String::new();
        for c in &self.crates {
            crates.push_str(&format!(
                "        puy_runtime_web::NativeCrate {{\n            name: {},\n            extensions: ::{}::extensions(),\n        }},\n",
                rust_string(&c.name),
                c.name.replace('-', "_")
            ));
        }
        format!(
            "// Written by puy (docs/spec/build.md 6.8).\n\
             \n\
             #[unsafe(no_mangle)]\n\
             pub extern \"C\" fn puy_init() {{\n    \
                 puy_runtime_web::install_extensions(vec![\n{crates}    ]);\n\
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
        if let Some(triple) = artifact.triple() {
            command.args(["--target", triple]);
        }
        // What the releases are built with (`docs/spec/build.md` 6.2)
        command.envs(ENV.iter().copied());
        let flags = artifact.applied_rustflags();
        let env = |name: &str| std::env::var(name).ok();
        match encoded_rustflags(
            env("CARGO_ENCODED_RUSTFLAGS").as_deref(),
            env("RUSTFLAGS").as_deref(),
            &flags,
        ) {
            Some(flags) => {
                command.env("CARGO_ENCODED_RUSTFLAGS", flags);
            }
            None => {
                for t in artifact.rustflags() {
                    command.args(["--config", &rustflags_config(t)]);
                }
            }
        }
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
        if artifact == Artifact::Web {
            d = d
                .with_note(format!(
                    "the extension crates must build for `{WEB_TRIPLE}`: Rust alone, without \
                     JavaScript"
                ))
                .with_note(format!(
                    "building for `{WEB_TRIPLE}` needs its target of Rust \
                     (`rustup target add {WEB_TRIPLE}`), and clang that builds for WebAssembly \
                     with `llvm-ar` for the C code of the standard library"
                ));
        }
        fail(d)
    }
}

/// The flags of rustc when the environment has some: Cargo then takes them instead of the
/// rustflags of its settings, which would drop those of the releases. Cargo's encoded flags
/// (`CARGO_ENCODED_RUSTFLAGS`, which comes first, or `RUSTFLAGS` split at whitespace, as Cargo
/// reads them) with `releases` (the flags of [`Artifact::rustflags`]) after them; `None` when
/// neither is set.
fn encoded_rustflags(
    encoded: Option<&str>,
    plain: Option<&str>,
    releases: &[&str],
) -> Option<String> {
    let mut flags: Vec<&str> = match (encoded, plain) {
        (Some(e), _) => e.split('\x1f').filter(|f| !f.is_empty()).collect(),
        (None, Some(p)) => p.split_whitespace().collect(),
        (None, None) => return None,
    };
    flags.extend(releases);
    Some(flags.join("\x1f"))
}

/// The setting of Cargo (`--config`) of a table of rustflags.
fn rustflags_config(t: &Rustflags) -> String {
    let quoted: Vec<String> = t.flags.iter().map(|f| toml_string(f)).collect();
    format!("target.{}.rustflags=[{}]", t.table, quoted.join(", "))
}

/// The text of a source file of a package of the project.
type SourceText = fn(&Project, Artifact) -> String;

/// The `main.rs` of a package ([`Project::main_rs`]).
fn main_text(project: &Project, artifact: Artifact) -> String {
    project.main_rs(artifact)
}

/// The `lib.rs` of the runtime of `web` ([`Project::lib_rs`]).
fn lib_text(project: &Project, _: Artifact) -> String {
    project.lib_rs()
}

/// The `build.rs` of a package ([`build_rs`]).
fn build_text(_: &Project, artifact: Artifact) -> String {
    build_rs(artifact).to_string()
}

/// The `build.rs` of a package: links the application manifest on Windows, as the executables
/// of puy have it, and for the runtime its reserved section for the program on macOS
/// (`docs/spec/build.md` 4.1), as `puy-runtime` has it.
fn build_rs(artifact: Artifact) -> &'static str {
    match artifact {
        Artifact::Puy | Artifact::Web => {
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

/// Checks that the custom runtime of `web` at `path` imports only the module `puy`, which the
/// glue gives (`docs/spec/build.md` 6.8): an extension crate cannot import JavaScript.
fn check_web_imports(path: &Path) -> Result<(), Box<Diagnostic>> {
    let bytes = std::fs::read(path).map_err(|e| {
        Box::new(error(format!(
            "cannot read `{}`: {}",
            path.display(),
            io_text(&e)
        )))
    })?;
    let Some(imports) = wasm_imports(&bytes) else {
        return fail(error(format!(
            "cannot read the imports of `{}`: it is not a module of WebAssembly",
            path.display()
        )));
    };
    match imports.into_iter().find(|(module, _)| module != "puy") {
        None => Ok(()),
        Some((module, name)) => fail(
            error(format!(
                "the custom runtime of `web` imports `{name}` of `{module}`, which the glue of puy does not give"
            ))
            .with_note(
                "an extension crate for `web` is Rust alone: it cannot import JavaScript \
                 (as crates that use `wasm-bindgen` do)",
            ),
        ),
    }
}

/// The imports of the module of WebAssembly `bytes`, as (module, name), in their order. `None`
/// when it is not a module, or its import section cannot be read.
fn wasm_imports(bytes: &[u8]) -> Option<Vec<(String, String)>> {
    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
    }
    impl Reader<'_> {
        fn byte(&mut self) -> Option<u8> {
            let b = *self.bytes.get(self.at)?;
            self.at += 1;
            Some(b)
        }
        /// An unsigned LEB128 of at most 64 bits.
        fn uleb(&mut self) -> Option<u64> {
            let mut value = 0u64;
            for shift in (0..64).step_by(7) {
                let b = self.byte()?;
                value |= u64::from(b & 0x7f) << shift;
                if b & 0x80 == 0 {
                    return Some(value);
                }
            }
            None
        }
        fn take(&mut self, len: u64) -> Option<&[u8]> {
            let end = self.at.checked_add(usize::try_from(len).ok()?)?;
            let out = self.bytes.get(self.at..end)?;
            self.at = end;
            Some(out)
        }
        fn name(&mut self) -> Option<String> {
            let len = self.uleb()?;
            String::from_utf8(self.take(len)?.to_vec()).ok()
        }
        /// The limits of a table or a memory: the flags, the minimum, and the maximum when the
        /// lowest flag says there is one.
        fn limits(&mut self) -> Option<()> {
            let flags = self.byte()?;
            self.uleb()?;
            if flags & 1 != 0 {
                self.uleb()?;
            }
            Some(())
        }
    }
    let mut r = Reader { bytes, at: 0 };
    if r.take(8)? != b"\0asm\x01\0\0\0" {
        return None;
    }
    let mut imports = Vec::new();
    while r.at < bytes.len() {
        let id = r.byte()?;
        let len = r.uleb()?;
        let section = r.take(len)?;
        if id != 2 {
            continue;
        }
        let mut s = Reader {
            bytes: section,
            at: 0,
        };
        for _ in 0..s.uleb()? {
            let module = s.name()?;
            let name = s.name()?;
            match s.byte()? {
                // A function: its type
                0x00 => {
                    s.uleb()?;
                }
                // A table: its type of reference and limits
                0x01 => {
                    s.byte()?;
                    s.limits()?;
                }
                0x02 => s.limits()?,
                // A global: its type and mutability (a type of one byte: rustc writes no typed
                // reference here)
                0x03 => {
                    s.byte()?;
                    s.byte()?;
                }
                // A tag: its attribute and type
                0x04 => {
                    s.byte()?;
                    s.uleb()?;
                }
                _ => return None,
            }
            imports.push((module, name));
        }
    }
    Some(imports)
}

/// Puts the stub of this `puy` next to the custom `puy`, where the custom `puy` looks for it
/// for `puy build --compress` (`docs/spec/build.md` 7.1). Without a stub here, the custom `puy`
/// reports that it finds none.
fn copy_stub(custom: &Path) -> Result<(), Box<Diagnostic>> {
    let file = crate::build::stub_file();
    let Some(stub) = crate::build::host_target()
        .and_then(|target| crate::build::local_tool("puy-stub", target))
        .map(|found| found.path)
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
    let tmp = to.with_extension(format!("{}.tmp", crate::temporary::process_number()));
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

    /// A project of the crate `my-zip`, for the files it writes.
    fn project_with_crate() -> Project {
        Project {
            root: PathBuf::from("/app"),
            crates: vec![ExtensionCrate {
                name: "my-zip".to_string(),
                version: Some("0.3".to_string()),
                source: ExtensionSource::Registry,
                features: Vec::new(),
            }],
            source: PuySource::Registry,
            key: "0123456789abcdef".to_string(),
            dir: PathBuf::from("/cache"),
            target: PathBuf::from("/target"),
        }
    }

    // The package of the runtime of `web` is a library of its own name (Cargo's `target` is
    // shared), without a `build.rs`, whose export `puy_init` registers each crate
    // (`docs/spec/build.md` 6.8).
    #[test]
    fn web_package_registers_crates_in_puy_init() {
        let project = project_with_crate();
        assert_eq!(
            project.package_toml(Artifact::Web),
            format!(
                "# Written by puy (docs/spec/build.md 6.2).\n\
                 [package]\n\
                 name = \"puy-runtime-web-custom\"\n\
                 version = \"0.0.0\"\n\
                 edition = \"2024\"\n\
                 publish = false\n\
                 \n\
                 [lib]\n\
                 name = \"puy_runtime_web_0123456789abcdef\"\n\
                 path = \"lib.rs\"\n\
                 crate-type = [\"cdylib\"]\n\
                 \n\
                 [dependencies]\n\
                 puy-runtime-web = \"={}\"\n\
                 \"my-zip\" = {{ version = \"0.3\" }}\n",
                puy_core::VERSION
            )
        );
        assert_eq!(
            project.lib_rs(),
            "// Written by puy (docs/spec/build.md 6.8).\n\
             \n\
             #[unsafe(no_mangle)]\n\
             pub extern \"C\" fn puy_init() {\n\
             \x20   puy_runtime_web::install_extensions(vec![\n\
             \x20       puy_runtime_web::NativeCrate {\n\
             \x20           name: \"my-zip\",\n\
             \x20           extensions: ::my_zip::extensions(),\n\
             \x20       },\n\
             \x20   ]);\n\
             }\n"
        );
    }

    /// A module of WebAssembly with a type `() -> ()` and the imports `imports`: functions
    /// (module, name) and, after them, a memory of `puy`.
    fn module_with_imports(imports: &[(&str, &str)]) -> Vec<u8> {
        let mut section = vec![u8::try_from(imports.len() + 1).expect("a few imports")];
        let name = |section: &mut Vec<u8>, text: &str| {
            section.push(u8::try_from(text.len()).expect("a short name"));
            section.extend_from_slice(text.as_bytes());
        };
        for (module, field) in imports {
            name(&mut section, module);
            name(&mut section, field);
            section.extend_from_slice(&[0x00, 0x00]);
        }
        name(&mut section, "puy");
        name(&mut section, "mem");
        // A memory with a minimum and a maximum
        section.extend_from_slice(&[0x02, 0x01, 0x01, 0x02]);
        let mut bytes = b"\0asm\x01\0\0\0".to_vec();
        bytes.extend_from_slice(&[0x01, 0x04, 0x01, 0x60, 0x00, 0x00]);
        bytes.push(0x02);
        bytes.push(u8::try_from(section.len()).expect("a short section"));
        bytes.extend_from_slice(&section);
        bytes
    }

    // The imports of a module are read in their order, whatever they import.
    #[test]
    fn wasm_imports_in_order() {
        let bytes = module_with_imports(&[("puy", "puy_write"), ("env", "now")]);
        assert_eq!(
            wasm_imports(&bytes),
            Some(vec![
                ("puy".to_string(), "puy_write".to_string()),
                ("env".to_string(), "now".to_string()),
                ("puy".to_string(), "mem".to_string()),
            ])
        );
    }

    // What is not a module, or a module whose import section is cut short, has no imports to
    // read.
    #[test]
    fn wasm_imports_of_what_is_not_a_module() {
        let bytes = module_with_imports(&[("env", "now")]);
        assert_eq!(wasm_imports(&bytes[..bytes.len() - 1]), None);
        assert_eq!(wasm_imports(b"\x7fELF\x02\x01\x01\0"), None);
    }

    /// A file of the repository of puy (a checkout on Windows may end its lines with CRLF).
    fn repository_file(name: &str) -> String {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        std::fs::read_to_string(root.join(name))
            .expect("read a file of the repository")
            .replace("\r\n", "\n")
    }

    /// The lines of the table `header` of a TOML file up to the next blank line.
    fn toml_table(text: &str, header: &str) -> String {
        let start = text
            .find(&format!("\n{header}\n"))
            .unwrap_or_else(|| panic!("no {header}"))
            + 1;
        let len = text[start..].find("\n\n").unwrap_or(text.len() - start);
        format!("{}\n", text[start..start + len].trim_end())
    }

    // The custom runtimes and `puy` are built with the rustflags the repository builds the
    // releases with (`.cargo/config.toml`), which Cargo does not read for the generated project:
    // the two must change together. Every table of the repository is passed but the one of
    // `wasi`, which has no custom runtime yet.
    #[test]
    fn rustflags_match_the_repository() {
        let config = repository_file(".cargo/config.toml");
        for t in RUSTFLAGS {
            let flags: Vec<String> = t.flags.iter().map(|f| format!("\"{f}\"")).collect();
            let table = format!("[target.{}]\nrustflags = [{}]\n", t.table, flags.join(", "));
            assert!(config.contains(&table), "{table}");
        }
        let mut tables: Vec<&str> = config
            .lines()
            .filter_map(|l| l.strip_prefix("[target.")?.strip_suffix(']'))
            .collect();
        tables.retain(|t| *t != "wasm32-wasip2");
        let passed: Vec<&str> = RUSTFLAGS.iter().map(|t| t.table).collect();
        assert_eq!(tables, passed);
    }

    // The runtime of `web` gets the table of its target, and the native executables every
    // native table, for Cargo to choose those of the target it builds for, as Cargo writes them
    // in `--config`.
    #[test]
    fn rustflags_of_each_artifact() {
        let configs =
            |a: Artifact| -> Vec<String> { a.rustflags().map(rustflags_config).collect() };
        assert_eq!(
            configs(Artifact::Web),
            [
                "target.wasm32-unknown-unknown.rustflags=[\"-C\", \"link-arg=-zstack-size=16777216\"]"
            ]
        );
        let native = [
            "target.x86_64-pc-windows-msvc.rustflags=[\"-C\", \"target-feature=+crt-static\"]",
            "target.aarch64-pc-windows-msvc.rustflags=[\"-C\", \"target-feature=+crt-static\"]",
            "target.'cfg(not(target_family = \"wasm\"))'.rustflags=[\"-C\", \"llvm-args=-align-all-functions=6\"]",
            "target.'cfg(not(any(target_family = \"wasm\", all(target_os = \"windows\", target_arch = \"aarch64\"))))'.rustflags=[\"-C\", \"llvm-args=-align-all-nofallthru-blocks=4\", \"-C\", \"llvm-args=-align-loops=64\"]",
        ];
        assert_eq!(configs(Artifact::Runtime), native);
        assert_eq!(configs(Artifact::Puy), native);
    }

    // The flags added to those of the environment are those of the tables that apply to the
    // target this `puy` was built for, as Cargo would choose them (`.cargo/config.toml`).
    #[test]
    fn applied_rustflags_of_this_target() {
        assert_eq!(
            Artifact::Web.applied_rustflags(),
            ["-C", "link-arg=-zstack-size=16777216"]
        );
        let mut native = Vec::new();
        // The two tables of `+crt-static` are for x86_64 and aarch64 of MSVC only
        if cfg!(all(
            target_os = "windows",
            target_env = "msvc",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )) {
            native.extend(["-C", "target-feature=+crt-static"]);
        }
        native.extend(["-C", "llvm-args=-align-all-functions=6"]);
        if !cfg!(all(target_os = "windows", target_arch = "aarch64")) {
            native.extend([
                "-C",
                "llvm-args=-align-all-nofallthru-blocks=4",
                "-C",
                "llvm-args=-align-loops=64",
            ]);
        }
        assert_eq!(Artifact::Runtime.applied_rustflags(), native);
        assert_eq!(Artifact::Puy.applied_rustflags(), native);
    }

    // The environment of the builds is `[env]` of the repository, every variable of it.
    #[test]
    fn env_matches_the_repository() {
        let config = repository_file(".cargo/config.toml");
        let env = toml_table(&config, "[env]");
        let mut lines = Vec::new();
        for (name, value) in ENV {
            let line = format!("{name} = {{ value = \"{value}\", force = true }}");
            assert!(env.contains(&format!("{line}\n")), "{line}");
            lines.push(line);
        }
        let variables: Vec<&str> = env
            .lines()
            .skip(1)
            .filter(|l| !l.starts_with('#'))
            .collect();
        assert_eq!(variables, lines);
    }

    // The generated workspace has the release profile of the repository (and its SQLite's level
    // of optimization), which the custom `puy` inherits.
    #[test]
    fn profiles_match_the_repository() {
        let manifest = repository_file("Cargo.toml");
        let workspace = project_with_crate().workspace_toml();
        for header in [
            "[profile.release]",
            "[profile.release.package.libsqlite3-sys]",
        ] {
            let table = toml_table(&manifest, header);
            assert_eq!(toml_table(&workspace, header), table, "{header}");
        }
        assert!(
            workspace.contains("[profile.puy-dev]\ninherits = \"release\"\n"),
            "{workspace}"
        );
        assert_eq!(
            toml_table(&manifest, "[profile.release]"),
            "[profile.release]\npanic = \"abort\"\nlto = true\ncodegen-units = 1\nstrip = \"symbols\"\n"
        );
    }

    // Flags of rustc in the environment replace those of Cargo's settings, so those of the
    // releases go after them in the encoded flags: `CARGO_ENCODED_RUSTFLAGS` first, else
    // `RUSTFLAGS` split at whitespace, else none (`docs/spec/build.md` 6.2).
    #[test]
    fn release_flags_go_after_the_flags_of_the_environment() {
        let stack = "-C\x1flink-arg=-zstack-size=16777216";
        for (idx, (encoded, plain, expected)) in [
            (None, None, None),
            (
                None,
                Some(" -C  opt-level=s "),
                Some(format!("-C\x1fopt-level=s\x1f{stack}")),
            ),
            (None, Some(""), Some(stack.to_string())),
            (
                Some("-Cdebuginfo=1"),
                Some("-C opt-level=s"),
                Some(format!("-Cdebuginfo=1\x1f{stack}")),
            ),
            (Some(""), None, Some(stack.to_string())),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                encoded_rustflags(encoded, plain, WEB_STACK),
                expected,
                "{idx}"
            );
        }
    }
}
