//! The Playground of Puy (`docs/design/wasm.md` 5, `docs/spec/playground.md`): the compiler, the
//! formatter and the browser runtime in one module for `wasm32-unknown-unknown`, which a page (in
//! a Worker) calls through the glue of the runtime (`puy-runtime-web/js/puy.js`) and its own
//! (`js/playground.js`).
//!
//! The entry points are separate, so that a notebook can call them cell by cell
//! (`docs/design/wasm.md` 5.9): [`compile`] (a set of sources → the diagnostics as JSON and, when
//! it compiles, the module `.puyc`), [`format`] (a source → the formatted text or the
//! diagnostics), and the run and its interruption, which are the runtime's own exports
//! (`puy_start`, `puy_run`, `puy_interrupt`; `docs/spec/web.md` 3.1). The exports of this crate
//! are in `entry` (only on `wasm32-unknown-unknown`).
//!
//! The sources are given with each call (path → bytes) and put in a file system in memory
//! (`docs/design/wasm.md` 5.2; [`files_fs`]), from which the compiler reads its units and
//! included files. A run gets a new one with the same files (`puy_files` in `entry`), so that the
//! program reads them with the regular file APIs.
//!
//! A project is exported to a zip and imported from one (`docs/spec/playground.md` 8) by a
//! program of Pascal with `System.Zip` ([`PROJECT_TOOL`], compiled by [`compile_tool`]), which the
//! page runs in a VM of its own; [`compile`] with [`Release`] compiles the program of the zip's
//! `dist/`, and [`project_files`] makes its other files (`puy.toml`, and `dist/`: the output of
//! `web` and the page that opens from `file://`).
//!
//! The Build (`docs/spec/playground.md` 10) makes of the program compiled in release what
//! `puy build --compress` makes: the folder of `web` ([`build_web`]) or a compressed executable
//! of a native target ([`build_native`], assembled by `puy-exe`), and besides the page that opens
//! from `file://` (`web-standalone`; [`build_standalone`]), as the zip has it.

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod entry;

use puy_core::bytecode::BuildSection;
use puy_core::diagnostics::json::diagnostics_json;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::driver::{self, CompileOptions, PackageRoot};
use puy_core::source::{SourceFile, SourceMap, SourceProvider};
use puy_host::{HostError, MemoryFs};

/// The manifest whose presence at the root of the sources makes them a package
/// (`docs/spec/units.md` 2.1): the units are then read from `src/`.
const MANIFEST: &str = "puy.toml";

/// The program that exports and imports the projects (`docs/spec/playground.md` 8.1): its source
/// is in the Playground, compiled when it is first used ([`compile_tool`]).
pub const PROJECT_TOOL: &str = include_str!("../pascal/project.pas");

/// The path of [`PROJECT_TOOL`] in its compilation (and in its diagnostics).
const PROJECT_TOOL_PATH: &str = "project.pas";

/// The name in `puy.toml` of a project whose name is not a package name without an owner
/// (`docs/spec/playground.md` 8.2).
const DEFAULT_PACKAGE: &str = "playground";

/// Compiling for the `dist/` of a zip as `puy build --target web` does in release
/// (`docs/spec/playground.md` 8.3): the checks of release and the build information of the
/// package of the project `project` (the name of `puy.toml`; [`project_files`]).
#[derive(Debug, Clone)]
pub struct Release {
    /// The name of the project.
    pub project: String,
}

/// The files of the browser runtime that the output of `web` is made of
/// (`docs/spec/playground.md` 8.3, 10): those of the archive of `web` (`docs/spec/build.md` 8.5)
/// as the site of the Playground has them in `runtime/web/`, the runtime compressed.
#[derive(Debug, Clone)]
pub struct WebRuntime {
    /// The runtime compressed with Zstandard, `puy-runtime.wasm` (`docs/spec/build.md` 7.5).
    pub runtime: Vec<u8>,
    /// The unpacker, `puy-stub.wasm`.
    pub unpacker: Vec<u8>,
    /// The glue, `puy.js`.
    pub glue: String,
    /// The template of the page, `index.html`.
    pub page: String,
}

/// What the `dist/` of a zip is made of (`docs/spec/playground.md` 8.3): the browser runtime, the
/// template of the page that opens from `file://` and the program compiled with [`Release`].
#[derive(Debug, Clone)]
pub struct WebFiles {
    /// The files of the browser runtime.
    pub runtime: WebRuntime,
    /// The template of the page that opens from `file://`, `standalone.html`.
    pub standalone: String,
    /// The program, `.puyc` (not compressed).
    pub program: Vec<u8>,
}

/// What an executable of a native target is made of (`docs/spec/playground.md` 10): the
/// runtime and `puy-stub` of the target, as the site of the Playground has them in
/// `runtime/<target>/` and its manifest describes them (9.1).
#[derive(Debug, Clone)]
pub struct NativeRuntime {
    /// The runtime compressed with Zstandard, `puy-runtime.zst`.
    pub packed: Vec<u8>,
    /// The length of the runtime unpacked.
    pub length: u64,
    /// The SHA-256 of the runtime unpacked.
    pub sha256: [u8; 32],
    /// The stub, `puy-stub` unpacked.
    pub stub: Vec<u8>,
}

/// What [`compile`] came to.
#[derive(Debug)]
pub struct Compiled {
    /// The diagnostics, as the object `puy.diagnostics/1` (requirements §9.7).
    pub diagnostics: String,
    /// The module (`.puyc`), when the program compiled without errors.
    pub module: Option<Vec<u8>>,
}

/// What [`format`] came to.
#[derive(Debug)]
pub struct Formatted {
    /// The diagnostics, as the object `puy.diagnostics/1`: the errors that refused the source,
    /// or the warnings of a source formatted (W0042).
    pub diagnostics: String,
    /// The formatted source, or `None` when it was refused.
    pub text: Option<String>,
}

/// Puts `files` (path → bytes, with `/` between the parts; a relative path is under the root)
/// in `fs`, creating the directories they need (`docs/spec/playground.md` 3.1).
pub fn put_files(fs: &MemoryFs, files: Vec<(String, Vec<u8>)>) -> Result<(), HostError> {
    for (path, bytes) in files {
        fs.write_file(&path, &bytes)?;
    }
    Ok(())
}

/// A file system in memory with `files` ([`put_files`]) whose clock stands at 0: the compiler
/// reads no times, and the instance that compiles has no clock (`docs/spec/playground.md` 2).
pub fn files_fs(files: Vec<(String, Vec<u8>)>) -> Result<MemoryFs, HostError> {
    let fs = MemoryFs::with_clock(|| 0);
    put_files(&fs, files)?;
    Ok(fs)
}

/// The compiler's sources, read from a file system in memory: a relative path is under its
/// working directory (the root).
struct FsSourceProvider(MemoryFs);

impl SourceProvider for FsSourceProvider {
    /// A directory is refused with `IsDirectory`, as `MemoryFs` opens it.
    fn read(&mut self, path: &str) -> Result<Vec<u8>, HostError> {
        self.0.read_file(path)
    }

    fn list(&mut self, dir: &str) -> Result<Vec<String>, HostError> {
        self.0.files_under(if dir.is_empty() { "." } else { dir })
    }
}

/// Compiles the program `entry` of `files` (path → bytes, with `/` between the parts) to run it,
/// as `puy run` does (`docs/spec/playground.md` 3.1): with the extensions of the browser runtime,
/// and as a package when `files` has `puy.toml` at the root (its content is not read). A missing
/// `entry` is F0002, as `puy` reports a file it cannot read; so is a set of files that cannot be
/// put in the file system (a file where a directory must be).
pub fn compile(entry: &str, files: Vec<(String, Vec<u8>)>) -> Compiled {
    compile_with(entry, files, None)
}

/// [`compile`], and in release with the build information when `release` is given
/// (`docs/spec/playground.md` 8.3).
pub fn compile_with(
    entry: &str,
    files: Vec<(String, Vec<u8>)>,
    release: Option<&Release>,
) -> Compiled {
    let read = files_fs(files).and_then(|fs| {
        let mut provider = FsSourceProvider(fs);
        provider.read(entry).map(|bytes| (provider, bytes))
    });
    let (mut provider, bytes) = match read {
        Ok(r) => r,
        Err(e) => {
            // Worded as `puy` words a file it cannot read (`docs/spec/diagnostics.md` 4.11)
            let d = Diagnostic::new(
                Code::F(2),
                Severity::Error,
                format!("cannot read `{entry}`: {}", e.fixed_text()),
                Stage::Driver,
            );
            return Compiled {
                diagnostics: diagnostics_json(&[d], &SourceMap::new()),
                module: None,
            };
        }
    };
    let package = provider.0.read_file(MANIFEST).is_ok().then(|| PackageRoot {
        levels: entry.matches('/').count() as u32,
        file: Some(entry.to_string()),
        ..Default::default()
    });
    let mut opts = CompileOptions {
        script_name: driver::script_name_of(entry),
        package,
        run: true,
        extensions: puy_runtime_web::extensions(),
        ..Default::default()
    };
    if let Some(release) = release {
        opts.build.release = true;
        // As `puy build` writes it (`docs/spec/build.md` 1.4), with the identity of this build
        // of the toolchain (`build.rs`), so that a `puy` built from the same commit makes the
        // same bytes
        opts.build_info = Some(BuildSection {
            release: true,
            package: package_name(&release.project).to_string(),
            program: file_stem(entry).to_string(),
            toolchain_version: puy_core::VERSION.to_string(),
            toolchain_commit: env!("PUY_COMMIT").to_string(),
            toolchain_dirty: env!("PUY_DIRTY") == "1",
            ..Default::default()
        });
    }
    let out = driver::compile(entry, bytes, &mut provider, &opts);
    Compiled {
        diagnostics: diagnostics_json(&out.diagnostics, &out.sources),
        module: out.module,
    }
}

/// Compiles the program that exports and imports the projects ([`PROJECT_TOOL`]).
pub fn compile_tool() -> Compiled {
    compile(
        PROJECT_TOOL_PATH,
        vec![(
            PROJECT_TOOL_PATH.to_string(),
            PROJECT_TOOL.as_bytes().to_vec(),
        )],
    )
}

/// The name of the file of `path` without its extension: `src/main.pas` is `main`.
fn file_stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    match file.rfind('.') {
        Some(dot) if dot > 0 => &file[..dot],
        _ => file,
    }
}

/// The files of the zip of the project `name` with the program `main` that the Playground
/// makes besides the sources, the data and the pages of `web/` (`docs/spec/playground.md` 8.2,
/// 8.3): `puy.toml`, and with `web` the output of `puy build --target web --compress` with the
/// pages copied ([`build_web`]) under `dist/web/<name>/`, and the page that opens from `file://`,
/// `dist/standalone.html`, unless the project has pages (`pages`: the files of `web/`, their
/// paths under it), which that one page cannot read. In the order of the zip. Fails when the
/// program cannot be compressed or a page has the name of a file of the output.
pub fn project_files(
    name: &str,
    main: &str,
    web: Option<&WebFiles>,
    pages: &[(String, Vec<u8>)],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut files = vec![(MANIFEST.to_string(), puy_toml(name).into_bytes())];
    if let Some(web) = web {
        let stem = file_stem(main);
        let program = pack_program(stem, &web.program)?;
        let standalone = pages
            .is_empty()
            .then(|| standalone_page(stem, &program, &web.runtime, &web.standalone));
        files.extend(
            web_folder(stem, program, &web.runtime, pages)?
                .into_iter()
                .map(|(file, bytes)| (format!("dist/web/{stem}/{file}"), bytes)),
        );
        if let Some(page) = standalone {
            files.push(("dist/standalone.html".to_string(), page));
        }
    }
    Ok(files)
}

/// The page that opens from `file://` for the program `main` compiled in release (`program`, from
/// [`compile_with`]): `<name>.html`, the template `standalone` (`standalone.html`) filled as the
/// `dist/standalone.html` of a zip is ([`project_files`]; `docs/spec/playground.md` 8.3, 10). The
/// Build of `web-standalone`. Fails when the program cannot be compressed.
pub fn build_standalone(
    main: &str,
    program: &[u8],
    web: &WebRuntime,
    standalone: &str,
) -> Result<(String, Vec<u8>), String> {
    let stem = file_stem(main);
    let program = pack_program(stem, program)?;
    Ok((
        format!("{stem}.html"),
        standalone_page(stem, &program, web, standalone),
    ))
}

/// The template `standalone` filled with the glue and the Base64 of the runtime, the program
/// `stem` (compressed already) and the unpacker (`docs/spec/playground.md` 8.3).
fn standalone_page(stem: &str, program: &[u8], web: &WebRuntime, standalone: &str) -> Vec<u8> {
    puy_core::web::standalone_page(
        standalone,
        stem,
        &web.glue,
        &web.runtime,
        program,
        &web.unpacker,
    )
    .into_bytes()
}

/// The folder of `puy build --target web --compress` for the program `main` compiled in release
/// (`program`, from [`compile_with`]; `docs/spec/build.md` 2.9, 7.5) of a project whose `web/`
/// has `pages` (their paths under it, and their bytes): `<name>.wasm` (the runtime compressed, as
/// it is given), `<name>.puyc` (the program compressed), `puy.js`, `index.html` (filled from the
/// template as `puy build` fills it, unless `web/` has one) and `puy-stub.wasm`, then the pages as
/// they are, by the rule `puy build` copies them with (`puy_core::web::page_files`); named as
/// `puy build` names them and in the order it writes them. Fails when the program cannot be
/// compressed or a page has the name of a file of the output (E2515 of `puy build`).
pub fn build_web(
    main: &str,
    program: &[u8],
    web: &WebRuntime,
    pages: &[(String, Vec<u8>)],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let stem = file_stem(main);
    web_folder(stem, pack_program(stem, program)?, web, pages)
}

/// The files of [`build_web`] with the program `stem` compressed already.
fn web_folder(
    stem: &str,
    program: Vec<u8>,
    web: &WebRuntime,
    pages: &[(String, Vec<u8>)],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let paths: Vec<&str> = pages.iter().map(|(path, _)| path.as_str()).collect();
    let copied = puy_core::web::page_files(stem, &paths)
        .map_err(|clash| format!("{}; {}", clash.message(), clash.note()))?;
    let mut files = vec![
        (format!("{stem}.wasm"), web.runtime.clone()),
        (format!("{stem}.puyc"), program),
        (
            puy_core::web::GLUE.to_string(),
            web.glue.clone().into_bytes(),
        ),
    ];
    if !copied.has_page {
        files.push((
            puy_core::web::PAGE.to_string(),
            puy_core::web::page(&web.page, stem).into_bytes(),
        ));
    }
    files.push((puy_core::web::UNPACKER.to_string(), web.unpacker.clone()));
    files.extend(copied.files.iter().map(|&i| pages[i].clone()));
    Ok(files)
}

/// The program `stem` compressed with Zstandard, as `puy build --compress` compresses it, or why
/// it cannot be (worded as `puy build` words it; `docs/spec/build.md` 7.5).
fn pack_program(stem: &str, program: &[u8]) -> Result<Vec<u8>, String> {
    puy_exe::compress::pack(program)
        .map_err(|why| format!("cannot compress the program `{stem}`: {why}"))
}

/// The compressed executable of `puy build --compress --target <target>` for the program `main` of
/// the project `project` compiled in release (`program`, from [`compile_with`];
/// `docs/spec/playground.md` 10, `docs/spec/build.md` 7.1): its file name (the program's name,
/// with `.exe` for Windows) and its bytes. A Windows executable has the resources `puy build`
/// gives it when the package sets nothing but its name (`docs/spec/build.md` 3.3). Fails when the
/// target is not a native one or the stub is not an executable of it.
pub fn build_native(
    target: &str,
    project: &str,
    main: &str,
    program: &[u8],
    runtime: &NativeRuntime,
) -> Result<(String, Vec<u8>), String> {
    let stem = file_stem(main);
    let windows = target.starts_with("windows-");
    let file_name = if windows {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    };
    let resources = if windows {
        Some(windows_resources(project, stem, &file_name)?)
    } else {
        None
    };
    let executable = puy_exe::make_compressed_executable(
        puy_exe::Target {
            name: target,
            file_name: &file_name,
            windows_resources: resources.as_ref(),
        },
        &runtime.stub,
        &runtime.packed,
        runtime.length,
        runtime.sha256,
        program,
    )
    .map_err(|why| format!("cannot make an executable for `{target}` of the stub: {why}"))?;
    Ok((file_name, executable))
}

/// The resources of the Windows executable `file_name` of the program `stem` of the project
/// `project` (`docs/spec/playground.md` 10): those `puy build` gives a package that sets nothing
/// but its name (`docs/spec/build.md` 3.3), or why they cannot be made.
fn windows_resources(
    project: &str,
    stem: &str,
    file_name: &str,
) -> Result<puy_exe::winres::Resources, String> {
    puy_exe::winres::windows_resources(puy_exe::winres::ResourceOptions {
        package_name: Some(package_name(project)),
        description: None,
        version: None,
        program_name: stem,
        file_name,
        product_name: None,
        company: None,
        copyright: None,
        dpi_aware: None,
        require_admin: None,
        icon: None,
    })
    .map_err(|why| match why {
        // The strings can be too long only with a very long name of the program
        puy_exe::winres::ResourceError::VersionInfoTooLong => {
            format!("the version information of `{stem}` is too long for a Windows executable")
        }
        puy_exe::winres::ResourceError::VersionOutOfRange => {
            unreachable!("no version is given, so it is 0.0.0")
        }
    })
}

/// The name of the package of the project `name` (`docs/spec/playground.md` 8.2): `name` when it
/// is a package name without an owner (whose units need no prefix), else `playground`.
fn package_name(name: &str) -> &str {
    if !name.starts_with('@') && puy_core::package::check_name(name).is_ok() {
        name
    } else {
        DEFAULT_PACKAGE
    }
}

/// The `puy.toml` of the project `name` (`docs/spec/playground.md` 8.2): `[package]` with the
/// name of its package ([`package_name`]), the latest edition and this version as the toolchain.
fn puy_toml(name: &str) -> String {
    let package = package_name(name);
    let edition = puy_core::package::EDITIONS[puy_core::package::EDITIONS.len() - 1];
    format!(
        "[package]\nname = \"{package}\"\nedition = \"{edition}\"\ntoolchain = \"{}\"\n",
        puy_core::VERSION
    )
}

/// Formats the source `bytes`, shown as `path` in the diagnostics, as `puy fmt` does
/// (`docs/spec/fmt.md` 1.1; `docs/spec/playground.md` 3.2).
pub fn format(path: &str, bytes: Vec<u8>) -> Formatted {
    let outcome = puy_fmt::format(&bytes, &puy_fmt::FormatOptions::default());
    let mut sources = SourceMap::new();
    sources.add(SourceFile::new(path, bytes));
    Formatted {
        diagnostics: diagnostics_json(&outcome.diagnostics, &sources),
        text: outcome.text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
        list.iter()
            .map(|(p, t)| (p.to_string(), t.as_bytes().to_vec()))
            .collect()
    }

    /// The `summary` of the diagnostics as (errors, warnings).
    fn summary(json: &str) -> (u64, u64) {
        let v: serde_json::Value = serde_json::from_str(json).expect("the diagnostics are JSON");
        assert_eq!(v["schema"], "puy.diagnostics/1");
        (
            v["summary"]["errors"].as_u64().unwrap_or(99),
            v["summary"]["warnings"].as_u64().unwrap_or(99),
        )
    }

    /// The codes of the diagnostics, in order.
    fn codes(json: &str) -> Vec<String> {
        let v: serde_json::Value = serde_json::from_str(json).expect("the diagnostics are JSON");
        v["diagnostics"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|d| d["code"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    // A program that compiles gives a module and no diagnostics.
    #[test]
    fn program_compiles_to_a_module() {
        let out = compile(
            "main.pas",
            files(&[("main.pas", "program Main;\nbegin\n  WriteLn('hi');\nend.\n")]),
        );
        assert_eq!(summary(&out.diagnostics), (0, 0));
        assert!(out.module.is_some_and(|m| m.starts_with(b"PUYC")));
    }

    // An error gives the diagnostic with the path of the file and no module.
    #[test]
    fn errors_give_diagnostics_and_no_module() {
        let out = compile(
            "main.pas",
            files(&[("main.pas", "program Main;\nbegin\n  X := 1;\nend.\n")]),
        );
        assert_eq!(codes(&out.diagnostics), ["E0700"]);
        assert!(
            out.diagnostics.contains("main.pas:3:3"),
            "{}",
            out.diagnostics
        );
        assert!(out.module.is_none());
    }

    // With `puy.toml` at the root the units under `src/` are found, as in a package; without
    // it they are not (E2500), as for `puy run` outside a package.
    #[test]
    fn units_are_found_in_a_package() {
        let unit = "unit App.Greet;\ninterface\nfunction Greeting: string;\nimplementation\nfunction Greeting: string;\nbegin\n  Result := 'hi';\nend;\nend.\n";
        let main = "program Main;\nuses App.Greet;\nbegin\n  WriteLn(Greeting);\nend.\n";
        let out = compile(
            "main.pas",
            files(&[
                ("puy.toml", ""),
                ("main.pas", main),
                ("src/App/Greet.pas", unit),
            ]),
        );
        assert_eq!(summary(&out.diagnostics), (0, 0), "{}", out.diagnostics);
        assert!(out.module.is_some());
        let out = compile(
            "main.pas",
            files(&[("main.pas", main), ("src/App/Greet.pas", unit)]),
        );
        assert_eq!(codes(&out.diagnostics)[0], "E2500");
    }

    // A file `{$I}` includes is read from the file system of the sources, relative to the
    // including file; the program is found under a directory too.
    #[test]
    fn included_files_come_from_the_sources() {
        let out = compile(
            "app/main.pas",
            files(&[
                (
                    "app/main.pas",
                    "program Main;\n{$I inc/defs.inc}\nbegin\n  {$IFDEF GREET}WriteLn('hi');{$ENDIF}\nend.\n",
                ),
                ("app/inc/defs.inc", "{$DEFINE GREET}\n"),
            ]),
        );
        assert_eq!(summary(&out.diagnostics), (0, 0), "{}", out.diagnostics);
        assert!(out.module.is_some());
    }

    // Compiling to run: a unit given as the program is E0408, as for `puy run`.
    #[test]
    fn unit_as_the_program_is_an_error() {
        let out = compile(
            "Foo.pas",
            files(&[("Foo.pas", "unit Foo;\ninterface\nimplementation\nend.\n")]),
        );
        assert_eq!(codes(&out.diagnostics), ["E0408"]);
        assert!(out.module.is_none());
    }

    // The program missing from the sources is F0002.
    #[test]
    fn missing_entry_is_f0002() {
        let out = compile("main.pas", files(&[("other.pas", "WriteLn;\n")]));
        assert_eq!(codes(&out.diagnostics), ["F0002"]);
        assert!(
            out.diagnostics
                .contains("cannot read `main.pas`: file not found"),
            "{}",
            out.diagnostics
        );
        assert!(out.module.is_none());
    }

    // The units of the browser runtime's extensions can be used (`Puy.Browser`).
    #[test]
    fn extensions_of_the_browser_are_found() {
        let out = compile(
            "main.pas",
            files(&[(
                "main.pas",
                "program Main;\nuses Puy.Browser;\nbegin\nend.\n",
            )]),
        );
        assert_eq!(summary(&out.diagnostics), (0, 0), "{}", out.diagnostics);
    }

    // Formatting gives the formatted text; a source that does not parse is refused with the
    // errors, shown with the path given.
    #[test]
    fn format_gives_text_or_errors() {
        let out = format(
            "main.pas",
            b"program Main; begin writeln('a') end.".to_vec(),
        );
        assert_eq!(
            out.text.as_deref(),
            Some("program Main;\nbegin\n  WriteLn('a')\nend.\n")
        );
        assert_eq!(summary(&out.diagnostics), (0, 0));
        let out = format(
            "main.pas",
            b"program Main;\nbegin\n  if then\nend.\n".to_vec(),
        );
        assert!(out.text.is_none());
        assert!(summary(&out.diagnostics).0 > 0);
        assert!(
            out.diagnostics.contains("main.pas:3:"),
            "{}",
            out.diagnostics
        );
    }

    // The program that exports and imports the projects compiles without diagnostics.
    #[test]
    fn project_tool_compiles() {
        let out = compile_tool();
        assert_eq!(summary(&out.diagnostics), (0, 0), "{}", out.diagnostics);
        assert!(out.module.is_some());
    }

    // In release the module has the build information of `puy build` (`docs/spec/build.md` 1.4)
    // with the package and the program; without it, none.
    #[test]
    fn release_writes_the_build_information() {
        let sources = files(&[
            ("puy.toml", ""),
            ("src/main.pas", "program Main;\nbegin\nend.\n"),
        ]);
        let release = Release {
            project: "hello".to_string(),
        };
        let out = compile_with("src/main.pas", sources.clone(), Some(&release));
        let module = puy_core::bytecode::Module::decode(
            &out.module.expect("it compiles"),
            puy_core::VERSION,
        )
        .expect("the module loads");
        let build = module.build.expect("the module has the build information");
        assert!(build.release);
        assert_eq!(
            (build.package.as_str(), build.program.as_str()),
            ("hello", "main")
        );
        assert_eq!(build.toolchain_version, puy_core::VERSION);
        assert_eq!(
            (build.toolchain_commit.as_str(), build.toolchain_dirty),
            (env!("PUY_COMMIT"), env!("PUY_DIRTY") == "1")
        );
        // The full hash of a commit (SHA-1 or SHA-256 objects), or empty outside a Git checkout
        let commit = &build.toolchain_commit;
        assert!(
            commit.is_empty()
                || (matches!(commit.len(), 40 | 64)
                    && commit.bytes().all(|b| b.is_ascii_hexdigit())),
            "{commit}"
        );
        let out = compile("src/main.pas", sources);
        let module = puy_core::bytecode::Module::decode(
            &out.module.expect("it compiles"),
            puy_core::VERSION,
        )
        .expect("the module loads");
        assert!(module.build.is_none());
    }

    // `puy.toml` has the name of the project when it is a package name without an owner, else
    // `playground`; the edition and the toolchain are this puy's.
    #[test]
    fn puy_toml_names_the_package() {
        let expected = |name: &str| {
            format!(
                "[package]\nname = \"{name}\"\nedition = \"2027\"\ntoolchain = \"{}\"\n",
                puy_core::VERSION
            )
        };
        for (name, package) in [
            ("hello-world", "hello-world"),
            ("Hello", "playground"),
            ("@acme/hello", "playground"),
            ("puy", "playground"),
            ("", "playground"),
            ("a\"b", "playground"),
        ] {
            let files = project_files(name, "src/main.pas", None, &[]).expect("no program to pack");
            assert_eq!(files.len(), 1, "{name}");
            assert_eq!(files[0].0, "puy.toml", "{name}");
            assert_eq!(
                String::from_utf8_lossy(&files[0].1),
                expected(package),
                "{name}"
            );
        }
    }

    /// The files of the browser runtime with short contents that show where each one goes.
    fn web_runtime() -> WebRuntime {
        WebRuntime {
            runtime: b"foo".to_vec(),
            unpacker: b"f".to_vec(),
            glue: "glue();".to_string(),
            page: "{{title}} {{file}}.wasm".to_string(),
        }
    }

    /// `bytes` unpacked from Zstandard.
    fn unpacked(bytes: &[u8]) -> Vec<u8> {
        shiguredo_zstd::decoder::decode(bytes).expect("the bytes are Zstandard")
    }

    // The folder of `web` is that of `puy build --target web --compress`: named after the
    // program, in the order `puy build` writes it, with the runtime as given (compressed
    // already), the program compressed and the page filled from the template.
    #[test]
    fn web_build_is_the_compressed_folder() {
        let files = build_web("src/My App.pas", b"PUYC", &web_runtime(), &[]).expect("it packs");
        let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            names,
            [
                "My App.wasm",
                "My App.puyc",
                "puy.js",
                "index.html",
                "puy-stub.wasm"
            ]
        );
        assert_eq!(files[0].1, b"foo");
        assert_eq!(unpacked(&files[1].1), b"PUYC");
        assert_eq!(files[2].1, b"glue();");
        assert_eq!(files[3].1, b"My App My%20App.wasm");
        assert_eq!(files[4].1, b"f");
    }

    // The `dist/` of a zip is the folder of the Build of `web` under `dist/web/<name>/` with the
    // page that opens from `file://` after it, filled with the glue and the Base64 of the runtime,
    // the program (both compressed) and the unpacker.
    #[test]
    fn dist_files_are_the_build_and_the_standalone_page() {
        let web = WebFiles {
            runtime: web_runtime(),
            standalone: "{{title}}|{{glue}}|{{wasm}}|{{unpacker}}|{{payload}}".to_string(),
            program: b"PUYC".to_vec(),
        };
        let files = project_files("x", "src/My App.pas", Some(&web), &[]).expect("it packs");
        let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            names,
            [
                "puy.toml",
                "dist/web/My App/My App.wasm",
                "dist/web/My App/My App.puyc",
                "dist/web/My App/puy.js",
                "dist/web/My App/index.html",
                "dist/web/My App/puy-stub.wasm",
                "dist/standalone.html"
            ]
        );
        assert_eq!(unpacked(&files[2].1), b"PUYC");
        // The page has the runtime and the unpacker as given and, last, the program of `dist/`
        // (compressed once) in Base64
        let page = String::from_utf8(files[6].1.clone()).expect("the page is UTF-8");
        let payload = page
            .strip_prefix("My App|glue();|Zm9v|Zg==|")
            .expect("the page is filled in the order of the template");
        assert_eq!(unpacked(&base64_decode(payload)), b"PUYC");
    }

    // The pages of `web/` are copied to the folder of `web` after the files of puy, in the order
    // of their paths; an `index.html` of `web/` takes the place of the template's page.
    #[test]
    fn pages_are_copied_to_the_folder() {
        let pages = vec![
            ("style.css".to_string(), b"css".to_vec()),
            ("index.html".to_string(), b"mine".to_vec()),
            ("img/a.png".to_string(), vec![0x89, 0x50]),
        ];
        let files = build_web("src/main.pas", b"PUYC", &web_runtime(), &pages).expect("it packs");
        let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            names,
            [
                "main.wasm",
                "main.puyc",
                "puy.js",
                "puy-stub.wasm",
                "img/a.png",
                "index.html",
                "style.css"
            ]
        );
        assert_eq!(files[5].1, b"mine");
        assert_eq!(files[4].1, [0x89, 0x50]);
    }

    // A project with pages has no `dist/standalone.html` (the one page cannot read them), and its
    // `dist/web/<name>/` has the pages.
    #[test]
    fn pages_leave_out_the_standalone_page() {
        let web = WebFiles {
            runtime: web_runtime(),
            standalone: "{{title}}{{glue}}{{wasm}}{{unpacker}}{{payload}}".to_string(),
            program: b"PUYC".to_vec(),
        };
        let pages = vec![("app.js".to_string(), b"js".to_vec())];
        let files = project_files("x", "src/main.pas", Some(&web), &pages).expect("it packs");
        let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            names,
            [
                "puy.toml",
                "dist/web/main/main.wasm",
                "dist/web/main/main.puyc",
                "dist/web/main/puy.js",
                "dist/web/main/index.html",
                "dist/web/main/puy-stub.wasm",
                "dist/web/main/app.js"
            ]
        );
    }

    // A page with the name of a file of puy is refused, worded as E2515 of `puy build`.
    #[test]
    fn a_page_with_the_name_of_a_file_of_puy_is_refused() {
        let pages = vec![("Main.WASM".to_string(), b"x".to_vec())];
        let why = build_web("src/main.pas", b"PUYC", &web_runtime(), &pages).expect_err("a clash");
        assert_eq!(
            why,
            "`web/Main.WASM` has the name of a file `puy build` writes for `main`; rename it: \
             `main.wasm`, `main.puyc`, `puy.js` and `puy-stub.wasm` are the files of puy, and the \
             page is `index.html`"
        );
    }

    // The Build of `web-standalone` is the page `dist/standalone.html` of a zip of the same
    // program, named after the program.
    #[test]
    fn standalone_build_is_the_page_of_the_zip() {
        let web = WebFiles {
            runtime: web_runtime(),
            standalone: "{{title}}|{{glue}}|{{wasm}}|{{unpacker}}|{{payload}}".to_string(),
            program: b"PUYC".to_vec(),
        };
        let files = project_files("x", "src/My App.pas", Some(&web), &[]).expect("it packs");
        let (name, page) =
            build_standalone("src/My App.pas", b"PUYC", &web.runtime, &web.standalone)
                .expect("it packs");
        assert_eq!(name, "My App.html");
        assert_eq!(page, files[6].1);
    }

    /// The bytes of the Base64 `text` (RFC 4648, with padding), decoded here apart from the
    /// encoder of the pages.
    fn base64_decode(text: &str) -> Vec<u8> {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut bits = 0u32;
        let mut count = 0;
        let mut out = Vec::new();
        for c in text.bytes().filter(|&c| c != b'=') {
            let value = ALPHABET
                .iter()
                .position(|&a| a == c)
                .expect("a character of Base64");
            bits = bits << 6 | value as u32;
            count += 6;
            if count >= 8 {
                count -= 8;
                out.push((bits >> count) as u8);
                bits &= (1 << count) - 1;
            }
        }
        out
    }

    // The resources of a Windows executable are those `puy build` gives a package that sets
    // nothing but its name: the version information names the package, the program and the
    // file, at 0.0.0, with the default manifest.
    #[test]
    fn windows_resources_are_the_defaults_of_puy_build() {
        let resources = windows_resources("Hello", "My App", "My App.exe").expect("they are made");
        let utf16 =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let has = |name: &str, value: &str| {
            let mut entry = utf16(name);
            entry.extend([0, 0]);
            let at = resources
                .version
                .windows(entry.len())
                .position(|w| w == entry)
                .unwrap_or_else(|| panic!("{name} is in the version information"));
            // The value follows its name after the padding to 4 bytes
            let rest = &resources.version[at + entry.len()..];
            let rest = &rest[rest.iter().position(|&b| b != 0).unwrap_or(0)..];
            rest.starts_with(&utf16(value))
        };
        for (name, value) in [
            ("ProductName", "playground"),
            ("InternalName", "My App"),
            ("OriginalFilename", "My App.exe"),
            ("FileVersion", "0.0.0"),
            ("ProductVersion", "0.0.0"),
        ] {
            assert!(has(name, value), "{name}");
        }
        for name in ["CompanyName", "FileDescription", "LegalCopyright"] {
            let entry = utf16(name);
            assert!(
                !resources.version.windows(entry.len()).any(|w| w == entry),
                "{name}"
            );
        }
        assert!(resources.icon.is_none());
        assert_eq!(resources.manifest, puy_host::windows_manifest(true, false));
    }

    // A native executable is the stub with the bundle of the runtime given (compressed already,
    // with the length and SHA-256 of the runtime unpacked) and the program, named after the
    // program.
    #[test]
    fn native_build_bundles_the_runtime_and_the_program() {
        let runtime = NativeRuntime {
            packed: b"packed".to_vec(),
            length: 1234,
            sha256: [7; 32],
            stub: b"stub".to_vec(),
        };
        let (name, executable) =
            build_native("linux-x64", "hello", "src/My App.pas", b"PUYC", &runtime)
                .expect("an ELF is made of any stub");
        assert_eq!(name, "My App");
        let attached = puy_host::payload::read_attached(&mut std::io::Cursor::new(&executable))
            .expect("the executable can be read")
            .expect("the executable has a payload");
        let header = puy_host::payload::bundle::parse(&attached, attached.len() as u64)
            .expect("the payload is a bundle");
        assert_eq!((header.runtime_len, header.runtime_sha256), (1234, [7; 32]));
        let at = |(start, len): (u64, u64)| &attached[start as usize..(start + len) as usize];
        assert_eq!(at(header.packed), b"packed");
        assert_eq!(at(header.puyc), b"PUYC");
        assert!(executable.starts_with(b"stub"));
    }

    // A stub that is not an executable of the target and a target that is not native are
    // refused with why.
    #[test]
    fn native_build_refuses_what_it_cannot_make() {
        let runtime = NativeRuntime {
            packed: Vec::new(),
            length: 0,
            sha256: [0; 32],
            stub: b"not an executable".to_vec(),
        };
        for (target, expected) in [
            (
                "windows-x64",
                "cannot make an executable for `windows-x64` of the stub: ",
            ),
            (
                "macos-arm64",
                "cannot make an executable for `macos-arm64` of the stub: ",
            ),
            (
                "web",
                "cannot make an executable for `web` of the stub: unsupported native executable target",
            ),
        ] {
            let why =
                build_native(target, "hello", "src/main.pas", b"PUYC", &runtime).expect_err(target);
            assert!(why.starts_with(expected), "{target}: {why}");
        }
    }

    // The glue goes into a module script of `standalone.html`: it must not have what would end
    // the script or change how the page reads it (`puy_core::web::standalone_page`).
    #[test]
    fn glue_can_be_put_in_a_script() {
        let glue = include_str!("../../puy-runtime-web/js/puy.js").to_ascii_lowercase();
        for bad in ["<!--", "<script", "</script"] {
            assert!(!glue.contains(bad), "{bad}");
        }
        let template = include_str!("../../puy-runtime-web/js/standalone.html");
        for mark in [
            "{{title}}",
            "{{glue}}",
            "{{wasm}}",
            "{{payload}}",
            "{{unpacker}}",
        ] {
            assert_eq!(template.matches(mark).count(), 1, "{mark}");
        }
    }
}
