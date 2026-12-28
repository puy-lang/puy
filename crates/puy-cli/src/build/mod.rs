//! `puy build` (`docs/spec/build.md` 2): compiles programs as `puy run` does, in release unless
//! `--debug`, and writes each as an executable (the runtime with the `.puyc` attached) or, with
//! `--emit bytecode`, as the `.puyc` itself.
//!
//! Native executable assembly and compression live in `puy-exe`.

mod compress;

pub use compress::stub_file;
use std::borrow::Cow;
use std::path::{Path, PathBuf};

use crate::args::{BuildArgs, Format, Options, TARGETS};
use crate::prebuilt::link::{self, Fixed, LibraryFile, Linking, linked, split_target};
use crate::toolchain::Ensured;
use crate::{Source, manifest, output};
use puy_core::bytecode::resources::{NewResource, ResourceEncoding, ResourceSection};
use puy_core::diagnostics::json::{JsonWriter, json_string};
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::driver::compile;
use puy_core::source::{SourceFile, SourceMap};
use puy_exe::{Target, make_compressed_executable, pe, winres};

/// The custom runtime of `web` with the application's extension crates, under the folder of the
/// custom `puy` (`docs/spec/build.md` 6.8).
pub const CUSTOM_WEB_RUNTIME: &str = "web/puy-runtime.wasm";

/// The target of the page of `web` that opens from `file://` (`docs/spec/build.md` 2.10): one
/// HTML file with the runtime of `web`, the program and the glue in it.
const STANDALONE: &str = "web-standalone";

/// The target of the runtime the outputs for `target` are made from: `web` for `web-standalone`.
pub fn runtime_target(target: &str) -> &str {
    if target == STANDALONE { "web" } else { target }
}

/// Whether the outputs for `target` are compressed: with `--compress`, and always for
/// `web-standalone` (`docs/spec/build.md` 2.10).
fn compressed(args: &BuildArgs, target: Option<&str>) -> bool {
    args.compress || target == Some(STANDALONE)
}

/// The target of the computer puy runs on (`docs/spec/build.md` 2.4), the default of `--target`.
/// `None` on a computer with no target name.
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

/// A program to build: its source, its name (the file's, without the extension), where it
/// goes, as shown (relative to the working directory, as the source is), and the root of its
/// package (`None` outside a package), whose `web/` goes in the folder of `web`.
struct Job {
    source: String,
    name: String,
    output: String,
    package: Option<String>,
}

impl Job {
    fn output_file_name(&self) -> Cow<'_, str> {
        Path::new(&self.output)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
    }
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
    let offline = opts.offline || crate::config::offline_by_environment();
    // Every program is compiled before any is written: one error writes nothing
    // (`docs/spec/build.md` 2.1)
    let mut built = Vec::new();
    let mut failed = false;
    for job in &plan.jobs {
        match compile_job(job, args, target, opts) {
            Ok(Some(b)) => built.push(b),
            Ok(None) => failed = true,
            Err(code) => return code,
        }
    }
    if failed {
        return 1;
    }
    // The runtimes the programs need: on Linux, by the prebuilt extensions each uses
    // (`docs/spec/build.md` 6.11)
    let mut runtimes: Vec<Runtime> = Vec::new();
    for b in &built {
        let Some(target) = target else { break };
        if runtimes.iter().any(|r| r.wanted == b.wanted) {
            continue;
        }
        let runtime = match find_runtime(target, b.wanted, offline) {
            Ok(runtime) => runtime,
            Err(d) => return fail_with_notes(&d, opts),
        };
        if runtime.description.debug
            && !debug_runtime_allowed()
            && !runtimes.iter().any(|r| r.path == runtime.path)
        {
            output::emit_standalone_with_notes(&debug_runtime_warning(&runtime.path), opts);
        }
        runtimes.push(runtime);
    }
    let compress = compressed(args, target);
    // The unpacker of `web` is next to its runtime (`web_files`)
    for runtime in &mut runtimes {
        let target = target.expect("runtimes are for a target");
        let with_loader = matches!(runtime.wanted, Some((Linking::Musl, _)));
        if runtime_target(target) != "web" && (compress || with_loader) {
            runtime.stub = match compress::find_stub(target, runtime.wanted, offline) {
                Ok(found) => Some(found),
                Err(d) => return fail_with_notes(&d, opts),
            };
        }
    }
    // The glue and the template of the page of `web`, from the runtime's toolchain
    let web = match runtimes.first() {
        Some(runtime) if target.map(runtime_target) == Some("web") => {
            match web_files(runtime, compress, target == Some(STANDALONE)) {
                Ok(files) => Some(files),
                Err(d) => return fail(&d, opts),
            }
        }
        _ => None,
    };
    // Every executable is made before any is written: a runtime it cannot be made of writes
    // nothing
    let mut outputs: Vec<OutFile> = Vec::new();
    // The files of `web/` of each package, read once
    let mut page_dirs: Vec<(String, Vec<PageFile>)> = Vec::new();
    for (job, b) in plan.jobs.iter().zip(&mut built) {
        let runtime = runtimes.iter().find(|r| r.wanted == b.wanted);
        let Some(runtime) = runtime.filter(|_| target.is_some()) else {
            outputs.push(OutFile::new(&job.output, b.puyc.clone(), false));
            continue;
        };
        if let Some(web) = &web {
            // One page: the files of `web/` are not used (`docs/spec/build.md` 2.10)
            if let Some(template) = &web.standalone {
                match standalone_output(job, b, web, template) {
                    Ok(file) => outputs.push(file),
                    Err(d) => return fail(&d, opts),
                }
                continue;
            }
            let pages = match &job.package {
                Some(root) => match page_dir(root, &mut page_dirs) {
                    Ok(pages) => pages,
                    Err(d) => return fail_with_notes(&d, opts),
                },
                None => &[][..],
            };
            // The notes say how to fix a file of `web/`
            match web_output(job, b, web, pages) {
                Ok(files) => outputs.extend(files),
                Err(d) => return fail_with_notes(&d, opts),
            }
            continue;
        }
        match make_executable(
            job,
            b,
            target.expect("a native executable has a build target"),
            runtime,
            compress,
        ) {
            Ok(bytes) => {
                outputs.push(OutFile::new(&job.output, bytes, true));
                if let Err(d) = separate_libraries(job, b, target, &mut outputs) {
                    return fail_with_notes(&d, opts);
                }
                b.linux = LinuxRuntime::of(b, runtime);
            }
            Err(d) => return fail(&d, opts),
        }
    }
    if let Err(d) = check_separate_folder(&outputs) {
        return fail_with_notes(&d, opts);
    }
    // The libraries first: where one is in use and cannot be replaced (Windows), the executable
    // that goes with it is still there
    outputs.sort_by_key(|out| !out.library);
    for out in &outputs {
        if let Err(e) = write_output(out) {
            let d = error(format!(
                "cannot write `{}`: {}",
                out.path,
                puy_host::HostError::from_io(&e).fixed_text()
            ));
            return fail(&d, opts);
        }
    }
    let extensions = runtimes
        .first()
        .map_or(&[][..], |runtime| runtime.description.extensions.as_slice());
    let wasm = web.as_ref().map(|web| web.runtime.len());
    report(&plan, &built, target, extensions, wasm, args, opts);
    if opts.format == Format::Text && !args.debug {
        // One line for each runtime: the programs of Linux may have different ones. Those that
        // differ only in what was asked for (`wanted`) give the same line
        let mut notes: Vec<String> = Vec::new();
        for note in runtimes.iter().map(|r| notices_note(args, r)) {
            if !notes.contains(&note) {
                eprintln!("{note}");
                notes.push(note);
            }
        }
    }
    0
}

/// The executable of `job` for `target` (`docs/spec/build.md` 2.5, 3, 4): the runtime with the
/// program attached, or with `stub` the stub with the bundle of the runtime and the program
/// attached (`docs/spec/build.md` 7.1). E2515 when it cannot be made of them.
fn make_executable(
    job: &Job,
    b: &Built,
    target: &str,
    runtime: &Runtime,
    compress: bool,
) -> Result<Vec<u8>, Box<Diagnostic>> {
    let toolchain = runtime;
    let stub = runtime.stub.as_ref();
    let (runtime_path, runtime) = (&runtime.path, &runtime.bytes[..]);
    let file_name = job.output_file_name();
    let target = Target {
        name: target,
        file_name: &file_name,
        windows_resources: b.windows.as_ref(),
    };
    let cannot = |path: &Path, what: &str, why: &str| {
        Box::new(error(format!(
            "cannot make an executable of the {what} `{}`: {why}",
            path.display()
        )))
    };
    // The manifest of a compressed Windows executable takes effect from the runtime it unpacks:
    // the runtime gets the program's when it is not the one it was linked with.
    let inner = match &b.windows {
        Some(r) if stub.is_some() && r.manifest != puy_host::windows_manifest(true, false) => {
            Cow::Owned(
                pe::with_manifest(runtime, &r.manifest)
                    .map_err(|why| cannot(runtime_path, "runtime", why))?,
            )
        }
        _ => Cow::Borrowed(runtime),
    };
    let cannot_compress = |why: String| {
        Box::new(error(format!(
            "cannot compress the runtime `{}`: {why}",
            runtime_path.display()
        )))
    };
    if !b.libraries.is_empty() {
        use puy_exe::linked::Failure;
        return linked_executable(b, target, toolchain, &inner, compress)?.map_err(|f| match f {
            Failure::Compress(why) => cannot_compress(why),
            Failure::Attach(why) => match stub {
                Some((path, _)) => cannot(path, "stub", why),
                None => cannot(runtime_path, "runtime", why),
            },
        });
    }
    let Some((stub_path, stub)) = stub else {
        return puy_exe::make_executable(target, runtime, &b.puyc)
            .map_err(|why| cannot(runtime_path, "runtime", why));
    };
    let packed = puy_exe::compress::pack_runtime(&inner).map_err(cannot_compress)?;
    make_compressed_executable(
        target,
        stub,
        &packed.bytes,
        packed.runtime_len,
        packed.runtime_sha256,
        &b.puyc,
    )
    .map_err(|why| cannot(stub_path, "stub", why))
}

/// The executable of a program that uses prebuilt extensions (`docs/spec/build.md` 6.11), of the
/// bytes `inner` of `runtime`: the libraries, or their names, go into it with the program. E2515
/// when the loader of musl cannot be read, or why it cannot be made.
fn linked_executable(
    b: &Built,
    target: Target,
    runtime: &Runtime,
    inner: &[u8],
    compress: bool,
) -> Result<Result<Vec<u8>, puy_exe::linked::Failure>, Box<Diagnostic>> {
    let read = |path: &Path| {
        std::fs::read(path).map_err(|e| {
            Box::new(error(format!(
                "cannot read `{}` of the runtime: {}",
                path.display(),
                puy_host::HostError::from_io(&e).fixed_text()
            )))
        })
    };
    let loader = match runtime.wanted {
        Some((Linking::Musl, _)) => Some(read(&runtime.toolchain.join(crate::toolchain::LOADER))?),
        _ => None,
    };
    let libraries: Vec<puy_exe::linked::Library> = b
        .libraries
        .iter()
        .map(|l| puy_exe::linked::Library {
            name: &l.name,
            glibc: l.glibc,
            bytes: &l.bytes,
        })
        .collect();
    Ok(puy_exe::linked::Linked {
        target,
        runtime: inner,
        loader: loader.as_deref(),
        puyc: &b.puyc,
        libraries: &libraries,
        separate: b.separate,
        stub: runtime.stub.as_ref().map_or(&[], |(_, bytes)| bytes),
        compress,
    }
    .make())
}

/// Adds the libraries of the prebuilt extensions of `job` to `outputs`, when they go next to its
/// executable for `target` (`docs/spec/build.md` 6.11), and keeps their paths for the report. The
/// programs in one folder share them: E2515 when two of them need different ones.
fn separate_libraries(
    job: &Job,
    b: &mut Built,
    target: Option<&str>,
    outputs: &mut Vec<OutFile>,
) -> Result<(), Box<Diagnostic>> {
    use puy_host::payload::parts;
    if !b.separate {
        return Ok(());
    }
    let (os, _) = target.and_then(|t| t.split_once('-')).unwrap_or_default();
    let folder = Path::new(&job.output).parent().unwrap_or(Path::new(""));
    let folder = crate::deps::as_prefix(&folder.to_string_lossy());
    for l in &b.libraries {
        let path = format!(
            "{folder}{}/{}",
            parts::SEPARATE_FOLDER,
            parts::separate_file(&l.name, os)
        );
        // The file systems of Windows and macOS ignore the case of names
        match outputs.iter().find(|o| o.path.eq_ignore_ascii_case(&path)) {
            None => outputs.push(OutFile {
                library: true,
                ..OutFile::new(&path, l.bytes.clone(), false)
            }),
            Some(other) if other.bytes == l.bytes => {}
            Some(_) => {
                return Err(Box::new(
                    error(format!(
                        "different libraries would be written to `{path}`"
                    ))
                    .with_note(format!(
                        "`{}` needs another one: the programs in one folder share the libraries, \
                         so give them the same `linux-libc`, and names that differ in more than \
                         case",
                        job.name
                    )),
                ));
            }
        }
        b.separate_paths.push(path);
    }
    Ok(())
}

/// Checks that the executables can be written next to the separate libraries, which are written
/// first (E2515): none is a folder (`-o`), and none has the name of the folder of the libraries (a
/// program `extensions` where executables have no ending).
fn check_separate_folder(outputs: &[OutFile]) -> Result<(), Box<Diagnostic>> {
    let is_folder = |o: &&OutFile| {
        o.executable && (o.path.ends_with(std::path::is_separator) || Path::new(&o.path).is_dir())
    };
    if outputs.iter().any(|o| o.library)
        && let Some(program) = outputs.iter().find(is_folder)
    {
        let path = &program.path;
        return Err(Box::new(error(format!(
            "cannot write `{path}`: is a directory"
        ))));
    }
    for library in outputs.iter().filter(|o| o.library) {
        let folder = library
            .path
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        let taken = |o: &&OutFile| o.executable && o.path.eq_ignore_ascii_case(folder);
        if let Some(program) = outputs.iter().find(taken) {
            return Err(Box::new(
                error(format!(
                    "`{}` would be both a program and the folder of the prebuilt extensions",
                    program.path
                ))
                .with_note("rename the program, or build it into another folder with `-o`"),
            ));
        }
    }
    Ok(())
}

/// The runtime of Linux an executable got other than the one linked statically, for the report
/// (`docs/spec/build.md` 2.7).
struct LinuxRuntime {
    linking: Linking,
    /// The version of glibc the runtime and the libraries need
    glibc: Option<(u16, u16)>,
    /// The prebuilt extensions in the executable
    extensions: Vec<String>,
}

impl LinuxRuntime {
    fn of(b: &Built, runtime: &Runtime) -> Option<LinuxRuntime> {
        let (linking, _) = runtime.wanted.filter(|(l, _)| *l != Linking::Static)?;
        let libraries = b.libraries.iter().map(|l| l.glibc);
        let glibc = match linking {
            Linking::Gnu => libraries
                .chain([puy_exe::elf::needed_glibc(&runtime.bytes).ok().flatten()])
                .max()
                .flatten(),
            _ => None,
        };
        Some(LinuxRuntime {
            linking,
            glibc,
            extensions: b.libraries.iter().map(|l| l.name.clone()).collect(),
        })
    }

    /// What it runs with, for the text.
    fn shown(&self) -> String {
        let mut text = match (self.linking, self.glibc) {
            (Linking::Gnu, Some((major, minor))) => {
                format!("linux runtime: glibc {major}.{minor} or later")
            }
            (Linking::Gnu, None) => "linux runtime: glibc".to_string(),
            _ => "linux runtime: musl, with its loader".to_string(),
        };
        if !self.extensions.is_empty() {
            text.push_str(&format!(
                " (prebuilt extensions: {})",
                self.extensions.join(", ")
            ));
        }
        text
    }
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

/// Reports `d` (E2515) with its notes in the text too, as they say how to get the runtime and the
/// stub (`docs/spec/build.md` 2.5, 8.6) or how to fix a file of `web/` (2.9), and returns the exit
/// code 1.
fn fail_with_notes(d: &Diagnostic, opts: &Options) -> u8 {
    output::emit_standalone_with_notes(d, opts);
    1
}

/// The target of the executables: `given`, or the computer's (`docs/spec/build.md` 2.4).
pub fn check_target(given: Option<&str>) -> Result<&'static str, Box<Diagnostic>> {
    let host = host_target();
    let target = match given {
        Some(t @ "wasi") => {
            return Err(Box::new(error(format!(
                "the target `{t}` is not supported yet"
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
    // `dist/<target>/` (of `out_root`) or `dist/` for the bytecode, or for `web` `output` of
    // `[web]` of the package at `root` when it has one; `debug/` under it for a debug build
    let dist = |root: &str, out_root: &str| {
        let mut d = match web_output_of(root, target) {
            Some(folder) => format!("{root}{folder}/"),
            None => {
                let mut d = format!("{out_root}dist/");
                if let Some(t) = target {
                    d.push_str(t);
                    d.push('/');
                }
                d
            }
        };
        if args.debug {
            d.push_str("debug/");
        }
        d
    };
    // The output of `web` is a folder (`docs/spec/build.md` 2.9)
    let ext = match target {
        _ if args.bytecode => ".puyc",
        Some(t) if t.starts_with("windows-") => ".exe",
        Some("web") => "/",
        Some(STANDALONE) => ".html",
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
                    let output = format!("{}{name}{ext}", dist(&prefix, &out_root));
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
                            package: Some(prefix.clone()),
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
                        package: None,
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
            // Where each program goes, found once (`dist` reads the member's `puy.toml`)
            let outputs: Vec<String> = chosen
                .iter()
                .map(|(_, root, name)| format!("{}{name}{ext}", dist(root, &out_root)))
                .collect();
            // Two members' programs of one name would be built to one file (requirements §9.4);
            // `output` of `[web]` of a member puts its programs elsewhere
            for (i, (a, output)) in chosen.iter().zip(&outputs).enumerate() {
                if let Some(b) = (0..i)
                    .find(|&j| chosen[j].2 == a.2 && outputs[j] == *output)
                    .map(|j| &chosen[j])
                {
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
                    .zip(outputs)
                    .map(|((_, root, name), output)| Job {
                        source: format!("{root}bin/{name}.pas"),
                        output,
                        name,
                        package: Some(root),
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
        if target == Some("web") && !output.ends_with('/') {
            plan.jobs[0].output.push('/');
        }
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

/// `output` of `[web]` of the package at `root` (`docs/spec/build.md` 2.2) when building for
/// `web`. A `puy.toml` that cannot be read gives none: its compilation reports why.
fn web_output_of(root: &str, target: Option<&str>) -> Option<String> {
    if target != Some("web") {
        return None;
    }
    manifest::load_at(root)?.manifest?.web_output
}

/// Whether the paths `a` and `b` are the same file (the folder of `web` ends with `/`).
fn same_file(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_end_matches('/'), b.trim_end_matches('/'));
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

/// Where a tool (`puy-runtime`, `puy-stub`) of a target was found.
pub struct Located {
    pub path: PathBuf,
    /// Whether it is for the computer puy runs on, and can be run to describe itself
    pub runs_here: bool,
}

/// The tool `name` (`puy-runtime`, `puy-stub`) for `target` where it is already: next to `puy`
/// for the target of this computer, else in `$PUY_HOME/toolchains/<version>/<target>/`
/// (`docs/spec/build.md` 2.5, 7.1). Fetches nothing.
pub fn local_tool(name: &str, target: &str) -> Option<Located> {
    let file = crate::toolchain::tool_file(name, target);
    let runs_here = host_target() == Some(target);
    let in_home = || {
        let (_, dir) = crate::toolchain::target_dir(target)?;
        let path = Some(dir.join(&file)).filter(|p| p.is_file())?;
        crate::toolchain::used(puy_core::VERSION);
        Some(path)
    };
    let path = next_to_puy(name, target).or_else(in_home)?;
    Some(Located { path, runs_here })
}

/// The tool `name` next to `puy`, for the target of this computer.
pub fn next_to_puy(name: &str, target: &str) -> Option<PathBuf> {
    if host_target() != Some(target) {
        return None;
    }
    let exe = crate::current_exe().ok()?;
    let path = exe.with_file_name(crate::toolchain::tool_file(name, target));
    path.is_file().then_some(path)
}

/// The tool `name` (`puy-runtime`, `puy-stub`) for `target` (`docs/spec/build.md` 2.5, 7.1):
/// where [`local_tool`] finds it, else in the toolchains of `PUY_HOME` after the runtime's
/// archive is fetched (8.6). `missing` is the error when the archive does not give it either.
pub fn locate_tool(
    name: &str,
    target: &str,
    offline: bool,
    missing: impl FnOnce(&str) -> Diagnostic,
) -> Result<Located, Box<Diagnostic>> {
    if let Some(found) = local_tool(name, target) {
        return Ok(found);
    }
    let dir = match crate::toolchain::ensure(target, offline, true)? {
        crate::toolchain::Ensured::Present(dir) | crate::toolchain::Ensured::Fetched(dir) => dir,
    };
    let file = crate::toolchain::tool_file(name, target);
    let path = dir.join(&file);
    if !path.is_file() {
        return Err(Box::new(missing(&file)));
    }
    Ok(Located {
        path,
        runs_here: host_target() == Some(target),
    })
}

/// [`locate_tool`] for the runtime `wanted` on Linux, with the name of the toolchain it is of: one
/// that must be linked in one way is the one next to `puy` only if that is, else that of its own
/// toolchain (`docs/spec/build.md` 6.11).
fn locate_linked(
    name: &str,
    target: &str,
    wanted: Option<(Linking, bool)>,
    offline: bool,
    missing: impl FnOnce(&str) -> Diagnostic,
) -> Result<(String, Located), Box<Diagnostic>> {
    let (base, _) = split_target(target);
    let Some((linking, true)) = wanted else {
        let located = locate_tool(name, base, offline, missing)?;
        return Ok((base.to_string(), located));
    };
    let libc = match (name, linking) {
        // It starts a runtime that needs glibc anyway
        ("puy-stub", Linking::Gnu) => None,
        // The runtime and its loader run everywhere: so must the stub
        ("puy-stub", _) => Some(Linking::Static.described()),
        _ => Some(linking.described()),
    };
    let toolchain = linking.toolchain(base);
    if let Some(found) = next_to_puy(name, base)
        // A runtime that a loader starts is of no use without it
        && (name != "puy-runtime"
            || linking != Linking::Musl
            || found.with_file_name(crate::toolchain::LOADER).is_file())
        && libc.is_none_or(|libc| {
            describe_tool(&found)
                .ok()
                .flatten()
                .is_some_and(|d| d.get("libc").and_then(|v| v.as_str()) == Some(libc))
        })
    {
        let located = Located {
            path: found,
            runs_here: true,
        };
        return Ok((toolchain, located));
    }
    let (Ensured::Present(dir) | Ensured::Fetched(dir)) =
        crate::toolchain::ensure(&toolchain, offline, true)?;
    let path = dir.join(name);
    if !path.is_file() {
        return Err(Box::new(missing(name)));
    }
    let located = Located {
        path,
        runs_here: false,
    };
    Ok((toolchain, located))
}

/// What the tool at `path` says of itself with `--describe` (`Ok(None)`: nothing that can be
/// read).
fn describe_tool(path: &Path) -> std::io::Result<Option<crate::json::Json>> {
    let out = std::process::Command::new(path)
        .arg("--describe")
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(crate::json::parse(text.trim())
        .ok()
        .filter(|_| out.status.success()))
}

/// Checks that the toolchain `target` in `dir` goes with this puy, by its description.
pub fn check_toolchain(dir: &Path, target: &str) -> Result<(), Box<Diagnostic>> {
    let runtime = dir.join(crate::toolchain::tool_file("puy-runtime", target));
    check_installed_runtime(&runtime, target).map(|_| ())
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
    /// What was looked for on Linux ([`crate::prebuilt::link::wanted`])
    wanted: Option<(Linking, bool)>,
    path: PathBuf,
    bytes: Vec<u8>,
    /// The stub of the executables made of it, when they need one
    stub: Option<(PathBuf, Vec<u8>)>,
    description: RuntimeDescription,
    /// The folder of the files that go with it (`describe.json`, and for `web` the glue, the
    /// template of the page and the unpacker; `docs/spec/build.md` 8.5)
    toolchain: PathBuf,
}

struct RuntimeDescription {
    debug: bool,
    extensions: Vec<String>,
}

/// The runtime to make executables for `target` from (`docs/spec/build.md` 2.5): `puy-runtime`
/// next to `puy`, else in `$PUY_HOME/toolchains/<version>/<target>/` (fetched when it is not
/// there), with a matching version, target and set of extensions.
fn find_runtime(
    target: &str,
    wanted: Option<(Linking, bool)>,
    offline: bool,
) -> Result<Runtime, Box<Diagnostic>> {
    let target = runtime_target(target);
    if target == "web" && crate::runtime::has_extension_crates() {
        return custom_web_runtime(offline);
    }
    let (target, located) = locate_linked("puy-runtime", target, wanted, offline, |file| {
        error(format!(
            "cannot find the runtime `{file}` next to `puy` or in the toolchains of `PUY_HOME`"
        ))
        .with_note(
            "a release archive of puy has `puy-runtime` next to `puy`; \
             `cargo install puy-runtime` installs it next to a `puy` installed with Cargo",
        )
    })?;
    let Located { path, runs_here } = located;
    let description = if runs_here {
        check_runtime(&path, &target)?
    } else {
        check_installed_runtime(&path, &target)?
    };
    let bytes = std::fs::read(&path).map_err(|e| {
        Box::new(error(format!(
            "cannot read the runtime `{}`: {}",
            path.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        )))
    })?;
    Ok(Runtime {
        wanted,
        stub: None,
        toolchain: path
            .parent()
            .expect("a runtime is in a directory")
            .to_path_buf(),
        path,
        bytes,
        description,
    })
}

/// The runtime of `web` with the application's extension crates, which the `puy` that handed the
/// command over built next to this custom `puy` (`docs/spec/build.md` 6.8), with the glue, the
/// template of the page and the unpacker of the toolchain of `web` (fetched when it is not there).
/// The runtime cannot be run to describe itself: it was built from the same project as this
/// `puy`, and has the set of extensions this `puy` describes.
fn custom_web_runtime(offline: bool) -> Result<Runtime, Box<Diagnostic>> {
    let exe = crate::current_exe().map_err(|e| {
        Box::new(error(format!(
            "cannot read the custom runtime of `web`: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        )))
    })?;
    let path = exe.with_file_name(CUSTOM_WEB_RUNTIME);
    let bytes = std::fs::read(&path).map_err(|e| {
        Box::new(
            error(format!(
                "cannot read the custom runtime of `web` `{}`: {}",
                path.display(),
                puy_host::HostError::from_io(&e).fixed_text()
            ))
            .with_note(
                "`puy build --target web` builds it with the extension crates of the project \
                 before it hands the command to the custom puy",
            ),
        )
    })?;
    let toolchain = match crate::toolchain::ensure("web", offline, true)? {
        crate::toolchain::Ensured::Present(dir) | crate::toolchain::Ensured::Fetched(dir) => dir,
    };
    let mut extensions: Vec<String> = crate::runtime::extensions()
        .iter()
        .filter_map(|ext| crate::runtime::extension_crate(ext.unit).map(str::to_owned))
        .collect();
    extensions.sort_unstable();
    extensions.dedup();
    Ok(Runtime {
        wanted: None,
        stub: None,
        path,
        bytes,
        // Built in Cargo's `release`
        description: RuntimeDescription {
            debug: false,
            extensions,
        },
        toolchain,
    })
}

/// Checks the runtime of another target with the description its archive put next to it
/// (`describe.json`; `docs/spec/build.md` 8.6), as [`check_runtime`] does with `--describe`.
fn check_installed_runtime(
    path: &Path,
    target: &str,
) -> Result<RuntimeDescription, Box<Diagnostic>> {
    let dir = path.parent().expect("a runtime is in a directory");
    let text = std::fs::read_to_string(dir.join(crate::toolchain::DESCRIPTION)).ok();
    // The fields `check_description` needs: without them it is no description, as when the file
    // is missing
    let description = text
        .as_deref()
        .and_then(|t| crate::json::parse(t.trim()).ok())
        .filter(|d| {
            ["version", "target", "fingerprint"]
                .iter()
                .all(|name| d.get(name).and_then(|v| v.as_str()).is_some())
        });
    let Some(description) = description else {
        return Err(Box::new(
            error(format!(
                "the runtime `{}` has no valid `{}` next to it",
                path.display(),
                crate::toolchain::DESCRIPTION
            ))
            .with_note(format!(
                "remove `{}` and install it again with `puy toolchain install --target {target}`",
                dir.display()
            )),
        ));
    };
    check_description(path, &description, target)
}

/// Checks the runtime's version, target and extensions with `--describe`
/// (`docs/spec/build.md` 1.3, 2.5). Keeps the profile and crate names.
fn check_runtime(path: &Path, target: &str) -> Result<RuntimeDescription, Box<Diagnostic>> {
    let shown = path.display();
    let description = describe_tool(path).map_err(|e| {
        Box::new(error(format!(
            "cannot run the runtime `{shown}`: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        )))
    })?;
    let Some(description) = description else {
        return Err(Box::new(error(format!(
            "cannot run the runtime `{shown}`: it does not describe itself"
        ))));
    };
    check_description(path, &description, target)
}

/// Checks the description of the runtime at `path` (`docs/spec/build.md` 1.3, 2.5): its version,
/// target (that of `target`) and set of extensions. Keeps the profile and crate names.
fn check_description(
    path: &Path,
    description: &crate::json::Json,
    target: &str,
) -> Result<RuntimeDescription, Box<Diagnostic>> {
    let shown = path.display();
    let field = |name: &str| description.get(name)?.as_str();
    let (Some(version), Some(described), Some(fingerprint)) =
        (field("version"), field("target"), field("fingerprint"))
    else {
        return Err(Box::new(error(format!(
            "cannot run the runtime `{shown}`: it does not describe itself"
        ))));
    };
    check_tool_version_and_target(path, "runtime", version, described, target)?;
    if let Some(libc) = crate::toolchain::described_libc(target)
        && field("libc") != Some(libc)
    {
        return Err(Box::new(
            error(format!(
                "the runtime `{shown}` is not linked as the runtime of `{target}` is"
            ))
            .with_note(format!(
                "remove it and install it again with `puy toolchain install --target {target}`"
            )),
        ));
    }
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
    if let Some(crate::json::Json::Array(units)) = description.get("extensions") {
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

/// Checks the version and target (`described`) reported by a runtime or stub, in that order,
/// against those of this puy and of `target` (`docs/spec/build.md` 2.4).
fn check_tool_version_and_target(
    path: &Path,
    tool: &str,
    version: &str,
    described: &str,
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
    let expected = crate::toolchain::described_target(target);
    if described != expected {
        return Err(Box::new(
            error(format!(
                "the {tool} `{shown}` is for `{described}`, and this build is for `{expected}`"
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
    /// The runtime it needs on Linux ([`crate::prebuilt::link::wanted`])
    wanted: Option<(Linking, bool)>,
    /// The libraries of the prebuilt extensions it uses
    libraries: Vec<LibraryFile>,
    /// Whether the libraries go next to the executable
    separate: bool,
    /// Where they went, once it is made
    separate_paths: Vec<String>,
    /// The runtime it got, once it is made
    linux: Option<LinuxRuntime>,
}

/// A file embedded in a program, as `--format json` reports it (`docs/spec/build.md` 2.7).
struct Embedded {
    /// The name of its dependency package (`None` for the program's own files).
    package: Option<String>,
    name: String,
    size: usize,
    /// Its SHA-256 in lowercase hexadecimal.
    sha256: String,
    /// The size and SHA-256 of the gzip bytes it is kept as (`docs/spec/build.md` 5.5).
    gzip: Option<(usize, String)>,
    /// For a file `resources-gzip` names that is kept as it is because its gzip bytes are not
    /// small enough: their size.
    gzip_skipped: Option<usize>,
}

impl Embedded {
    /// Its name as the report shows it: a dependency's after `<package>/`.
    fn shown(&self) -> String {
        match &self.package {
            Some(p) => format!("{p}/{}", self.name),
            None => self.name.clone(),
        }
    }

    /// The size of the bytes it is kept as.
    fn stored(&self) -> usize {
        self.gzip.as_ref().map_or(self.size, |(size, _)| *size)
    }
}

/// The SHA-256 of `bytes`.
fn sha256(bytes: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 has 32 bytes")
}

/// Whether gzip bytes of `gzip` bytes are small enough to keep a file of `size` bytes as them:
/// below 90% of it (`docs/spec/build.md` 5.5).
fn gzip_small_enough(gzip: usize, size: usize) -> bool {
    (gzip as u128) * 10 < (size as u128) * 9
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
    for planned in contents {
        let crate::resources::Planned {
            package,
            name,
            bytes,
            gzip,
        } = planned;
        let digest = sha256(&bytes);
        let mut embedded = Embedded {
            package: (package > 0).then(|| plan.dependencies[package as usize - 1].name.clone()),
            name: name.clone(),
            size: bytes.len(),
            sha256: puy_host::hex(&digest),
            gzip: None,
            gzip_skipped: None,
        };
        let packed = gzip.then(|| puy_stdlib_ext::gzip::compress_max(&bytes));
        let file = match packed {
            Some(packed) if gzip_small_enough(packed.len(), bytes.len()) => {
                let packed_digest = sha256(&packed);
                embedded.gzip = Some((packed.len(), puy_host::hex(&packed_digest)));
                NewResource {
                    package,
                    name,
                    encoding: ResourceEncoding::Gzip {
                        size: bytes.len() as u64,
                        digest,
                    },
                    bytes: packed,
                    digest: packed_digest,
                }
            }
            packed => {
                embedded.gzip_skipped = packed.map(|p| p.len());
                NewResource {
                    package,
                    name,
                    bytes,
                    digest,
                    encoding: ResourceEncoding::Identity,
                }
            }
        };
        report.push(embedded);
        files.push(file);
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
    target: Option<&str>,
    opts: &Options,
) -> Result<Option<Built>, u8> {
    let windows = target.is_some_and(|t| t.starts_with("windows-"));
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
    let crate::Compilation {
        options: mut co,
        mut provider,
        plan,
        prebuilt,
    } = match crate::compile_options_with(&path, &bytes, script_name, loaded, opts) {
        Ok(c) => c,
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
    // The executable shows the values only with `PUY_VARIABLE_DUMP=1`
    co.variable_dump = opts.variable_dump;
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
    // The bytecode holds no library, and is for no target (`docs/spec/build.md` 6.9)
    let mut wanted = None;
    let mut libraries = Vec::new();
    if let Some(target) = target
        && !has_errors
        && let Some(module) = &out.stages.module
    {
        let (base, libc) = split_target(target);
        // `--target` comes before `puy.toml`
        let fixed = libc
            .map(|libc| Fixed {
                libc,
                by: format!("`--target {target}`"),
            })
            .or_else(|| executable.fixed_libc());
        let found = linked(&prebuilt, module, Some(target), fixed.as_ref()).and_then(|linked| {
            let wanted = link::wanted(linked.as_ref(), base, fixed.as_ref())?;
            let libraries = linked.map(|l| l.libraries(base)).transpose()?;
            Ok((wanted, libraries.unwrap_or_default()))
        });
        match found {
            Ok(found) => (wanted, libraries) = found,
            Err(d) => {
                output::emit_standalone_with_notes(&d, opts);
                return Ok(None);
            }
        }
    }
    Ok(out.module.filter(|_| !has_errors).map(|puyc| Built {
        wanted,
        libraries,
        separate: executable
            .separate_extensions
            .as_ref()
            .is_some_and(|k| k.value),
        separate_paths: Vec::new(),
        linux: None,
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
    let version_text = version.map(ToString::to_string);
    let resources = winres::windows_resources(winres::ResourceOptions {
        package_name: package.map(|p| p.name.as_str()),
        description: package.and_then(|p| p.description.as_deref()),
        version: version.zip(version_text.as_deref()).map(|(v, text)| winres::Version {
            numbers: [v.major, v.minor, v.patch],
            text,
        }),
        program_name: &job.name,
        file_name: &job.output_file_name(),
        product_name: keys.product_name.as_ref().map(|key| key.value.as_str()),
        company: keys.company.as_ref().map(|key| key.value.as_str()),
        copyright: keys.copyright.as_ref().map(|key| key.value.as_str()),
        dpi_aware: keys.dpi_aware.as_ref().map(|key| key.value),
        require_admin: keys.require_admin.as_ref().map(|key| key.value),
        icon,
    })
    .map_err(|why| match why {
        winres::ResourceError::VersionOutOfRange => Box::new(
            error(format!(
                "the version `{}` cannot be the version of a Windows executable",
                version_text.as_deref().expect("an out-of-range package version was given")
            ))
            .with_note("Windows numbers each of MAJOR, MINOR and PATCH with at most 65535"),
        ),
        winres::ResourceError::VersionInfoTooLong => Box::new(error(format!(
            "the version information of `{}` is too long for a Windows executable",
            job.name
        )).with_note("the strings of the version information (`description`, `company`, `copyright`, `product-name`) make more than 64 KiB")),
    })?;
    Ok((resources, diagnostics))
}

/// A file `puy build` writes.
struct OutFile {
    path: String,
    bytes: Vec<u8>,
    /// Whether it is an executable, which everyone who can read it can run
    executable: bool,
    /// Whether it is a shared library, which a program that runs may have mapped
    library: bool,
    /// Whether a file already there is kept (the page of `web`; `docs/spec/build.md` 2.9)
    keep: bool,
}

impl OutFile {
    fn new(path: &str, bytes: Vec<u8>, executable: bool) -> OutFile {
        OutFile {
            path: path.to_string(),
            bytes,
            executable,
            library: false,
            keep: false,
        }
    }
}

/// What the folders of `web` are made of (`docs/spec/build.md` 2.9, 7.5, 8.5): the runtime, the
/// glue and the template of the page next to it, and for `--compress` the unpacker next to it;
/// for `web-standalone` also the template of the page that opens from `file://` (2.10).
struct WebFiles {
    /// The runtime as the folders get it: as it is, or compressed with `--compress`
    runtime: Vec<u8>,
    glue: Vec<u8>,
    page: String,
    /// The unpacker (`puy-stub.wasm`), with `--compress`
    stub: Option<Vec<u8>>,
    /// The template `standalone.html`, for `web-standalone`
    standalone: Option<String>,
}

/// Reads the glue and the template of the page of the toolchain of the runtime of `web`, with
/// `compress` the unpacker, and with `standalone` the template of the page that opens from
/// `file://`, and compresses the runtime. E2515 when one cannot be read or the runtime cannot be
/// compressed.
fn web_files(
    runtime: &Runtime,
    compress: bool,
    standalone: bool,
) -> Result<WebFiles, Box<Diagnostic>> {
    let dir = &runtime.toolchain;
    let bytes = &runtime.bytes;
    let read = |name: &str| {
        let path = dir.join(name);
        std::fs::read(&path).map_err(|e| {
            Box::new(
                error(format!(
                    "cannot read `{}` of the runtime: {}",
                    path.display(),
                    puy_host::HostError::from_io(&e).fixed_text()
                ))
                .with_note(format!(
                    "remove `{}` and install it again with `puy toolchain install --target web`",
                    dir.display()
                )),
            )
        })
    };
    let glue = read(crate::toolchain::WEB_GLUE)?;
    let page = String::from_utf8_lossy(&read(crate::toolchain::WEB_PAGE)?).into_owned();
    let standalone = if standalone {
        let template = read(crate::toolchain::WEB_STANDALONE)?;
        Some(String::from_utf8_lossy(&template).into_owned())
    } else {
        None
    };
    if !compress {
        return Ok(WebFiles {
            runtime: bytes.to_vec(),
            glue,
            page,
            stub: None,
            standalone,
        });
    }
    let stub = read(&crate::toolchain::tool_file("puy-stub", "web"))?;
    let packed = puy_exe::compress::pack(bytes).map_err(|why| {
        Box::new(error(format!(
            "cannot compress the runtime `{}`: {why}",
            runtime.path.display()
        )))
    })?;
    Ok(WebFiles {
        runtime: packed,
        glue,
        page,
        stub: Some(stub),
        standalone,
    })
}

/// A file of the package's `web/`: its path under it (with `/`) and its bytes.
struct PageFile {
    path: String,
    bytes: Vec<u8>,
}

/// The files of `web/` of the package at `root` (`docs/spec/build.md` 2.9), read once into
/// `read`: none when it has no folder `web/`. E2515 when one cannot be read.
fn page_dir<'a>(
    root: &str,
    read: &'a mut Vec<(String, Vec<PageFile>)>,
) -> Result<&'a [PageFile], Box<Diagnostic>> {
    let at = match read.iter().position(|(r, _)| r == root) {
        Some(at) => at,
        None => {
            let mut files = Vec::new();
            let dir = format!("{root}web");
            if Path::new(&dir).is_dir() {
                read_page_dir(&dir, "", &mut files)?;
            }
            read.push((root.to_string(), files));
            read.len() - 1
        }
    };
    Ok(&read[at].1)
}

/// Adds the files under the folder `dir` to `files`, with their paths after `rel`. Symbolic links
/// to folders are not followed (a link to a file is copied as the file).
fn read_page_dir(dir: &str, rel: &str, files: &mut Vec<PageFile>) -> Result<(), Box<Diagnostic>> {
    let cannot = |path: &str, e: &std::io::Error| {
        Box::new(error(format!(
            "cannot read `{path}`: {}",
            puy_host::HostError::from_io(e).fixed_text()
        )))
    };
    let entries = std::fs::read_dir(dir).map_err(|e| cannot(dir, &e))?;
    for entry in entries {
        let entry = entry.map_err(|e| cannot(dir, &e))?;
        let path = format!("{dir}/{}", entry.file_name().to_string_lossy());
        let Ok(name) = entry.file_name().into_string() else {
            return Err(Box::new(
                error(format!("the name of `{path}` is not valid UTF-8"))
                    .with_note("the files of `web/` are copied by their names: rename it"),
            ));
        };
        let kind = entry.file_type().map_err(|e| cannot(&path, &e))?;
        let under = format!("{rel}{name}");
        if kind.is_dir() {
            read_page_dir(&path, &format!("{under}/"), files)?;
        } else if kind.is_file() || (kind.is_symlink() && Path::new(&path).is_file()) {
            let bytes = std::fs::read(&path).map_err(|e| cannot(&path, &e))?;
            files.push(PageFile { path: under, bytes });
        }
    }
    Ok(())
}

/// The files of the folder of `job` for `web` (`docs/spec/build.md` 2.9, 7.5): the runtime
/// (`<name>.wasm`), the program (`<name>.puyc`), the glue, the page, and the unpacker of
/// `--compress`, which also compresses the program, with the files of the package's `web/`
/// (`pages`). The page is the `index.html` of `web/`, or else made from the template and kept
/// when the folder has one. E2515 when the program cannot be compressed or a file of `web/` has
/// the name of one of puy.
fn web_output(
    job: &Job,
    b: &Built,
    web: &WebFiles,
    pages: &[PageFile],
) -> Result<Vec<OutFile>, Box<Diagnostic>> {
    let dir = &job.output;
    let name = &job.name;
    let paths: Vec<&str> = pages.iter().map(|p| p.path.as_str()).collect();
    let copied = puy_core::web::page_files(name, &paths)
        .map_err(|clash| Box::new(error(clash.message()).with_note(clash.note())))?;
    let program = match web.stub {
        None => b.puyc.clone(),
        Some(_) => pack_program(name, &b.puyc)?,
    };
    let mut files = vec![
        OutFile::new(&format!("{dir}{name}.wasm"), web.runtime.clone(), false),
        OutFile::new(&format!("{dir}{name}.puyc"), program, false),
        OutFile::new(
            &format!("{dir}{}", puy_core::web::GLUE),
            web.glue.clone(),
            false,
        ),
    ];
    if !copied.has_page {
        files.push(OutFile {
            keep: true,
            ..OutFile::new(
                &format!("{dir}{}", puy_core::web::PAGE),
                puy_core::web::page(&web.page, name).into_bytes(),
                false,
            )
        });
    }
    if let Some(stub) = &web.stub {
        files.push(OutFile::new(
            &format!("{dir}{}", puy_core::web::UNPACKER),
            stub.clone(),
            false,
        ));
    }
    files.extend(copied.files.iter().map(|&i| {
        let page = &pages[i];
        OutFile::new(&format!("{dir}{}", page.path), page.bytes.clone(), false)
    }));
    Ok(files)
}

/// The program `name` compressed with Zstandard (`docs/spec/build.md` 7.5). E2515 when it cannot
/// be.
fn pack_program(name: &str, puyc: &[u8]) -> Result<Vec<u8>, Box<Diagnostic>> {
    puy_exe::compress::pack(puyc).map_err(|why| {
        Box::new(error(format!(
            "cannot compress the program `{name}`: {why}"
        )))
    })
}

/// The page of `job` for `web-standalone` (`docs/spec/build.md` 2.10): the template
/// `standalone.html` filled with the glue, and the compressed runtime and program and the
/// unpacker in Base64, as the Playground's Build of `web-standalone` fills it. E2515 when the
/// program cannot be compressed.
fn standalone_output(
    job: &Job,
    b: &Built,
    web: &WebFiles,
    template: &str,
) -> Result<OutFile, Box<Diagnostic>> {
    let program = pack_program(&job.name, &b.puyc)?;
    let page = puy_core::web::standalone_page(
        template,
        &job.name,
        &String::from_utf8_lossy(&web.glue),
        &web.runtime,
        &program,
        web.stub
            .as_deref()
            .expect("the runtime of `web-standalone` is compressed"),
    );
    Ok(OutFile::new(&job.output, page.into_bytes(), false))
}

/// Whether the package of `job` has a folder `web/` that the output for `target` does not use:
/// the page of `web-standalone` cannot load other files (`docs/spec/build.md` 2.7, 2.10).
fn unused_web_folder(job: &Job, target: Option<&str>) -> bool {
    target == Some(STANDALONE)
        && job
            .package
            .as_ref()
            .is_some_and(|root| Path::new(&format!("{root}web")).is_dir())
}

/// Writes `out`, making its directories; an executable can be run by everyone who can read it.
/// A file to keep that is there already is left as it is.
fn write_output(out: &OutFile) -> std::io::Result<()> {
    let path = out.path.as_str();
    if out.keep && Path::new(path).exists() {
        return Ok(());
    }
    if let Some(dir) = Path::new(path)
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
    {
        std::fs::create_dir_all(dir)?;
    }
    if out.library {
        // A new file: writing over the pages a program has mapped would break it, and macOS keeps
        // the signature of a file it has loaded. Windows replaces none in use, so that the same
        // one is left as it is
        if std::fs::read(path).is_ok_and(|b| b == out.bytes) {
            return Ok(());
        }
        return crate::deps::write_atomically(Path::new(path), &out.bytes);
    }
    std::fs::write(path, &out.bytes)?;
    let executable = out.executable;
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
    wasm: Option<usize>,
    args: &BuildArgs,
    opts: &Options,
) {
    let kind = if args.debug { "debug" } else { "release" };
    let compressed = compressed(args, target);
    let applied = target.is_some_and(|t| t.starts_with("windows-"));
    if opts.format == Format::Text {
        let mut heading = match target {
            Some(target) => format!("building {kind} for {target}"),
            None => format!("building {kind} bytecode"),
        };
        let mut options = Vec::new();
        if compressed {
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
            report_program(job, b, target, applied, wasm);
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
    w.field_bool("compressed", compressed);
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
            match &r.gzip {
                Some((size, sha256)) => {
                    w.field_object("gzip");
                    w.field_number("size", *size);
                    w.field_string("sha256", sha256);
                    w.end_object().end_field();
                }
                None => {
                    w.field_null("gzip");
                }
            }
            w.field_bool("gzip_skipped", r.gzip_skipped.is_some());
            w.end_object();
        }
        w.end_array().end_field();
        match wasm {
            Some(size) => w.field_number("wasm", size),
            None => w.field_null("wasm"),
        };
        w.field_bool("web_unused", unused_web_folder(job, target));
        w.field_array("prebuilt");
        for (i, l) in b.libraries.iter().enumerate() {
            w.begin_object();
            w.field_string("name", &l.name);
            w.field_opt_string("path", b.separate_paths.get(i).map(String::as_str));
            w.end_object();
        }
        w.end_array().end_field();
        match &b.linux {
            Some(linux) => {
                w.field_object("linux_runtime");
                w.field_string("libc", linux.linking.described());
                let glibc = linux.glibc.map(|(major, minor)| format!("{major}.{minor}"));
                w.field_opt_string("glibc", glibc.as_deref());
                w.field_array("extensions");
                for name in &linux.extensions {
                    w.string(name);
                }
                w.end_array().end_field();
                w.end_object().end_field();
            }
            None => {
                w.field_null("linux_runtime");
            }
        }
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    println!("{}", w.finish());
}

/// The line of the report that says how to get the notices to distribute with the outputs made
/// of `runtime` (`docs/spec/build.md` 2.7): the target names the runtime when it was given, or
/// when the runtime is not the one linked statically.
fn notices_note(args: &BuildArgs, runtime: &Runtime) -> String {
    let given = args.target.as_deref();
    let target = match runtime.wanted {
        Some((linking, _)) if linking != Linking::Static || given.is_some() => given
            .or(host_target())
            .map(|t| linking.toolchain(split_target(t).0)),
        _ => given.map(str::to_string),
    };
    let mut command = "puy licenses --with-text --include-toolchain".to_string();
    if let Some(target) = target {
        command.push_str(&format!(" --target {target}"));
    }
    if let Some(file) = args.what.as_deref().filter(|w| is_file(w)) {
        let plain = |c: char| c.is_ascii_alphanumeric() || "._-/\\:".contains(c);
        if !file.chars().all(plain) {
            command.push_str(&format!(" \"{file}\""));
        } else {
            command.push_str(&format!(" {file}"));
        }
    }
    format!("note: to distribute it, add the notices that `{command}` writes")
}

fn report_program(
    job: &Job,
    built: &Built,
    target: Option<&str>,
    applied: bool,
    wasm: Option<usize>,
) {
    eprintln!("built `{}`", job.output);
    if let Some(size) = wasm {
        eprintln!("  wasm: {size} bytes");
    }
    if let Some(linux) = &built.linux {
        eprintln!("  {}", linux.shown());
    }
    if !built.separate_paths.is_empty() {
        let paths: Vec<_> = built
            .separate_paths
            .iter()
            .map(|p| format!("`{p}`"))
            .collect();
        eprintln!("  prebuilt extensions in {}", paths.join(", "));
    } else if built.linux.is_none() && !built.libraries.is_empty() {
        let names: Vec<_> = built.libraries.iter().map(|l| l.name.as_str()).collect();
        eprintln!("  prebuilt extensions: {}", names.join(", "));
    }
    if unused_web_folder(job, target) {
        eprintln!("  web/ not used for {STANDALONE}: the page in one file cannot load its files");
    }
    let target = target.unwrap_or("bytecode");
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
        let stored = built.resources.iter().map(Embedded::stored).sum::<usize>();
        if built.resources.iter().all(|r| r.gzip.is_none()) {
            eprintln!("  resources: {} files, {size} bytes", built.resources.len());
        } else {
            eprintln!(
                "  resources: {} files, {size} bytes (stored: {stored} bytes)",
                built.resources.len()
            );
        }
        for r in &built.resources {
            if let Some((packed, _)) = &r.gzip {
                eprintln!("    gzip {}: {} -> {packed} bytes", r.shown(), r.size);
            } else if let Some(packed) = r.gzip_skipped {
                eprintln!(
                    "    not gzipped {}: {} -> {packed} bytes",
                    r.shown(),
                    r.size
                );
            }
        }
    }
}

/// JSON and TOML basic strings use the same escapes for this representation, with DEL also
/// requiring an escape in TOML.
fn toml_string(value: &str) -> String {
    json_string(value).replace('\u{7f}', "\\u007f")
}
