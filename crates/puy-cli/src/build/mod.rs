//! `puy build` (`docs/spec/build.md` 2): compiles programs as `puy run` does, in release unless
//! `--debug`, and writes each as an executable (the runtime with the `.puyc` attached) or, with
//! `--emit bytecode`, as the `.puyc` itself.
//!
//! The writer of each executable format is a file of its own: ELF (`elf.rs`), PE (`pe.rs`, with
//! the resources in `rsrc.rs` and `winres.rs`) and Mach-O (`macho.rs`); `--compress` attaches
//! the bundle of `compress.rs` to the stub with the same writers.

mod compress;
mod elf;
mod macho;
mod pe;
mod rsrc;
mod winres;

pub use compress::stub_file;
use std::path::{Path, PathBuf};

use crate::args::{BuildArgs, Format, Options, TARGETS};
use crate::{Source, manifest, output};
use puy_core::bytecode::resources::{NewResource, ResourceSection};
use puy_core::diagnostics::json::{JsonWriter, json_string};
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::driver::compile;
use puy_core::source::{SourceFile, SourceMap};

/// The target of the computer puy runs on (`docs/spec/build.md` 2.4), the only one it builds for
/// now. `None` on a computer with no target name.
pub fn host_target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("macos", "x86_64") => Some("macos-x64"),
        ("macos", "aarch64") => Some("macos-arm64"),
        ("windows", "x86_64") => Some("windows-x64"),
        ("windows", "aarch64") => Some("windows-arm64"),
        _ => None,
    }
}

/// A program to build: its source, its name (the file's, without the extension) and where it
/// goes, as shown (relative to the working directory, as the source is).
struct Job {
    source: String,
    name: String,
    output: String,
}

/// What `puy build` builds: the programs, and the root of each package they are of with the
/// programs of its `bin/` (for the names of `[executable.<name>]`; none outside a package).
struct Plan {
    jobs: Vec<Job>,
    packages: Vec<(String, Vec<String>)>,
}

/// The workspace around the working directory or `file`, if there is one (`docs/spec/packages.md`
/// 8.1).
fn workspace_of(prefix: &str) -> Option<manifest::Workspace> {
    manifest::load_at(prefix)?.workspace
}

/// `puy build` (`docs/spec/build.md` 2). Returns the exit code.
pub fn build(args: &BuildArgs, opts: &Options) -> u8 {
    let target = match &args.target {
        _ if args.bytecode => None,
        t => match check_target(t.as_deref()) {
            Ok(t) => Some(t),
            Err(d) => return fail(&d, opts),
        },
    };
    let plan = match plan(args, target) {
        Ok(plan) => plan,
        Err(Failure::Usage(message)) => {
            eprintln!("{}", crate::args::usage_text(Some("build"), &message));
            return 2;
        }
        Err(Failure::Build(d)) => return fail(&d, opts),
    };
    if let Some(code) = check_executable_names(&plan, opts) {
        return code;
    }
    let runtime = match target {
        Some(target) => match find_runtime(target) {
            Ok(runtime) => {
                if runtime.description.debug && !debug_runtime_allowed() {
                    output::emit_standalone_with_notes(&debug_runtime_warning(&runtime.path), opts);
                }
                Some(runtime)
            }
            Err(d) => return fail(&d, opts),
        },
        None => None,
    };
    let windows = target.is_some_and(|t| t.starts_with("windows-"));
    // Every program is compiled before any is written: one error writes nothing
    // (`docs/spec/build.md` 2.1)
    let mut built = Vec::new();
    let mut failed = false;
    for job in &plan.jobs {
        match compile_job(job, args, windows, opts) {
            Ok(Some(b)) => built.push(b),
            Ok(None) => failed = true,
            Err(code) => return code,
        }
    }
    if failed {
        return 1;
    }
    let stub = match target {
        Some(target) if args.compress => match compress::find_stub(target) {
            Ok(found) => Some(found),
            Err(d) => return fail(&d, opts),
        },
        _ => None,
    };
    // Every executable is made before any is written: a runtime it cannot be made of writes
    // nothing
    let mut outputs = Vec::with_capacity(built.len());
    for (job, b) in plan.jobs.iter().zip(&built) {
        let Some(runtime) = &runtime else {
            outputs.push(b.puyc.clone());
            continue;
        };
        match make_executable(
            job,
            b,
            target,
            (&runtime.path, &runtime.bytes),
            stub.as_ref(),
        ) {
            Ok(bytes) => outputs.push(bytes),
            Err(d) => return fail(&d, opts),
        }
    }
    for (job, bytes) in plan.jobs.iter().zip(&outputs) {
        if let Err(e) = write_output(&job.output, bytes, runtime.is_some()) {
            let d = error(format!(
                "cannot write `{}`: {}",
                job.output,
                puy_host::HostError::from_io(&e).fixed_text()
            ));
            return fail(&d, opts);
        }
    }
    let extensions = runtime
        .as_ref()
        .map_or(&[][..], |runtime| runtime.description.extensions.as_slice());
    report(&plan, &built, target, extensions, args, opts);
    0
}

/// The executable of `job` for `target` (`docs/spec/build.md` 2.5, 3, 4): the runtime with the
/// program attached, or with `stub` the stub with the bundle of the runtime and the program
/// attached (`docs/spec/build.md` 7.1). E2515 when it cannot be made of them.
fn make_executable(
    job: &Job,
    b: &Built,
    target: Option<&str>,
    (runtime_path, runtime): (&Path, &[u8]),
    stub: Option<&(std::path::PathBuf, Vec<u8>)>,
) -> Result<Vec<u8>, Box<Diagnostic>> {
    let windows = target.is_some_and(|t| t.starts_with("windows-"));
    let macos = target.is_some_and(|t| t.starts_with("macos-"));
    let cannot = |path: &Path, what: &str, why: &str| {
        Box::new(error(format!(
            "cannot make an executable of the {what} `{}`: {why}",
            path.display()
        )))
    };
    // What the runtime or the stub carries: the program, or the bundle
    let (base_path, base, what, attached) = match stub {
        None => (
            runtime_path,
            runtime,
            "runtime",
            std::borrow::Cow::Borrowed(&b.puyc[..]),
        ),
        Some((stub_path, stub)) => {
            // The manifest of a Windows executable takes effect from the runtime it unpacks:
            // the runtime gets the program's when it is not the one it was linked with
            let inner = match &b.windows {
                Some(r) if windows && r.manifest != puy_host::windows_manifest(true, false) => {
                    std::borrow::Cow::Owned(
                        pe::with_manifest(runtime, &r.manifest)
                            .map_err(|why| cannot(runtime_path, "runtime", why))?,
                    )
                }
                _ => std::borrow::Cow::Borrowed(runtime),
            };
            let bundle = compress::bundle(&inner, &b.puyc).map_err(|why| {
                Box::new(error(format!(
                    "cannot compress the runtime `{}`: {why}",
                    runtime_path.display()
                )))
            })?;
            (
                stub_path.as_path(),
                &stub[..],
                "stub",
                std::borrow::Cow::Owned(bundle),
            )
        }
    };
    if windows {
        // A job of a Windows target fails without its resources (`compile_job`)
        let resources = b.windows.as_ref().expect("the resources of a Windows job");
        return pe::attach(base, &attached, resources).map_err(|why| cannot(base_path, what, why));
    }
    if macos {
        // The identifier of the signature is the name of the executable (`docs/spec/build.md`
        // 4.3)
        let identifier = Path::new(&job.output)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        return macho::attach(base, &attached, &identifier)
            .map_err(|why| cannot(base_path, what, why));
    }
    Ok(elf::attach(base, &attached))
}

/// Why nothing is built: a usage error (exit code 2) or E2515.
enum Failure {
    Usage(String),
    Build(Box<Diagnostic>),
}

/// An E2515 without a position (`docs/spec/diagnostics.md` 4.6).
fn error(message: String) -> Diagnostic {
    Diagnostic::new(Code::E(2515), Severity::Error, message, Stage::Driver)
}

/// Reports `d` (E2515) and returns the exit code 1.
fn fail(d: &Diagnostic, opts: &Options) -> u8 {
    output::emit_standalone(d, opts, false);
    1
}

/// The target of the executables: `given`, or the computer's (`docs/spec/build.md` 2.4).
fn check_target(given: Option<&str>) -> Result<&'static str, Box<Diagnostic>> {
    let host = host_target();
    let target = match given {
        Some(t @ ("wasi" | "web")) => {
            return Err(Box::new(error(format!(
                "the target `{t}` is not supported yet (planned for M6)"
            ))));
        }
        Some(t) => TARGETS
            .iter()
            .copied()
            .find(|k| *k == t)
            .expect("checked against TARGETS"),
        None => host.ok_or_else(|| {
            error(format!(
                "cannot build for this computer (`{}-{}`): it has no target",
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
        })?,
    };
    if Some(target) != host {
        let d = error(format!("cannot build for `{target}` on this computer"));
        let d = match host {
            Some(host) => d.with_note(format!(
                "puy builds for the target of the computer it runs on (`{host}`); \
                 the other targets are planned for M6"
            )),
            None => d,
        };
        return Err(Box::new(d));
    }
    Ok(target)
}

/// Whether `what` names a file rather than a program of `bin/` (requirements §9.4, Q84): it
/// starts with `./` or `../`, is absolute, or has an extension.
fn is_file(what: &str) -> bool {
    let p = Path::new(what);
    what.starts_with("./")
        || what.starts_with("../")
        || (cfg!(windows) && (what.starts_with(".\\") || what.starts_with("..\\")))
        || p.is_absolute()
        || p.extension().is_some()
}

/// The programs of the directory `bin` (its `.pas` files but the tests), by name.
fn bin_programs(bin: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(if bin.is_empty() { "." } else { bin }) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".pas").map(str::to_string))
        .filter(|n| !n.ends_with("_test"))
        .collect();
    names.sort();
    names
}

/// The name of a program built from `path`: the file's, without the extension.
fn stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What to build and where (`docs/spec/build.md` 2.1–2.3).
fn plan(args: &BuildArgs, target: Option<&str>) -> Result<Plan, Failure> {
    // `dist/<target>/` or `dist/` for the bytecode, `debug/` under it for a debug build
    let dist = |root: &str| {
        let mut d = format!("{root}dist/");
        if let Some(t) = target {
            d.push_str(t);
            d.push('/');
        }
        if args.debug {
            d.push_str("debug/");
        }
        d
    };
    let ext = match target {
        _ if args.bytecode => ".puyc",
        Some(t) if t.starts_with("windows-") => ".exe",
        _ => "",
    };
    let mut plan = match args.what.as_deref() {
        Some(file) if is_file(file) => {
            let name = stem(file);
            match manifest::find_package_root(file) {
                Some(root) => {
                    let prefix = puy_core::driver::root_prefix(file, root.levels);
                    // `./bin/a.pas` is built to `dist/…`, not `./dist/…`
                    let prefix = prefix.trim_start_matches("./").to_string();
                    // A workspace has one `dist/`, at its root (`docs/spec/packages.md` 8.3)
                    let out_root = workspace_of(&prefix).map_or_else(|| prefix.clone(), |w| w.root);
                    let output = format!("{}{name}{ext}", dist(&out_root));
                    let same_name = format!("{prefix}bin/{name}.pas");
                    // Only the default outputs can meet: `-o` names another file
                    if args.output.is_none()
                        && Path::new(&same_name).is_file()
                        && !same_file(&same_name, file)
                    {
                        return Err(Failure::Build(Box::new(
                            error(format!(
                                "`{file}` and `{same_name}` would both be built to `{output}`"
                            ))
                            .with_note("rename one of them"),
                        )));
                    }
                    let programs = bin_programs(&format!("{prefix}bin"));
                    Plan {
                        jobs: vec![Job {
                            source: file.to_string(),
                            name,
                            output,
                        }],
                        packages: vec![(prefix, programs)],
                    }
                }
                // A file outside a package is built into the working directory
                None => Plan {
                    jobs: vec![Job {
                        source: file.to_string(),
                        output: format!("{name}{ext}"),
                        name,
                    }],
                    packages: Vec::new(),
                },
            }
        }
        what => {
            let Some(root) = manifest::find_package_root("<eval>") else {
                return Err(match what {
                    None => Failure::Usage(
                        "`build` needs a file outside a package (`puy.toml`)".to_string(),
                    ),
                    Some(name) => Failure::Build(Box::new(
                        error(format!(
                            "there is no program `{name}`: no package (`puy.toml`) was found"
                        ))
                        .with_note(format!(
                            "to build a file, write a path such as `./{name}.pas`"
                        )),
                    )),
                });
            };
            let prefix = puy_core::driver::root_prefix("", root.levels);
            let workspace = workspace_of(&prefix);
            // The packages whose programs are built: in a workspace, every member at the root,
            // the member around the working directory in one (`docs/spec/packages.md` 8.3)
            let (out_root, members): (String, Vec<(String, String)>) = match &workspace {
                Some(ws) => {
                    let chosen: Vec<usize> = match ws.member {
                        Some(i) => vec![i],
                        None => (0..ws.members.len()).collect(),
                    };
                    let members = chosen
                        .into_iter()
                        .map(|i| (ws.members[i].dir.clone(), ws.member_root(i)))
                        .collect();
                    (ws.root.clone(), members)
                }
                None => (prefix.clone(), vec![(String::new(), prefix.clone())]),
            };
            let at_root = workspace.as_ref().is_some_and(|w| w.member.is_none());
            // Each program: its member's folder (empty outside a workspace), its root and name
            let mut found: Vec<(String, String, String)> = Vec::new();
            let mut packages = Vec::new();
            for (dir, root) in &members {
                let programs = bin_programs(&format!("{root}bin"));
                for p in &programs {
                    found.push((dir.clone(), root.clone(), p.clone()));
                }
                packages.push((root.clone(), programs));
            }
            // How a program is named: `<member>/<name>` at the root of a workspace
            let shown = |(dir, _, name): &(String, String, String)| {
                if at_root {
                    format!("`{dir}/{name}`")
                } else {
                    format!("`{name}`")
                }
            };
            let bins = if at_root {
                "the `bin/` of the members".to_string()
            } else {
                format!("`{prefix}bin/`")
            };
            let chosen: Vec<(String, String, String)> = match what {
                None if found.is_empty() => {
                    let place = if at_root {
                        "the members of the workspace have no programs in `bin/`".to_string()
                    } else {
                        format!("the package has no programs in `{prefix}bin/`")
                    };
                    return Err(Failure::Build(Box::new(error(place))));
                }
                None => found.clone(),
                Some(name) => {
                    let matching: Vec<_> = found
                        .iter()
                        .filter(|(dir, _, p)| {
                            p == name || (!dir.is_empty() && format!("{dir}/{p}") == name)
                        })
                        .cloned()
                        .collect();
                    match matching.len() {
                        1 => matching,
                        0 => {
                            let d = error(format!("there is no program `{name}` in {bins}"));
                            let d = if found.is_empty() {
                                d
                            } else {
                                d.with_note(format!(
                                    "the programs are {}",
                                    found.iter().map(shown).collect::<Vec<_>>().join(", ")
                                ))
                            };
                            return Err(Failure::Build(Box::new(d)));
                        }
                        _ => {
                            let d = error(format!(
                                "the name `{name}` names more than one program of the workspace"
                            ))
                            .with_note(format!(
                                "name one of {} with its member",
                                matching.iter().map(shown).collect::<Vec<_>>().join(", ")
                            ));
                            return Err(Failure::Build(Box::new(d)));
                        }
                    }
                }
            };
            // Two members' programs of one name would be built to one file (requirements §9.4)
            for (i, a) in chosen.iter().enumerate() {
                if let Some(b) = chosen[..i].iter().find(|b| b.2 == a.2) {
                    let output = format!("{}{}{ext}", dist(&out_root), a.2);
                    return Err(Failure::Build(Box::new(
                        error(format!(
                            "`{}bin/{}.pas` and `{}bin/{}.pas` would both be built to `{output}`",
                            b.1, b.2, a.1, a.2
                        ))
                        .with_note(format!(
                            "rename the file in the `bin/` of the member `{}` or of `{}`",
                            b.0, a.0
                        )),
                    )));
                }
            }
            Plan {
                jobs: chosen
                    .into_iter()
                    .map(|(_, root, name)| Job {
                        source: format!("{root}bin/{name}.pas"),
                        output: format!("{}{name}{ext}", dist(&out_root)),
                        name,
                    })
                    .collect(),
                packages,
            }
        }
    };
    if let Some(output) = &args.output {
        if plan.jobs.len() != 1 {
            return Err(Failure::Build(Box::new(
                error(format!(
                    "`--output` names one file, and there are {} programs to build",
                    plan.jobs.len()
                ))
                .with_note("name the program to build, such as `puy build <name> -o <file>`"),
            )));
        }
        plan.jobs[0].output = output.clone();
    }
    // An output over its own source (`puy build ./hello` outside a package, or `-o` naming
    // the source) would destroy the source
    if let Some(job) = plan.jobs.iter().find(|j| same_file(&j.output, &j.source)) {
        return Err(Failure::Build(Box::new(
            error(format!("`{}` would be built over its source", job.source))
                .with_note("give another output with `-o`"),
        )));
    }
    Ok(plan)
}

/// Whether the paths `a` and `b` are the same file.
fn same_file(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Checks that each `[executable.<name>]` of the package names a program of `bin/` (E2513;
/// `docs/spec/build.md` 2.6). The exit code when one does not.
fn check_executable_names(plan: &Plan, opts: &Options) -> Option<u8> {
    let mut failed = false;
    for (root, programs) in &plan.packages {
        let Some(loaded) = manifest::load_at(root) else {
            continue;
        };
        let Some(m) = loaded.manifest.as_ref() else {
            continue;
        };
        let diagnostics: Vec<Diagnostic> = m
            .executable_programs
            .iter()
            .filter(|(name, _)| !programs.contains(name))
            .map(|(name, at)| {
                Diagnostic::new(
                    Code::E(2513),
                    Severity::Error,
                    format!("`[executable.{name}]` names no program of `{root}bin/`"),
                    Stage::Driver,
                )
                .with_primary(*at, "")
            })
            .collect();
        if diagnostics.is_empty() {
            continue;
        }
        let mut sources = SourceMap::new();
        for (shown, bytes) in &loaded.files {
            sources.add(SourceFile::new(shown.clone(), bytes.clone()));
        }
        output::emit_diagnostics(&diagnostics, &sources, opts, false, None);
        failed = true;
    }
    failed.then_some(1)
}

/// The tool `file` (`puy-runtime`, `puy-stub`) for `target` (`docs/spec/build.md` 2.5, 7.1): next
/// to `puy`, else in `$PUY_HOME/toolchains/<version>/<target>/`.
pub fn locate_tool(file: &str, target: &str) -> Option<std::path::PathBuf> {
    let next_to_puy = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(file)));
    let in_home = crate::config::puy_home().map(|home| {
        home.join("toolchains")
            .join(puy_core::VERSION)
            .join(target)
            .join(file)
    });
    next_to_puy.into_iter().chain(in_home).find(|p| p.is_file())
}

/// `PUY_ALLOW_DEBUG_RUNTIME`: anything but empty and `0` keeps `puy build` from warning about a
/// runtime built in debug (W0044; `docs/spec/build.md` 2.5).
fn debug_runtime_allowed() -> bool {
    std::env::var_os("PUY_ALLOW_DEBUG_RUNTIME").is_some_and(|v| !v.is_empty() && v != "0")
}

/// W0044 (`docs/spec/build.md` 2.5): the executables are made from the runtime at `path`, which is
/// a debug build.
fn debug_runtime_warning(path: &Path) -> Diagnostic {
    Diagnostic::new(
        Code::W(44),
        Severity::Warning,
        format!("the runtime `{}` is a debug build", path.display()),
        Stage::Driver,
    )
    .with_note("the executables made from it are large and slow")
    .with_note("build puy and puy-runtime with `cargo build --release` to make release executables")
    .with_note("disable with `PUY_ALLOW_DEBUG_RUNTIME=1`")
}

struct Runtime {
    path: PathBuf,
    bytes: Vec<u8>,
    description: RuntimeDescription,
}

struct RuntimeDescription {
    debug: bool,
    extensions: Vec<String>,
}

/// The runtime to make executables for `target` from (`docs/spec/build.md` 2.5): `puy-runtime`
/// next to `puy`, else in `$PUY_HOME/toolchains/<version>/<target>/`, with a matching version,
/// target and set of extensions.
fn find_runtime(target: &str) -> Result<Runtime, Box<Diagnostic>> {
    let file = format!("puy-runtime{}", std::env::consts::EXE_SUFFIX);
    let Some(path) = locate_tool(&file, target) else {
        return Err(Box::new(
            error(format!(
                "cannot find the runtime `{file}` next to `puy` or in the toolchains of `PUY_HOME`"
            ))
            .with_note(
                "a release archive of puy has `puy-runtime` next to `puy`; \
             `cargo install puy-runtime` installs it next to a `puy` installed with Cargo",
            ),
        ));
    };
    let description = check_runtime(&path)?;
    let bytes = std::fs::read(&path).map_err(|e| {
        Box::new(error(format!(
            "cannot read the runtime `{}`: {}",
            path.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        )))
    })?;
    Ok(Runtime {
        path,
        bytes,
        description,
    })
}

/// Checks the runtime's version, target and extensions with `--describe`
/// (`docs/spec/build.md` 1.3, 2.5). Keeps the profile and crate names.
fn check_runtime(path: &Path) -> Result<RuntimeDescription, Box<Diagnostic>> {
    let shown = path.display();
    let out = std::process::Command::new(path)
        .arg("--describe")
        .output()
        .map_err(|e| {
            Box::new(error(format!(
                "cannot run the runtime `{shown}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            )))
        })?;
    let text = String::from_utf8_lossy(&out.stdout);
    let description = crate::json::parse(text.trim())
        .ok()
        .filter(|_| out.status.success());
    let field = |name: &str| description.as_ref()?.get(name)?.as_str();
    let (Some(version), Some(target), Some(fingerprint)) =
        (field("version"), field("target"), field("fingerprint"))
    else {
        return Err(Box::new(error(format!(
            "cannot run the runtime `{shown}`: it does not describe itself"
        ))));
    };
    // The host is the build target through M5. When M6 adds other targets, map
    // the selected `--target` name to the corresponding `--describe` target.
    check_tool_version_and_target(path, "runtime", version, target)?;
    let ours = crate::json::parse(&crate::runtime::launch::describe())
        .ok()
        .and_then(|d| {
            d.get("fingerprint")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
    if ours.as_deref() != Some(fingerprint) {
        return Err(Box::new(
            error(format!(
                "the runtime `{shown}` has other extensions than this puy"
            ))
            .with_note("use the runtime of the same release as `puy`"),
        ));
    }
    let mut extensions = Vec::new();
    if let Some(crate::json::Json::Array(units)) =
        description.as_ref().and_then(|d| d.get("extensions"))
    {
        extensions.extend(
            units
                .iter()
                .filter_map(|unit| unit.get("crate")?.as_str().map(str::to_owned)),
        );
        extensions.sort_unstable();
        extensions.dedup();
    }
    Ok(RuntimeDescription {
        debug: field("profile") == Some("debug"),
        extensions,
    })
}

/// Checks the version and target reported by a runtime or stub, in that order.
fn check_tool_version_and_target(
    path: &Path,
    tool: &str,
    version: &str,
    target: &str,
) -> Result<(), Box<Diagnostic>> {
    let shown = path.display();
    if version != puy_core::VERSION {
        return Err(Box::new(
            error(format!(
                "the {tool} `{shown}` is puy {version}, and this is puy {}",
                puy_core::VERSION
            ))
            .with_note(format!("use the {tool} of the same release as `puy`")),
        ));
    }
    let expected = puy_host::runtime_target();
    if target != expected {
        return Err(Box::new(
            error(format!(
                "the {tool} `{shown}` is for `{target}`, and this build is for `{expected}`"
            ))
            .with_note(format!(
                "use the {tool} of the same release and target as `puy`"
            )),
        ));
    }
    Ok(())
}

/// A program compiled, with the settings and files used to build it.
struct Built {
    puyc: Vec<u8>,
    executable: manifest::ExecutableKeys,
    settings: Vec<(String, String)>,
    /// The embedded files (`docs/spec/build.md` 5.4).
    resources: Vec<Embedded>,
    /// The resources of a Windows executable (`docs/spec/build.md` 3.3)
    windows: Option<winres::Resources>,
}

/// A file embedded in a program, as `--format json` reports it (`docs/spec/build.md` 2.7).
struct Embedded {
    /// The name of its dependency package (`None` for the program's own files).
    package: Option<String>,
    name: String,
    size: usize,
    /// Its SHA-256 in lowercase hexadecimal.
    sha256: String,
}

/// The files of `plan` to embed (section 7; `docs/spec/build.md` 5.4, `docs/spec/packages.md`
/// 10.2) and what is reported of them, or the error of a file that cannot be read (E2515).
#[allow(clippy::type_complexity)]
fn embed(
    plan: Option<&crate::resources::Plan>,
) -> Result<(Option<std::sync::Arc<ResourceSection>>, Vec<Embedded>), Box<Diagnostic>> {
    let Some(plan) = plan else {
        return Ok((None, Vec::new()));
    };
    let contents = plan.contents().map_err(|(name, e)| {
        Box::new(error(format!(
            "cannot read the resource `{name}`: {}",
            e.fixed_text()
        )))
    })?;
    if contents.is_empty() {
        return Ok((None, Vec::new()));
    }
    let mut files = Vec::with_capacity(contents.len());
    let mut report = Vec::with_capacity(contents.len());
    for (package, name, bytes) in contents {
        let digest: [u8; 32] = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .try_into()
            .expect("SHA-256 has 32 bytes");
        report.push(Embedded {
            package: (package > 0).then(|| plan.dependencies[package as usize - 1].name.clone()),
            name: name.clone(),
            size: bytes.len(),
            sha256: puy_host::hex(&digest),
        });
        files.push(NewResource {
            package,
            name,
            bytes,
            digest,
        });
    }
    let packages = std::iter::once(plan.package.clone())
        .chain(plan.dependencies.iter().map(|d| d.name.clone()))
        .collect();
    let mut translations = vec![String::new(); plan.dependencies.len() + 1];
    for (p, dir) in plan.translation_dirs() {
        translations[p as usize] = dir;
    }
    let section = ResourceSection::new(packages, translations, files);
    Ok((Some(std::sync::Arc::new(section)), report))
}

/// Compiles `job` and reports its diagnostics: `Ok(None)` with errors, `Err` with the exit code
/// when its source cannot be read (F0002).
fn compile_job(
    job: &Job,
    args: &BuildArgs,
    windows: bool,
    opts: &Options,
) -> Result<Option<Built>, u8> {
    let source = Source::File(job.source.clone());
    let (path, bytes, script_name) = crate::read_source(&source, opts, false)?;
    let loaded = manifest::load_for_file(&path, &bytes);
    let (root, program, _) = crate::program_root(&path);
    let empty = manifest::Manifest::default();
    let m = loaded.manifest.as_ref().unwrap_or(&empty);
    let executable = m.executable_of(program.as_deref(), &args.executable);
    // The resources of a Windows executable, from a manifest without errors (its errors are
    // reported with the compilation). Their errors fail the job after it is compiled, so that
    // the errors of the source are reported with them
    let mut resources_failed = false;
    let windows = if windows && loaded.diagnostics.iter().all(|d| !d.is_error()) {
        match windows_resources(job, &root, m, &loaded.warnings, &executable) {
            Ok((resources, warnings)) => {
                for w in &warnings {
                    output::emit_standalone(w, opts, false);
                    resources_failed |= w.is_error();
                }
                Some(resources)
            }
            Err(d) => {
                output::emit_standalone(&d, opts, false);
                resources_failed = true;
                None
            }
        }
    } else {
        None
    };
    let release = !args.debug;
    let info = crate::build_info(&source, &loaded, release);
    let settings = info.settings.clone();
    let (mut co, mut provider, plan) =
        match crate::compile_options_with(&path, &bytes, script_name, loaded, opts) {
            Ok(x) => x,
            Err(u) => {
                u.emit(&path, &bytes, opts, false);
                return Ok(None);
            }
        };
    let (section, resources) = match embed(plan.as_ref()) {
        Ok(x) => x,
        Err(d) => {
            output::emit_standalone(&d, opts, false);
            return Ok(None);
        }
    };
    co.run = true;
    co.build.release = release;
    co.build_info = Some(info);
    co.resources = section;
    let out = compile(&path, bytes, &mut provider, &co);
    let has_errors = out.diagnostics.iter().any(|d| d.is_error());
    if !out.diagnostics.is_empty() {
        output::emit_diagnostics(
            &out.diagnostics,
            &out.sources,
            opts,
            false,
            Some(out.files.as_slice()),
        );
    }
    if resources_failed {
        return Ok(None);
    }
    Ok(out.module.filter(|_| !has_errors).map(|puyc| Built {
        puyc,
        executable,
        settings,
        resources,
        windows,
    }))
}

/// The resources of the Windows executable of `job` (`docs/spec/build.md` 3.3): the keys of
/// `[executable]` for its program with command-line overrides, the icon read, the version
/// information from `[package]` and the manifest; with the warnings about them (W0041 in the
/// state `warnings` gives it). The error (E2515) when the icon cannot be read or used or the
/// version cannot be one of Windows.
fn windows_resources(
    job: &Job,
    root: &str,
    m: &manifest::Manifest,
    warnings: &[(Code, puy_core::directives::WarnState)],
    keys: &manifest::ExecutableKeys,
) -> Result<(winres::Resources, Vec<Diagnostic>), Box<Diagnostic>> {
    // `--icon` is a path from the working directory, `icon` one from the root
    let icon_path = keys.icon.as_ref().map(|icon| match icon.source {
        manifest::ExecutableSource::Argument => icon.value.clone(),
        _ => format!("{root}{}", icon.value),
    });
    let mut diagnostics = Vec::new();
    let icon = match &icon_path {
        None => None,
        Some(p) => {
            let bytes = std::fs::read(p).map_err(|e| {
                Box::new(error(format!(
                    "cannot read the icon `{p}`: {}",
                    puy_host::HostError::from_io(&e).fixed_text()
                )))
            })?;
            let icon = winres::read_icon(&bytes)
                .map_err(|why| Box::new(error(format!("the icon `{p}` cannot be used: {why}"))))?;
            let state = warnings
                .iter()
                .find(|(c, _)| *c == Code::W(41))
                .map(|(_, s)| *s);
            if let winres::Icon::Png(image) = &icon
                && (image.width, image.height) != (256, 256)
                && state != Some(puy_core::directives::WarnState::Off)
            {
                let severity = if state == Some(puy_core::directives::WarnState::Error) {
                    Severity::Error
                } else {
                    Severity::Warning
                };
                let d = Diagnostic::new(
                    Code::W(41),
                    severity,
                    format!(
                        "the icon `{p}` is {}×{} pixels, not 256×256",
                        image.width, image.height
                    ),
                    Stage::Driver,
                )
                .with_note("Windows shows the icon at up to 256×256 pixels and makes the smaller sizes from it");
                let d = if m.package.is_some() {
                    d.with_note("disable with `icon-size = \"off\"` in `[warnings]`")
                } else {
                    d
                };
                diagnostics.push(d);
            }
            Some(icon)
        }
    };
    let package = m.package.as_ref();
    let version = package.and_then(|p| p.version.as_ref());
    let numbers = match version {
        None => [0, 0, 0],
        Some(v) => {
            let part = |n: u64| u16::try_from(n).ok();
            match (part(v.major), part(v.minor), part(v.patch)) {
                (Some(a), Some(b), Some(c)) => [a, b, c],
                _ => {
                    return Err(Box::new(
                        error(format!(
                            "the version `{v}` cannot be the version of a Windows executable"
                        ))
                        .with_note(
                            "Windows numbers each of MAJOR, MINOR and PATCH with at most 65535",
                        ),
                    ));
                }
            }
        }
    };
    let text = version.map_or_else(|| "0.0.0".to_string(), ToString::to_string);
    let file_name = Path::new(&job.output)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let product = keys
        .product_name
        .as_ref()
        .map(|key| key.value.clone())
        .or_else(|| package.map(|p| p.name.clone()))
        .unwrap_or_else(|| job.name.clone());
    let strings = [
        (
            "CompanyName",
            keys.company.as_ref().map(|key| key.value.clone()),
        ),
        (
            "FileDescription",
            package.and_then(|p| p.description.clone()),
        ),
        ("FileVersion", Some(text.clone())),
        ("InternalName", Some(job.name.clone())),
        (
            "LegalCopyright",
            keys.copyright.as_ref().map(|key| key.value.clone()),
        ),
        ("OriginalFilename", Some(file_name)),
        ("ProductName", Some(product)),
        ("ProductVersion", Some(text)),
    ]
    .into_iter()
    .filter_map(|(name, value)| value.filter(|v| !v.is_empty()).map(|v| (name, v)))
    .collect();
    let version = winres::version_info(&winres::VersionInfo { numbers, strings }).ok_or_else(|| {
        Box::new(error(format!(
            "the version information of `{}` is too long for a Windows executable",
            job.name
        )).with_note("the strings of the version information (`description`, `company`, `copyright`, `product-name`) make more than 64 KiB"))
    })?;
    let resources = winres::Resources {
        icon,
        version,
        manifest: puy_host::windows_manifest(
            keys.dpi_aware.as_ref().is_none_or(|key| key.value),
            keys.require_admin.as_ref().is_some_and(|key| key.value),
        ),
    };
    Ok((resources, diagnostics))
}

/// Writes `bytes` to `path`, making its directories; an executable can be run by everyone who
/// can read it.
fn write_output(path: &str, bytes: &[u8], executable: bool) -> std::io::Result<()> {
    if let Some(dir) = Path::new(path)
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
    {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    Ok(())
}

/// Reports the build and the files it wrote (`docs/spec/build.md` 2.7).
fn report(
    plan: &Plan,
    built: &[Built],
    target: Option<&str>,
    extensions: &[String],
    args: &BuildArgs,
    opts: &Options,
) {
    let kind = if args.debug { "debug" } else { "release" };
    let applied = target.is_some_and(|t| t.starts_with("windows-"));
    if opts.format == Format::Text {
        let mut heading = match target {
            Some(target) => format!("building {kind} for {target}"),
            None => format!("building {kind} bytecode"),
        };
        let mut options = Vec::new();
        if args.compress {
            options.push("compressed".to_string());
        }
        if !opts.defines.is_empty() {
            options.push(format!("defines: {}", opts.defines.join(", ")));
        }
        if !extensions.is_empty() {
            options.push(format!("extensions: {}", extensions.join(", ")));
        }
        if !options.is_empty() {
            heading.push_str(&format!(" ({})", options.join("; ")));
        }
        eprintln!("{heading}");
        for (job, b) in plan.jobs.iter().zip(built) {
            report_program(job, b, target.unwrap_or("bytecode"), applied);
        }
        return;
    }
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.build/1");
    w.field_string("kind", kind);
    w.field_opt_string("target", target);
    w.field_string(
        "emit",
        if args.bytecode {
            "bytecode"
        } else {
            "executable"
        },
    );
    w.field_bool("compressed", args.compress);
    w.field_array("defines");
    for name in &opts.defines {
        w.string(name);
    }
    w.end_array().end_field();
    w.field_array("extensions");
    for name in extensions {
        w.string(name);
    }
    w.end_array().end_field();
    w.field_array("outputs");
    for (job, b) in plan.jobs.iter().zip(built) {
        w.begin_object();
        w.field_string("program", &job.name);
        w.field_string("path", &job.output);
        w.field_object("executable");
        w.field_bool("applied", applied);
        w.field_array("keys");
        for key in b.executable.report() {
            w.begin_object();
            w.field_string("name", key.name);
            w.field_string("value", key.value);
            w.field_string("source", &key.source());
            w.end_object();
        }
        w.end_array().end_field();
        w.end_object().end_field();
        w.field_array("settings");
        for (name, value) in &b.settings {
            w.begin_object();
            w.field_string("name", name);
            w.field_string("value", value);
            w.end_object();
        }
        w.end_array().end_field();
        w.field_array("resources");
        for r in &b.resources {
            w.begin_object();
            match &r.package {
                Some(p) => w.field_string("package", p),
                None => w.field_null("package"),
            };
            w.field_string("name", &r.name);
            w.field_number("size", r.size);
            w.field_string("sha256", &r.sha256);
            w.end_object();
        }
        w.end_array().end_field();
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    println!("{}", w.finish());
}

fn report_program(job: &Job, built: &Built, target: &str, applied: bool) {
    eprintln!("built `{}`", job.output);
    if applied {
        for key in built.executable.report() {
            let value = if key.quoted {
                std::borrow::Cow::Owned(toml_string(key.value))
            } else {
                std::borrow::Cow::Borrowed(key.value)
            };
            eprintln!("  {} = {value} ({})", key.name, key.source());
        }
    } else {
        let names: Vec<_> = built.executable.report().map(|key| key.name).collect();
        if !names.is_empty() {
            eprintln!(
                "  executable keys not used for {target}: {}",
                names.join(", ")
            );
        }
    }
    if !built.settings.is_empty() {
        let settings: Vec<_> = built
            .settings
            .iter()
            .map(|(name, value)| format!("{name} = {}", toml_string(value)))
            .collect();
        eprintln!("  runtime: {}", settings.join(", "));
    }
    if !built.resources.is_empty() {
        let size = built.resources.iter().map(|r| r.size).sum::<usize>();
        eprintln!("  resources: {} files, {size} bytes", built.resources.len());
    }
}

/// JSON and TOML basic strings use the same escapes for this representation, with DEL also
/// requiring an escape in TOML.
fn toml_string(value: &str) -> String {
    json_string(value).replace('\u{7f}', "\\u007f")
}
