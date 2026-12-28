//! The `puy` command (requirements §9; per-entry output and exit codes are in
//! `docs/spec/diagnostics.md` chapter 10).
//!
//! Uses `puy-runtime-native` natively and `puy-runtime-wasi` on `wasm32-wasip2`
//! (`docs/design/host-interface.md` 3.6). Argument parsing and the loop are shared.

mod archive;
mod args;
#[cfg(not(target_os = "wasi"))]
mod build;
mod cache;
mod compiled;
mod config;
#[cfg(not(target_os = "wasi"))]
mod custom;
mod deps;
mod diff;
mod doc;
mod edit;
mod extensions;
mod fmt;
mod git;
mod glob;
mod help_diff;
mod http;
mod i18n;
mod init;
mod json;
mod license;
mod licenses;
mod manifest;
#[cfg(not(target_os = "wasi"))]
mod notices;
mod output;
mod pkg;
mod prebuilt;
mod publish;
mod resolve;
mod resources;
mod semver;
#[cfg(not(target_os = "wasi"))]
mod switch;
#[cfg(not(target_os = "wasi"))]
mod task;
mod temporary;
mod test;
mod toolchain;

use std::io::Write;
use std::process::ExitCode;

use args::{Command, Format, Options};
use puy_core::diagnostics::{self, Code, Diagnostic, Severity, Stage};
use puy_core::directives::WarnState;
use puy_core::driver::{CompileOptions, compile};

#[cfg(not(target_os = "wasi"))]
use puy_runtime_native as runtime;
#[cfg(target_os = "wasi")]
use puy_runtime_wasi as runtime;

/// The allocator the executable installs (`#[global_allocator]`): it counts the bytes in use.
pub use runtime::CountingAlloc;
/// An extension crate of a custom `puy` (`docs/spec/build.md` 6.3).
#[cfg(not(target_os = "wasi"))]
pub use runtime::NativeCrate;

/// `puy` with the extensions of the standard library: what its `main` does.
pub fn main() -> ExitCode {
    #[cfg(not(target_os = "wasi"))]
    runtime::continue_start();
    run_main(Ok(()))
}

/// `puy` with the extensions of `crates` after the standard library's: what the `main` of a
/// custom `puy` does (`docs/spec/build.md` 6.3).
#[cfg(not(target_os = "wasi"))]
pub fn main_with(crates: Vec<NativeCrate>) -> ExitCode {
    runtime::continue_start();
    run_main(runtime::install_extensions(crates))
}

/// `puy` after its extensions were installed (`installed`: the message of the E2515 when they
/// could not be).
fn run_main(installed: Result<(), String>) -> ExitCode {
    #[cfg(not(target_os = "wasi"))]
    prebuilt::start::take_over();
    #[cfg(not(target_os = "wasi"))]
    let argv: Vec<std::ffi::OsString> = switch::arguments().collect();
    #[cfg(target_os = "wasi")]
    let argv: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let parsed = args::parse(&argv);
    // Before anything is done, and before the usage errors: the option may be of the version the
    // project is for (`docs/spec/build.md` 8.8)
    #[cfg(not(target_os = "wasi"))]
    if let Some(code) = switch::switch(&argv, &parsed) {
        return ExitCode::from(code);
    }
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    runtime::set_fatal_json(parsed.options.format == Format::Json);
    if let Err(message) = installed {
        let d = Diagnostic::new(Code::E(2515), Severity::Error, message, Stage::Driver);
        output::emit_standalone(&d, &parsed.options, false);
        return ExitCode::from(1);
    }
    // In a project with `[extensions]`, the custom `puy` does what is asked
    // (`docs/spec/build.md` 6.4)
    #[cfg(not(target_os = "wasi"))]
    if let Some(code) = custom::delegate(&parsed) {
        return ExitCode::from(code);
    }
    runtime::launch::install_panic_hook();
    // Run compilation and execution on a thread with a large stack (nesting limit 256 vs. the
    // Rust stack; `docs/design/compiler-pipeline.md` 3.11)
    let code = runtime::launch::run_on_big_stack(move || dispatch(parsed));
    ExitCode::from(code)
}

/// Source input.
enum Source {
    File(String),
    Stdin,
    Eval(String),
}

/// Reads the runtime settings of `command` (all of them in one place, with their table:
/// `runtime::read_settings`) and makes them the process's. `None` for the commands that run no
/// program. An invalid setting is reported as F0006 and prevents the runtime from starting
/// (`Err` with the exit code).
fn runtime_settings(
    command: &Command,
    opts: &Options,
    config: &runtime::RuntimeConfig,
) -> Result<Option<runtime::StartupSettings>, u8> {
    let log = runtime::LogArgs {
        level: opts.log_level.clone(),
        format: opts.log_format,
        output: opts.log_output.clone(),
        json_by_default: opts.format == Format::Json,
    };
    let variable_dump = runtime::VariableDumpArg::Read(opts.variable_dump);
    let trace = runtime::TraceArgs {
        json_by_default: opts.format == Format::Json,
        ..opts.trace.clone()
    };
    // The programs embedded in puy (`puy serve`, the fetching) show no variables, no profile and
    // no trace
    let program = |line_by_default, runtime_info, variable_dump, profile, trace| {
        runtime::SettingsFor::Program {
            stdout_buffering: opts.stdout_buffering,
            line_by_default,
            log: log.clone(),
            runtime_info,
            variable_dump,
            profile,
            trace,
        }
    };
    let ignored = runtime::VariableDumpArg::Ignored;
    let run = match command {
        // Only `puy run` writes the runtime information, and not on WASI
        // (`docs/spec/stdlib/Puy.Runtime/README.md` 5.6)
        Command::Run { .. } if cfg!(target_os = "wasi") => {
            // Nor the profile: there is no thread for its clock
            program(
                false,
                runtime::RuntimeInfoArg::Ignored,
                variable_dump,
                None,
                Some(trace),
            )
        }
        Command::Run { .. } => program(
            false,
            runtime::RuntimeInfoArg::Read(opts.runtime_info),
            variable_dump,
            Some(opts.profile.clone()),
            Some(trace),
        ),
        // A server's log is seen line by line (`docs/spec/serve.md` 3)
        Command::Serve(_) => program(true, runtime::RuntimeInfoArg::Ignored, ignored, None, None),
        Command::Fetch(_) => program(false, runtime::RuntimeInfoArg::Ignored, ignored, None, None),
        Command::Test(args) => {
            let (seed, from_argument) = match args.seed {
                Some(seed) => (seed, true),
                None => match test::run_seed() {
                    Ok(seed) => (seed, false),
                    Err(e) => {
                        output::emit_fatal("F0001", &e, opts);
                        return Err(101);
                    }
                },
            };
            runtime::SettingsFor::Tests {
                seed,
                from_argument,
                // The log's format is independent of the test report's format.
                log: runtime::LogArgs {
                    json_by_default: false,
                    ..log
                },
                // The benchmarks are not slowed down by it (`docs/spec/exceptions.md` 7.3)
                variable_dump: if args.bench.is_some() {
                    ignored
                } else {
                    variable_dump
                },
                profile: opts.profile.clone(),
                trace,
            }
        }
        _ => return Ok(None),
    };
    runtime::launch::startup_settings(config, &run, &output::reporter(opts)).map(Some)
}

fn dispatch(parsed: args::Parsed) -> u8 {
    let opts = parsed.options;
    // The manifest of what is run is read first: its `[runtime]` is among the runtime settings
    // (`docs/spec/packages.md` 2.2)
    let mut program = None;
    let mut package = None;
    let mut script = None;
    let config = match &parsed.command {
        Command::Run { source, .. } => match read_program(source, &opts) {
            Ok(p) => program.insert(p).loaded.runtime(),
            Err(code) => return code,
        },
        Command::Test(args) => {
            package = manifest::load_package();
            // Outside a package, the tests follow the inline metadata of the script next to
            // them (`docs/spec/packages.md` 12)
            if package.is_none() {
                match test::script_metadata(args, &opts) {
                    Ok(m) => script = m,
                    Err(code) => return code,
                }
            }
            package
                .as_ref()
                .or(script.as_ref().map(|s| &s.loaded))
                .map(manifest::Loaded::runtime)
                .unwrap_or_default()
        }
        _ => runtime::RuntimeConfig::new(),
    };
    let settings = match runtime_settings(&parsed.command, &opts, &config) {
        Ok(settings) => settings,
        Err(code) => return code,
    };
    match parsed.command {
        Command::Help(text) => {
            print!("{text}");
            0
        }
        Command::Version => {
            println!(
                "{}",
                version_line(
                    puy_core::VERSION,
                    env!("PUY_COMMIT"),
                    env!("PUY_DIRTY") == "1",
                    env!("PUY_BUILD_TARGET"),
                    // the same name `puy-runtime --describe` and `Puy.Runtime` report
                    puy_host::runtime_build(),
                )
            );
            0
        }
        Command::Run {
            source,
            args: prog_args,
        } => run(
            &source,
            program.expect("read for `run`"),
            prog_args,
            &opts,
            settings.expect("read for `run`"),
        ),
        Command::Check { source, dump } => check(source, dump, &opts),
        Command::Fix { file } => fix(&file, &opts),
        Command::Fmt(args) => fmt::fmt(&args, &opts),
        Command::Explain { code } => explain(&code),
        Command::Doc { name } => doc::doc(&name, &opts),
        Command::ApiDump => doc::api_dump(&opts),
        Command::HelpDiff(words) => help_diff::run(&words),
        Command::Test(args) => test::test(
            &args,
            package,
            script,
            &opts,
            settings.expect("read for `test`"),
        ),
        Command::Serve(args) => serve(&args, &opts, settings.expect("read for `serve`")),
        Command::Fetch(args) => fetch(args, &opts, settings.expect("read for the fetching")),
        Command::I18n(args) => i18n::run(&args, &opts),
        Command::Sync => sync("sync", deps::Upgrade::None, &opts),
        Command::Lock {
            upgrade,
            script: None,
        } => sync("lock", upgrade, &opts),
        Command::Lock {
            upgrade,
            script: Some(path),
        } => lock_script(&path, upgrade, &opts),
        Command::Add(args) => pkg::add(&args, &opts),
        Command::Remove { name, member } => pkg::remove(&name, member.as_deref(), &opts),
        #[cfg(not(target_os = "wasi"))]
        Command::Task { name, args } => task::task(name.as_deref(), &args, &opts),
        // WASI starts no process (`docs/spec/diagnostics.md` 10.1)
        #[cfg(target_os = "wasi")]
        Command::Task { .. } => {
            eprintln!("error: `task` is not available on this target");
            2
        }
        Command::Init(args) => init::init(&args, &opts),
        Command::Publish(args) => publish::publish(&args, &opts),
        Command::Cache(command) => cache::run(command, &opts),
        Command::Toolchain(command) => toolchain::run(&command, &opts),
        Command::Licenses(args) => licenses::licenses(&args, &opts),
        Command::Extensions => extensions::list(&opts),
        #[cfg(not(target_os = "wasi"))]
        Command::ExtensionsPack(args) => prebuilt::pack::pack(&args, &opts),
        #[cfg(not(target_os = "wasi"))]
        Command::DescribeExtension(path) => prebuilt::pack::describe(&path),
        // WASI loads no libraries (`docs/spec/build.md` 6.10)
        #[cfg(target_os = "wasi")]
        Command::ExtensionsPack(_) | Command::DescribeExtension(_) => {
            eprintln!("error: `extensions pack` is not available on this target");
            2
        }
        #[cfg(not(target_os = "wasi"))]
        Command::Build(args) => build::build(&args, &opts),
        // A command the target cannot run is a usage error (`docs/spec/diagnostics.md` 10.1)
        #[cfg(target_os = "wasi")]
        Command::Build(args) => {
            // Nothing is built: the runtime to attach to is native (`docs/spec/build.md` 2.5)
            drop(args);
            eprintln!("error: `build` is not available on this target");
            2
        }
        Command::Unavailable(name) => {
            eprintln!("puy: `{name}` is not available in this release");
            2
        }
    }
}

/// Reads the source. Failure is F0002 (10.5).
fn read_source(
    source: &Source,
    opts: &Options,
    to_stdout: bool,
) -> Result<(String, Vec<u8>, Option<String>), u8> {
    let (path, bytes, script_name) = match source {
        Source::File(p) => match runtime::read_source_file(p) {
            Ok(b) => (p.clone(), b, puy_core::driver::script_name_of(p)),
            Err(e) => {
                let d = Diagnostic::new(
                    Code::F(2),
                    Severity::Error,
                    format!("cannot read `{p}`: {}", e.fixed_text()),
                    Stage::Driver,
                );
                output::emit_standalone(&d, opts, to_stdout);
                return Err(2);
            }
        },
        Source::Stdin => match runtime::read_stdin_all() {
            Ok(b) => ("<stdin>".to_string(), b, None),
            Err(e) => {
                let d = Diagnostic::new(
                    Code::F(2),
                    Severity::Error,
                    format!("cannot read `<stdin>`: {}", e.fixed_text()),
                    Stage::Driver,
                );
                output::emit_standalone(&d, opts, to_stdout);
                return Err(2);
            }
        },
        Source::Eval(text) => ("<eval>".to_string(), text.as_bytes().to_vec(), None),
    };
    Ok((path, bytes, script_name))
}

/// What a file is compiled with ([`compile_options_with`]).
struct Compilation {
    options: CompileOptions,
    provider: deps::PackageProvider,
    /// Where the files of the program are ([`resource_plan`])
    plan: Option<resources::Plan>,
    /// The prebuilt extensions of the project (`docs/spec/build.md` 6.9)
    prebuilt: Vec<prebuilt::Prebuilt>,
}

fn compile_options(
    path: &str,
    bytes: &[u8],
    script_name: Option<String>,
    opts: &Options,
) -> Result<(CompileOptions, deps::PackageProvider), Unprepared> {
    // `puy.toml` or the inline metadata (E2507, E2513, E2514)
    let loaded = manifest::load_for_file(path, bytes);
    compile_options_with(path, bytes, script_name, loaded, opts).map(|c| (c.options, c.provider))
}

/// The dependencies that could not be prepared (E2512, E2510): their diagnostics, which point
/// into the manifests (the files numbered from `FileId(1)`), stop before compiling.
struct Unprepared {
    diagnostics: Vec<Diagnostic>,
    files: Vec<(String, Vec<u8>)>,
}

impl Unprepared {
    /// Reports the diagnostics, the compiled file `path` (`bytes`) being `FileId(0)`.
    fn emit(&self, path: &str, bytes: &[u8], opts: &Options, to_stdout: bool) -> u8 {
        let mut sources = puy_core::source::SourceMap::new();
        sources.add(puy_core::source::SourceFile::new(path, bytes.to_vec()));
        for (shown, b) in &self.files {
            sources.add(puy_core::source::SourceFile::new(shown.clone(), b.clone()));
        }
        output::emit_diagnostics(&self.diagnostics, &sources, opts, to_stdout, None);
        1
    }
}

/// The options of preparing the dependencies for a compilation (`docs/spec/packages.md` 9.1).
fn deps_options(opts: &Options) -> deps::Options {
    deps::Options {
        locked: opts.locked,
        upgrade: deps::Upgrade::None,
        always_write: false,
        fetch: true,
        dependency_warnings: opts.dependency_warnings,
        report: opts.format == Format::Text,
        record: false,
        defer_lock: false,
        refresh: false,
        offline: opts.offline || config::offline_by_environment(),
        member_text: None,
    }
}

/// The options of compiling `path` (`bytes`) with what was read of its manifest: its diagnostics
/// are rendered with the others, and its `[warnings]` apply. The dependencies of the package, or
/// of the script's inline metadata, are resolved and fetched first (`docs/spec/packages.md` 1.5,
/// 9.1).
fn compile_options_with(
    path: &str,
    bytes: &[u8],
    script_name: Option<String>,
    mut loaded: manifest::Loaded,
    opts: &Options,
) -> Result<Compilation, Unprepared> {
    let mut package = manifest::find_package_root(path).map(|mut root| {
        root.unit_prefix = loaded.unit_prefix();
        root
    });
    let mut provider = deps::PackageProvider::default();
    let mut all_packages = Vec::new();
    let mut prebuilt = Vec::new();
    // A file of a workspace root sees every member (`docs/spec/packages.md` 8.3)
    let at_root = loaded.at_workspace_root();
    if let (Some(root), Some(m)) = (&mut package, &loaded.manifest)
        && (m.package.is_some() || at_root)
    {
        let prefix = puy_core::driver::root_prefix(path, root.levels);
        let ws = loaded.workspace.as_ref();
        match deps::prepare_for(&prefix, m, ws, &mut loaded.files, 1, &deps_options(opts)) {
            Ok(p) => {
                root.packages = p.packages;
                root.dependencies = p.dependencies;
                root.script = at_root;
                provider = p.provider;
                all_packages = p.all;
                prebuilt = p.prebuilt;
            }
            Err(f) => {
                return Err(Unprepared {
                    diagnostics: loaded
                        .diagnostics
                        .into_iter()
                        .chain(f.diagnostics)
                        .collect(),
                    files: loaded.files,
                });
            }
        }
    } else if package.is_none()
        && let Some(m) = &loaded.manifest
        && let Some((_, metadata)) = manifest::inline_metadata(bytes)
    {
        match deps::prepare_script(path, m, metadata, &mut loaded.files, 1, &deps_options(opts)) {
            Ok(p) => package = script_root(p, &mut provider),
            Err(f) => {
                return Err(Unprepared {
                    diagnostics: loaded
                        .diagnostics
                        .into_iter()
                        .chain(f.diagnostics)
                        .collect(),
                    files: loaded.files,
                });
            }
        }
    }
    // The files of the program and its dependency packages (`docs/spec/build.md` 5.1,
    // `docs/spec/packages.md` 10), the patterns that name none and the files of `overrides/`
    // that replace none
    let plan = resource_plan(path, &loaded).map(|p| {
        let p = match &package {
            Some(root) => p.with_dependencies(&root.packages, &provider),
            None => p,
        };
        // A member also sees the `overrides/` of its workspace root (`docs/spec/packages.md`
        // 10.3)
        match &loaded.workspace {
            Some(ws) if ws.member.is_some() => p.with_workspace(&ws.root, &all_packages, &provider),
            _ => p,
        }
    });
    if let Some(plan) = &plan {
        let state = |code| {
            loaded
                .warnings
                .iter()
                .find(|(c, _)| *c == code)
                .map(|(_, s)| *s)
        };
        let (glob, overrides) = (state(Code::W(39)), state(Code::W(37)));
        loaded.diagnostics.extend(plan.unmatched(glob));
        loaded
            .diagnostics
            .extend(plan.unmatched_overrides(overrides));
    }
    let options = CompileOptions {
        build: puy_core::directives::BuildConfig {
            release: false,
            test: false,
            defines: opts.defines.clone(),
            warnings: loaded.warnings.clone(),
            ..Default::default()
        },
        extra_diagnostics: loaded.diagnostics,
        script_name,
        extra_files: loaded.files,
        package,
        run: false,
        extensions: prebuilt::extension_set(&prebuilt),
        build_info: None,
        resources: None,
        variable_dump: false,
        coverage: false,
    };
    Ok(Compilation {
        options,
        provider,
        plan,
        prebuilt,
    })
}

/// Where the files of the program `path` are and the patterns that name them
/// (`docs/spec/build.md` 5.1): the root of its package with `resources` of `[package]`,
/// `[executable]` and its own `[executable.<name>]` (for `bin/<name>.pas`), or the directory of a
/// script with `resources` of its inline metadata. `None` without either, or when the manifest
/// has errors.
fn resource_plan(path: &str, loaded: &manifest::Loaded) -> Option<resources::Plan> {
    let m = loaded.manifest.as_ref()?;
    let (root, program, inline) = program_root(path);
    resources::Plan::new(&root, m, program.as_deref(), inline)
}

/// The root the paths of the manifest of the program `path` are relative to, as a prefix (empty,
/// or ending with `/`): the root of its package, with its name when it is `bin/<name>.pas` (for
/// `[executable.<name>]`), or the directory of a script (`true`: the manifest is its inline
/// metadata).
fn program_root(path: &str) -> (String, Option<String>, bool) {
    match manifest::find_package_root(path) {
        Some(root) => {
            let prefix = puy_core::driver::root_prefix(path, root.levels);
            let program = root
                .file
                .as_deref()
                .and_then(|f| f.strip_prefix("bin/"))
                .and_then(|f| f.strip_suffix(".pas"))
                .filter(|f| !f.contains('/'))
                .map(str::to_string);
            (prefix, program, false)
        }
        // Outside a package, the manifest is the script's inline metadata
        None => (puy_core::driver::root_prefix(path, 0), None, true),
    }
}

/// The root of the dependencies of a script (`docs/spec/packages.md` 1.5): `None` when it has
/// none, so that a script without dependencies compiles as before. `provider` becomes the one
/// that reads their archives.
fn script_root(
    prepared: deps::Prepared,
    provider: &mut deps::PackageProvider,
) -> Option<puy_core::driver::PackageRoot> {
    if prepared.packages.is_empty() {
        return None;
    }
    *provider = prepared.provider;
    Some(puy_core::driver::PackageRoot {
        levels: 0,
        file: None,
        unit_prefix: None,
        packages: prepared.packages,
        dependencies: prepared.dependencies,
        script: true,
    })
}

/// The options of a compilation of the test units of a package (`puy test`; `docs/spec/test.md`
/// 2): no inline metadata, the package's `[warnings]`, and `Assert` always on
/// (`docs/spec/directives.md` 2.5).
fn compile_options_for_package(
    package: Option<puy_core::driver::PackageRoot>,
    warnings: Vec<(Code, puy_core::directives::WarnState)>,
    prebuilt: &[prebuilt::Prebuilt],
    opts: &Options,
) -> CompileOptions {
    CompileOptions {
        build: puy_core::directives::BuildConfig {
            release: false,
            test: true,
            defines: opts.defines.clone(),
            warnings,
            ..Default::default()
        },
        extra_diagnostics: Vec::new(),
        script_name: None,
        extra_files: Vec::new(),
        package,
        run: false,
        extensions: prebuilt::extension_set(prebuilt),
        build_info: None,
        resources: None,
        variable_dump: false,
        coverage: false,
    }
}

/// The program `puy run` runs, read with its manifest.
struct Program {
    path: String,
    bytes: Vec<u8>,
    script_name: Option<String>,
    loaded: manifest::Loaded,
}

/// Reads the program of `puy run` and its manifest (F0002 when it cannot be read).
fn read_program(source: &Source, opts: &Options) -> Result<Program, u8> {
    let (path, bytes, script_name) = read_source(source, opts, false)?;
    let loaded = manifest::load_for_file(&path, &bytes);
    Ok(Program {
        path,
        bytes,
        script_name,
        loaded,
    })
}

fn run(
    source: &Source,
    program: Program,
    prog_args: Vec<String>,
    opts: &Options,
    settings: runtime::StartupSettings,
) -> u8 {
    let Program {
        path,
        bytes,
        script_name,
        loaded,
    } = program;
    let build_info = build_info(source, &loaded, false);
    let fixed = fixed_libc(&path, &loaded);
    // The program read from the standard input, for the `puy` the command may be handed over to
    let stdin = matches!(source, Source::Stdin).then(|| bytes.clone());
    let progress = || Progress {
        stdin: stdin.as_deref(),
        member: None,
    };
    let Compilation {
        options: mut co,
        mut provider,
        plan,
        prebuilt,
    } = match compile_options_with(&path, &bytes, script_name, loaded, opts) {
        Ok(c) => c,
        Err(u) => return u.emit(&path, &bytes, opts, false),
    };
    // The prebuilt extensions the program uses (`docs/spec/build.md` 6.11)
    let linked = |module: &puy_core::bytecode::Module| {
        prebuilt::link::linked(&prebuilt, module, prebuilt::host_target(), fixed.as_ref())
    };
    // `puy run` reads the files from the disk (`docs/spec/build.md` 5.3)
    let mut settings = settings;
    settings.resources =
        plan.map(|p| std::sync::Arc::new(p.disk()) as std::sync::Arc<dyn puy_host::Resources>);
    co.run = true;
    co.variable_dump = settings.needs_variables();
    co.build_info = Some(build_info);
    if let Some(args) = self_arguments(source, opts) {
        runtime::set_self_arguments(args);
    }
    let mut argv = vec![match source {
        Source::File(p) => p.clone(),
        _ => String::new(),
    }];
    argv.extend(prog_args);
    // The module compiled before from the same inputs (`docs/spec/packages.md` 13): only for a
    // file, which a later run can compare
    let entry = if opts.no_cache || !matches!(source, Source::File(_)) {
        None
    } else {
        compiled::Key::new("run").and_then(|mut key| {
            key.input(&path, &bytes);
            key.options(&co);
            key.entry()
        })
    };
    if let Some(module) = entry.as_ref().and_then(|e| e.lookup(&mut provider)) {
        let linked = linked(&module);
        let failed = hand_over(&linked, progress(), opts);
        if let Err(code) = load_prebuilt(linked, failed, opts) {
            return code;
        }
        let module = std::sync::Arc::new(module);
        return runtime::launch::run_program(module, argv, &output::reporter(opts), settings);
    }
    let mut recorder = compiled::Recorder::new(&mut provider);
    let out = compile(&path, bytes, &mut recorder, &co);
    let has_errors = out.diagnostics.iter().any(|d| d.is_error());
    // Only a compilation without diagnostics is kept, so that a run shows the same whether the
    // module came from the cache or not
    if out.diagnostics.is_empty()
        && let Some(bytes) = &out.module
        && let Some(e) = &entry
        && e.store(recorder, bytes)
    {
        cache::clean_automatically();
    }
    // Before the diagnostics: the `puy` the command is handed over to compiles and reports them
    let linked = match &out.stages.module {
        Some(module) if !has_errors => linked(module),
        _ => Ok(None),
    };
    let failed = hand_over(&linked, progress(), opts);
    if !out.diagnostics.is_empty() {
        output::emit_diagnostics(
            &out.diagnostics,
            &out.sources,
            opts,
            false,
            matches!(source, Source::File(_)).then_some(out.files.as_slice()),
        );
    }
    if has_errors {
        return 1;
    }
    let Some(bytes) = out.module else { return 1 };
    if let Err(code) = load_prebuilt(linked, failed, opts) {
        return code;
    }
    runtime::launch::execute(&bytes, argv, &output::reporter(opts), settings)
}

#[cfg(not(target_os = "wasi"))]
use prebuilt::start::Progress;

/// What of a command was done before it is handed over, which it is not on WASI.
#[cfg(target_os = "wasi")]
#[derive(Default, Clone, Copy)]
#[expect(dead_code, reason = "nothing is handed over")]
struct Progress<'a> {
    stdin: Option<&'a [u8]>,
    member: Option<(usize, u8)>,
}

/// The tests a `puy` handed over ([`prebuilt::start::tests_left`]).
fn tests_left() -> Option<(usize, u8)> {
    #[cfg(not(target_os = "wasi"))]
    return prebuilt::start::tests_left();
    #[cfg(target_os = "wasi")]
    None
}

/// What a program needs of its prebuilt extensions ([`prebuilt::link::linked`]).
type LinkedResult<'p> = Result<Option<prebuilt::link::Linked<'p>>, Box<Diagnostic>>;

/// The libc `linux-libc` of `[executable]` asks for, for the program `path`.
#[cfg(not(target_os = "wasi"))]
fn fixed_libc(path: &str, loaded: &manifest::Loaded) -> Option<prebuilt::link::Fixed> {
    let (_, program, _) = program_root(path);
    loaded
        .manifest
        .as_ref()?
        .executable_of(program.as_deref(), &manifest::ExecutableKeys::default())
        .fixed_libc()
}

#[cfg(target_os = "wasi")]
fn fixed_libc(_: &str, _: &manifest::Loaded) -> Option<prebuilt::link::Fixed> {
    None
}

/// Hands the command over to the `puy` that loads the libraries of `linked`, when this one does
/// not (`docs/spec/build.md` 6.11): returns only when there is nothing to hand over, or with why
/// it cannot be.
#[cfg(not(target_os = "wasi"))]
fn hand_over(linked: &LinkedResult, progress: Progress, opts: &Options) -> Option<Box<Diagnostic>> {
    match linked {
        Ok(Some(linked)) if !linked.here() => Some(linked.hand_over(progress, opts)),
        _ => None,
    }
}

#[cfg(target_os = "wasi")]
fn hand_over(_: &LinkedResult, _: Progress, _: &Options) -> Option<Box<Diagnostic>> {
    None
}

/// Loads the libraries of `linked` into this process, unless there are none, or reports why they
/// cannot be (or `failed`, why the command could not be handed over): `Err` with the exit code.
fn load_prebuilt(
    linked: LinkedResult,
    failed: Option<Box<Diagnostic>>,
    opts: &Options,
) -> Result<(), u8> {
    prebuilt_loaded(linked, failed).map_err(|(d, code)| {
        output::emit_standalone_with_notes(&d, opts);
        code
    })
}

/// [`load_prebuilt`] without the report: the diagnostic and the exit code.
fn prebuilt_loaded(
    linked: LinkedResult,
    failed: Option<Box<Diagnostic>>,
) -> Result<(), (Box<Diagnostic>, u8)> {
    let linked = linked.map_err(|d| (d, 1))?;
    match (failed, linked) {
        (Some(d), _) => Err((d, 1)),
        #[cfg(not(target_os = "wasi"))]
        (None, Some(linked)) => linked.load(),
        // No library is loaded on WASI: `linked` is an error there
        #[cfg(target_os = "wasi")]
        (None, Some(_)) => Ok(()),
        (None, None) => Ok(()),
    }
}

/// This `puy` as the user started it, to start it again.
fn own_executable() -> std::io::Result<std::path::PathBuf> {
    #[cfg(not(target_os = "wasi"))]
    return prebuilt::start::executable();
    #[cfg(target_os = "wasi")]
    current_exe()
}

/// The file of this `puy`.
fn current_exe() -> std::io::Result<std::path::PathBuf> {
    #[cfg(not(target_os = "wasi"))]
    return puy_unpack::executable::current_exe();
    #[cfg(target_os = "wasi")]
    std::env::current_exe()
}

/// What follows `puy` to run the program of `puy run` once more (`TRuntime.SelfCommand`;
/// `docs/spec/stdlib/Puy.Runtime/README.md` 7): `run`, the options as they were written and the
/// entry file made absolute (the program may change its working directory), or the options and
/// `-e` with its statements; then `--`, so that every argument after it is the program's. `None`
/// for a program read from standard input, which cannot be read again.
fn self_arguments(source: &Source, opts: &Options) -> Option<Vec<String>> {
    match source {
        Source::File(path) => Some(runtime::run_self_arguments(&opts.written, path)),
        Source::Eval(stmts) => Some(
            opts.written
                .iter()
                .cloned()
                .chain(["-e".to_string(), stmts.clone(), "--".to_string()])
                .collect(),
        ),
        Source::Stdin => None,
    }
}

/// The build information and the runtime settings a program compiled from `source` carries
/// (section 8 of `.puyc`; `docs/spec/build.md` 1.4): its package, its name (the file's, without
/// the extension), this toolchain, and `[runtime]` of what was read with it.
fn build_info(
    source: &Source,
    loaded: &manifest::Loaded,
    release: bool,
) -> puy_core::bytecode::BuildSection {
    let package = loaded.manifest.as_ref().and_then(|m| m.package.as_ref());
    let program = match source {
        Source::File(p) => std::path::Path::new(p)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        Source::Stdin | Source::Eval(_) => String::new(),
    };
    puy_core::bytecode::BuildSection {
        release,
        package: package.map(|p| p.name.clone()).unwrap_or_default(),
        package_version: package
            .and_then(|p| p.version.as_ref())
            .map(ToString::to_string)
            .unwrap_or_default(),
        program,
        toolchain_version: puy_core::VERSION.to_string(),
        toolchain_commit: env!("PUY_COMMIT").to_string(),
        toolchain_dirty: env!("PUY_DIRTY") == "1",
        settings: loaded.runtime().into_iter().collect(),
    }
}

/// The line `puy --version` writes (`docs/spec/diagnostics.md` 10.1): the version, then in
/// parentheses the commit it was built from (its first 9 digits, `-dirty` when the working tree
/// had changes; left out outside a Git checkout), the target triple and the Cargo profile, so that
/// a report tells a debug build or a `musl` / `msvc` build apart.
fn version_line(version: &str, commit: &str, dirty: bool, target: &str, profile: &str) -> String {
    let mut parts = Vec::new();
    if !commit.is_empty() {
        let short = commit.get(..9).unwrap_or(commit);
        parts.push(if dirty {
            format!("{short}-dirty")
        } else {
            short.to_string()
        });
    }
    parts.push(target.to_string());
    parts.push(profile.to_string());
    format!("puy {version} ({})", parts.join(", "))
}

/// The program of `puy serve` (`docs/spec/serve.md`), compiled at each run.
#[cfg(not(target_os = "wasi"))]
const SERVE_PROGRAM: &str = include_str!("serve.pas");

/// WASI has no sockets (`docs/spec/serve.md` 1): a command the target cannot run is a usage
/// error (`docs/spec/diagnostics.md` 10.1).
#[cfg(target_os = "wasi")]
fn serve(_args: &args::ServeArgs, _opts: &Options, _settings: runtime::StartupSettings) -> u8 {
    eprintln!("error: `serve` is not available on this target");
    2
}

/// `puy serve`: runs the embedded program with the checked arguments (`docs/spec/serve.md` 2).
/// The program does not read `puy.toml` or inline metadata.
#[cfg(not(target_os = "wasi"))]
fn serve(args: &args::ServeArgs, opts: &Options, settings: runtime::StartupSettings) -> u8 {
    let mut argv = vec![
        String::new(),
        args.directory.clone(),
        args.bind.to_string(),
        args.port.to_string(),
        if args.listing {
            "listing"
        } else {
            "no-listing"
        }
        .to_string(),
        if args.index_for_missing {
            "index-for-missing"
        } else {
            "no-index-for-missing"
        }
        .to_string(),
    ];
    // The PEM files of HTTPS; none means HTTP
    if let Some((cert, key)) = &args.tls {
        argv.push(cert.clone());
        argv.push(key.clone());
    }
    run_embedded("<serve>", SERVE_PROGRAM, "puy serve", argv, opts, settings)
}

/// The hidden command that fetches over HTTP for the HTTP indexes (`http`;
/// `docs/spec/packages.md` 6.6): runs the embedded program with the arguments puy gave.
#[cfg(not(target_os = "wasi"))]
fn fetch(args: Vec<String>, opts: &Options, settings: runtime::StartupSettings) -> u8 {
    let argv = std::iter::once(String::new()).chain(args).collect();
    run_embedded(
        "<fetch>",
        http::PROGRAM,
        "the fetching",
        argv,
        opts,
        settings,
    )
}

/// WASI has no sockets: there is nothing to fetch with.
#[cfg(target_os = "wasi")]
fn fetch(_args: Vec<String>, _opts: &Options, _settings: runtime::StartupSettings) -> u8 {
    eprintln!("error: fetching over HTTP is not available on this target");
    2
}

/// Compiles and runs a program embedded in puy (`name` for its diagnostics, `what` for the
/// internal error when it does not compile) with `argv`. It does not read `puy.toml` or inline
/// metadata.
#[cfg(not(target_os = "wasi"))]
fn run_embedded(
    name: &str,
    program: &str,
    what: &str,
    argv: Vec<String>,
    opts: &Options,
    settings: runtime::StartupSettings,
) -> u8 {
    let co = CompileOptions {
        build: puy_core::directives::BuildConfig {
            release: false,
            test: false,
            defines: Vec::new(),
            ..Default::default()
        },
        extra_diagnostics: Vec::new(),
        script_name: None,
        extra_files: Vec::new(),
        package: None,
        run: true,
        extensions: runtime::extensions(),
        build_info: None,
        resources: None,
        variable_dump: false,
        coverage: false,
    };
    let mut provider = runtime::FileSourceProvider;
    let out = compile(name, program.as_bytes().to_vec(), &mut provider, &co);
    let Some(bytes) = out
        .module
        .filter(|_| !out.diagnostics.iter().any(|d| d.is_error()))
    else {
        // The embedded program always compiles; a failure is a bug of the toolchain
        output::emit_diagnostics(&out.diagnostics, &out.sources, opts, false, None);
        output::emit_fatal(
            "F0001",
            &format!("internal error: the program of {what} does not compile"),
            opts,
        );
        return 101;
    };
    runtime::launch::execute(&bytes, argv, &output::reporter(opts), settings)
}

fn check(source: Source, dump: Option<args::Dump>, opts: &Options) -> u8 {
    let (path, bytes, script_name) = match read_source(&source, opts, true) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let loaded = manifest::load_for_file(&path, &bytes);
    let Compilation {
        options: mut co,
        mut provider,
        plan,
        ..
    } = match compile_options_with(&path, &bytes, script_name, loaded, opts) {
        Ok(c) => c,
        Err(u) => return u.emit(&path, &bytes, opts, true),
    };
    if let Some(plan) = &plan {
        check_translations(&path, plan, &mut co);
    }
    let out = compile(&path, bytes, &mut provider, &co);
    let has_errors = out.diagnostics.iter().any(|d| d.is_error());
    // A unit has no entry, so no module to dump (`docs/spec/units.md` 8.3); a test unit has one
    // (`docs/spec/attributes.md` 5.2)
    if out.is_unit && !out.is_test && matches!(dump, Some(args::Dump::Ir | args::Dump::Bytecode)) {
        eprintln!("error: `--dump ir` and `--dump bytecode` need a program; `{path}` is a unit");
        return 2;
    }
    match dump {
        Some(args::Dump::Tokens) => {
            if let Some(tokens) = &out.stages.tokens {
                let bytes = &out.sources.get(puy_core::source::FileId(0)).bytes;
                print!("{}", puy_core::lexer::dump_tokens(tokens, bytes));
            }
        }
        Some(args::Dump::Cst) => {
            if let Some(cst) = &out.stages.cst {
                print!("{}", puy_core::parser::dump_cst(cst));
            }
        }
        Some(args::Dump::Hir) => {
            if let Some(p) = &out.stages.hir {
                let src = out.sources.get(puy_core::source::FileId(0));
                print!("{}", puy_core::sema::dump::dump_hir(p, src));
            }
        }
        Some(args::Dump::Ir) => {
            if !has_errors && let Some(m) = &out.stages.ir {
                print!("{}", puy_core::ir::dump_ir(m));
            }
        }
        Some(args::Dump::Bytecode) => {
            if !has_errors && let Some(m) = &out.stages.module {
                print!("{}", puy_core::bytecode::disassemble(m));
            }
        }
        None => {}
    }
    let _ = std::io::stdout().flush();
    output::emit_diagnostics(
        &out.diagnostics,
        &out.sources,
        opts,
        true,
        matches!(source, Source::File(_)).then_some(out.files.as_slice()),
    );
    if has_errors { 1 } else { 0 }
}

/// W0045 for the errors and warnings that `puy i18n check` finds in the translations of
/// `[translations]` of the package of `path`, checked without a template
/// (`docs/spec/packages.md` 10.4), unless `[warnings]` turns it off. A translation with a problem
/// at a place joins the files of the diagnostics.
fn check_translations(path: &str, plan: &resources::Plan, co: &mut CompileOptions) {
    let state = co
        .build
        .warnings
        .iter()
        .find(|(c, _)| *c == Code::W(45))
        .map(|(_, s)| *s);
    if state == Some(WarnState::Off) {
        return;
    }
    let prefix = program_root(path).0;
    for rel in plan.translation_files() {
        let shown = format!("{prefix}{rel}");
        let (bytes, problems) = i18n::check::translation_problems(&shown);
        if problems.is_empty() {
            continue;
        }
        let mut file = None;
        for p in problems {
            let mut d = if p.line == 0 {
                Diagnostic::warning(
                    Code::W(45),
                    format!("`{shown}`: {}", p.message),
                    Stage::Driver,
                )
            } else {
                let id = *file.get_or_insert_with(|| {
                    co.extra_files.push((shown.clone(), bytes.clone()));
                    puy_core::source::FileId(co.extra_files.len() as u32)
                });
                let range = place_range(&bytes, p.line, p.column);
                Diagnostic::warning(Code::W(45), p.message, Stage::Driver)
                    .with_primary(puy_core::source::Span::new(id, range), "")
            };
            if state != Some(WarnState::Error) {
                d = d.with_note("disable with `invalid-translation = \"off\"` in `[warnings]`");
            }
            co.extra_diagnostics.push(d);
        }
    }
}

/// The range of the character at `line` and `column` (from 1, the column in Unicode scalar
/// values) of the text `bytes`, empty at the end of a line or of the text.
fn place_range(bytes: &[u8], line: usize, column: usize) -> puy_core::source::TextRange {
    let mut start = bytes
        .split_inclusive(|&b| b == b'\n')
        .take(line.saturating_sub(1))
        .map(<[u8]>::len)
        .sum::<usize>();
    // A leading BOM is not counted in the columns
    if line == 1 && bytes.starts_with("\u{feff}".as_bytes()) {
        start += 3;
    }
    let text = String::from_utf8_lossy(&bytes[start.min(bytes.len())..]);
    let rest = text.split('\n').next().unwrap_or("");
    let at: usize = rest
        .chars()
        .take(column.saturating_sub(1))
        .map(char::len_utf8)
        .sum();
    let len = rest[at..]
        .chars()
        .next()
        .filter(|c| *c != '\r')
        .map_or(0, char::len_utf8);
    let from = start + at;
    puy_core::source::TextRange::new((from as u32).into(), ((from + len) as u32).into())
}

fn fix(file: &str, opts: &Options) -> u8 {
    let (path, bytes, script_name) = match read_source(&Source::File(file.to_string()), opts, true)
    {
        Ok(x) => x,
        Err(code) => return code,
    };
    let (co, mut provider) = match compile_options(&path, &bytes, script_name, opts) {
        Ok(x) => x,
        Err(u) => return u.emit(&path, &bytes, opts, true),
    };
    let result = puy_core::fix::fix(
        &path,
        bytes.clone(),
        &mut provider,
        &co,
        opts.keep_line_endings,
    );
    // Write in file order; stop at the first failure and keep the files already written
    // (`docs/spec/units.md` 8.3)
    let mut written: Vec<String> = Vec::new();
    let mut failure = None;
    for f in &result.files {
        let to_write = if opts.keep_line_endings {
            f.bytes.clone()
        } else {
            puy_core::fix::normalize_newlines(&f.bytes)
        };
        if let Err(e) = std::fs::write(&f.path, &to_write) {
            let he = puy_host::HostError::from_io(&e);
            failure = Some(Diagnostic::new(
                Code::F(2),
                Severity::Error,
                format!("cannot write `{}`: {}", f.path, he.fixed_text()),
                Stage::Driver,
            ));
            break;
        }
        written.push(f.path.clone());
    }
    output::emit_fix_result(&result, &written, failure.as_ref(), opts);
    if failure.is_some() {
        return 2;
    }
    let has_errors = result.diagnostics.iter().any(|d| d.is_error());
    if has_errors { 1 } else { 0 }
}

/// The options of preparing the dependencies for `puy sync` / `puy lock` (`docs/spec/packages.md`
/// 9.2, 9.3).
fn sync_options(command: &str, upgrade: deps::Upgrade, opts: &Options) -> deps::Options {
    deps::Options {
        locked: opts.locked,
        upgrade,
        always_write: true,
        fetch: command == "sync",
        dependency_warnings: false,
        report: opts.format == Format::Text,
        record: command == "lock",
        defer_lock: false,
        refresh: true,
        offline: opts.offline || config::offline_by_environment(),
        member_text: None,
    }
}

/// `puy sync` and `puy lock` (`docs/spec/packages.md` 9.2, 9.3): resolve the dependencies of the
/// package around the working directory and write `puy.lock`; `sync` also fetches them.
fn sync(command: &str, upgrade: deps::Upgrade, opts: &Options) -> u8 {
    let (Some(mut loaded), Some(root)) = (
        manifest::load_package(),
        manifest::find_package_root("<eval>"),
    ) else {
        eprintln!(
            "{}",
            crate::args::usage_text(Some(command), "no package (`puy.toml`) was found")
        );
        return 2;
    };
    let prefix = puy_core::driver::root_prefix("", root.levels);
    let deps_opts = sync_options(command, upgrade, opts);
    let mut diagnostics = std::mem::take(&mut loaded.diagnostics);
    let mut result = Err(None);
    if !diagnostics.iter().any(Diagnostic::is_error) {
        let m = loaded.manifest.as_ref().expect("a manifest without errors");
        // A workspace resolves into the `puy.lock` of its root (`docs/spec/packages.md` 8.3)
        result = match &loaded.workspace {
            Some(ws) => deps::prepare_workspace(ws, &mut loaded.files, 0, &deps_opts),
            None => deps::prepare(&prefix, m, &mut loaded.files, 0, &deps_opts),
        }
        .map_err(|f| take_failure(f, &mut diagnostics));
    }
    let sources = source_map(&loaded.files);
    emit_sync(
        command,
        deps::LOCK_FILE,
        result,
        &diagnostics,
        &sources,
        opts,
    )
}

/// `puy lock <script>`: resolves the dependencies of the script's inline metadata and writes
/// `<script>.lock` next to it (`docs/spec/packages.md` 9.3).
fn lock_script(path: &str, upgrade: deps::Upgrade, opts: &Options) -> u8 {
    let (path, bytes, _) = match read_source(&Source::File(path.to_string()), opts, false) {
        Ok(x) => x,
        Err(code) => return code,
    };
    if manifest::find_package_root(&path).is_some() {
        eprintln!(
            "{}",
            crate::args::usage_text(
                Some("lock"),
                &format!(
                    "`{path}` is in a package; run `puy lock` for the dependencies of the package"
                )
            )
        );
        return 2;
    }
    let mut loaded = manifest::load_by_metadata(&path, &bytes);
    let mut diagnostics = std::mem::take(&mut loaded.diagnostics);
    let mut result = Err(None);
    if !diagnostics.iter().any(Diagnostic::is_error) {
        // A script without inline metadata has no dependencies: its lock file lists none
        let empty = manifest::Manifest::default();
        let m = loaded.manifest.as_ref().unwrap_or(&empty);
        let metadata = manifest::inline_metadata(&bytes).map_or("", |(_, text)| text);
        let deps_opts = sync_options("lock", upgrade, opts);
        result = deps::prepare_script(&path, m, metadata, &mut loaded.files, 1, &deps_opts)
            .map_err(|f| take_failure(f, &mut diagnostics));
    }
    // The script is `FileId(0)`, the other files of its metadata follow
    let files: Vec<_> = std::iter::once((path.clone(), bytes))
        .chain(loaded.files)
        .collect();
    let sources = source_map(&files);
    let lock = deps::script_lock_path(&path);
    let lock = lock.rsplit(['/', '\\']).next().unwrap_or(&lock);
    emit_sync("lock", lock, result, &diagnostics, &sources, opts)
}

/// Adds the diagnostics of a failure to `diagnostics`: its conflict is left.
fn take_failure(f: deps::Failure, diagnostics: &mut Vec<Diagnostic>) -> Option<String> {
    diagnostics.extend(f.diagnostics);
    f.conflict
}

/// The files the diagnostics point into, in order.
fn source_map(files: &[(String, Vec<u8>)]) -> puy_core::source::SourceMap {
    let mut sources = puy_core::source::SourceMap::new();
    for (shown, b) in files {
        sources.add(puy_core::source::SourceFile::new(shown.clone(), b.clone()));
    }
    sources
}

/// Reports what `puy sync` / `puy lock` did (`docs/spec/packages.md` 9.2 to 9.4): `result` is
/// the dependencies prepared, or the conflict of the resolution that failed. `lock` is the name
/// of the lock file.
fn emit_sync(
    command: &str,
    lock: &str,
    result: Result<deps::Prepared, Option<String>>,
    diagnostics: &[Diagnostic],
    sources: &puy_core::source::SourceMap,
    opts: &Options,
) -> u8 {
    let (prepared, conflict) = match &result {
        Ok(p) => (Some(p), None),
        Err(c) => (None, c.as_deref()),
    };
    match opts.format {
        Format::Json => println!(
            "{}",
            deps::result_json(
                command,
                prepared,
                conflict,
                &diagnostics::json::diagnostics_json(diagnostics, sources),
            )
        ),
        Format::Text => {
            output::emit_diagnostics(diagnostics, sources, opts, false, None);
            if let Some(p) = prepared {
                eprintln!("{}", p.resolved(lock));
            }
        }
    }
    if prepared.is_some() { 0 } else { 1 }
}

fn explain(code: &str) -> u8 {
    // Codes not in the registry (including reserved numbers) are usage errors
    // (`diagnostics.md` 10.2)
    let Some(c) = Code::parse(code)
        .filter(|c| diagnostics::codes::lookup(*c).is_some_and(|i| i.milestone.is_some()))
    else {
        eprintln!("error: unknown error code `{code}`");
        return 2;
    };
    match diagnostics::explain::lookup(c) {
        Some(text) => print!("{text}"),
        None => println!("no explanation is available for {c} yet"),
    }
    0
}

#[cfg(test)]
mod version_tests {
    use super::version_line;

    // The version line names the commit (short, with `-dirty`), the target triple and the profile.
    #[test]
    fn version_line_names_the_build() {
        assert_eq!(
            version_line(
                "0.0.9",
                "0123456789abcdef0123",
                true,
                "x86_64-unknown-linux-musl",
                "debug"
            ),
            "puy 0.0.9 (012345678-dirty, x86_64-unknown-linux-musl, debug)"
        );
        assert_eq!(
            version_line(
                "0.0.9",
                "0123456789abcdef0123",
                false,
                "x86_64-pc-windows-msvc",
                "release"
            ),
            "puy 0.0.9 (012345678, x86_64-pc-windows-msvc, release)"
        );
    }

    // A build outside a Git checkout (from crates.io) has no commit to name.
    #[test]
    fn version_line_without_a_commit() {
        assert_eq!(
            version_line("0.0.9", "", false, "aarch64-apple-darwin", "release"),
            "puy 0.0.9 (aarch64-apple-darwin, release)"
        );
    }
}
