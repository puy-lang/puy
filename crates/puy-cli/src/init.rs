//! `puy init` (`docs/spec/packages.md` 9.6): a package from a template built into `puy`, or from
//! a script and its inline metadata (`--from`).

use crate::args::{Format, InitArgs, Options, Template};
use crate::manifest;
use crate::output;
use puy_core::diagnostics::json::json_string;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use std::path::{Path, PathBuf};

/// A file to make, by its path from the package root.
struct NewFile {
    rel: String,
    text: String,
}

/// A failure of `puy init`: a usage error (2) or an error (1), said on the standard error.
struct Failure {
    code: u8,
    message: String,
}

fn failure(code: u8, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
    }
}

/// The package name made from the name of a directory: lowercase, with `-` for the characters a
/// name cannot have (`docs/spec/packages.md` 9.6).
fn name_from_directory(dir: &str) -> String {
    dir.chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// The name of the package: `--name`, else from the name of the directory.
fn package_name(args: &InitArgs, dir: &Path) -> Result<String, Failure> {
    if let Some(n) = &args.name {
        return Ok(n.clone());
    }
    let base = std::fs::canonicalize(dir)
        .ok()
        .and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let name = name_from_directory(&base);
    if manifest::package_name_problem(&name).is_some() {
        return Err(failure(
            2,
            crate::args::usage_text(
                Some("init"),
                &format!(
                    "cannot make a package name from the directory name `{base}`; pass `--name`"
                ),
            ),
        ));
    }
    Ok(name)
}

/// The text of `[package]`.
fn package_table(name: &str, edition: &str, toolchain: &str, license_hint: bool) -> String {
    let mut out = format!(
        "[package]\nname = {}\nversion = \"0.1.0\"\nedition = {}\ntoolchain = {}\n",
        json_string(name),
        json_string(edition),
        json_string(toolchain)
    );
    if license_hint {
        out.push_str(
            "# license = \"…\"  # an SPDX expression such as \"MIT\"; `puy publish` needs it\n",
        );
    }
    out
}

/// A template's `uses` clause in the formatter's order and layout (`docs/spec/fmt.md` 2.2 and 8.1).
fn template_uses<const N: usize>(mut units: [&str; N]) -> String {
    units.sort_by_cached_key(|unit| puy_fmt::uses_sort_key(unit));
    format!("uses\n  {};", units.join(",\n  "))
}

/// The files of a template for the package `name` (`docs/spec/packages.md` 9.6).
fn template_files(name: &str, template: Template) -> Result<Vec<NewFile>, Failure> {
    let prefix = manifest::unit_prefix(name);
    if let Some(part) = prefix
        .split('.')
        .find(|p| puy_core::syntax::SyntaxKind::reserved_word(&p.to_ascii_lowercase()).is_some())
    {
        return Err(failure(
            2,
            crate::args::usage_text(
                Some("init"),
                &format!(
                    "the package name `{name}` makes the unit name `{prefix}`, and `{part}` is a reserved word; pass another `--name`"
                ),
            ),
        ));
    }
    let unit_path = format!("src/{}", prefix.replace('.', "/"));
    let bin = format!("bin/{}.pas", name.rsplit('/').next().unwrap_or(name));
    let mut files = vec![NewFile {
        rel: "puy.toml".to_string(),
        text: package_table(
            name,
            manifest::latest_edition(),
            &manifest::Version::current().to_string(),
            template == Template::Lib,
        ),
    }];
    // The test is under `tests/`: it sees the public part of the unit, and its name does not have
    // to start with the prefix of the package (E2509)
    let last = prefix.rsplit('.').next().unwrap_or(&prefix);
    let test_rel = format!("tests/{last}_test.pas");
    let test = format!(
        "unit {last}_test;\n\ninterface\n\nimplementation\n\n{uses}\n\n\
         [Test]\nprocedure GreetsByName;\nbegin\n  Assert(Greeting('Puy') = 'Hello, Puy!');\nend;\n\n\
         [Test]\nprocedure GreetsTheWorld;\nbegin\n  Assert(Greeting('') = 'Hello, world!');\nend;\n\nend.\n",
        uses = template_uses(["Puy.Testing", &prefix]),
    );
    let greeting = "function Greeting(const Name: string): string;\nbegin\n  if Name = '' then\n    \
         Result := 'Hello, world!'\n  else\n    Result := 'Hello, ' + Name + '!';\nend;\n";
    match template {
        Template::Cli | Template::Lib => {
            files.push(NewFile {
                rel: format!("{unit_path}.pas"),
                text: format!(
                    "unit {prefix};\n\ninterface\n\n// The greeting for Name (the world when it is empty).\n\
                     function Greeting(const Name: string): string;\n\nimplementation\n\n{greeting}\nend.\n"
                ),
            });
            files.push(NewFile {
                rel: test_rel.clone(),
                text: test.clone(),
            });
            if template == Template::Cli {
                files.push(NewFile {
                    rel: bin,
                    text: format!(
                        "program Main;\n\n{uses}\n\nbegin\n  if ParamCount > 0 then\n    \
                         WriteLn(Greeting(ParamStr(1)))\n  else\n    WriteLn(Greeting(''));\nend.\n",
                        uses = template_uses([&prefix]),
                    ),
                });
            }
        }
        Template::Web => {
            files.push(NewFile {
                rel: format!("{unit_path}.pas"),
                text: format!(
                    "unit {prefix};\n\ninterface\n\n{uses}\n\n\
                     // The greeting for Name (the world when it is empty).\n\
                     function Greeting(const Name: string): string;\n\
                     // Answers a request: the greeting at `/` (`/?name=Puy`), 404 elsewhere.\n\
                     function Handle(const Request: THttpServerRequest): THttpServerResponse;\n\n\
                     implementation\n\n{greeting}\n\
                     function Handle(const Request: THttpServerRequest): THttpServerResponse;\nbegin\n  \
                     if Request.Path = '/' then\n    \
                     Result := THttpServerResponse.Text(Greeting(Request.QueryParam('name')))\n  else\n    \
                     Result := THttpServerResponse.Text('not found', 404);\nend;\n\nend.\n",
                    uses = template_uses(["Puy.Net.HttpServer"]),
                ),
            });
            files.push(NewFile {
                rel: test_rel.clone(),
                text: test.clone(),
            });
            files.push(NewFile {
                rel: bin,
                text: format!(
                    "program Main;\n\n{uses}\n\n\
                     begin\n  var Server := THttpServer.Create(Handle);\n  \
                     Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 8080));\n  \
                     WriteLn('serving on http://', Server.LocalEndPoints[0].ToString);\n  \
                     Server.Run;\nend.\n",
                    uses = template_uses(["Puy.Net.Sockets", "Puy.Net.HttpServer", &prefix]),
                ),
            });
        }
    }
    Ok(files)
}

/// A path from the normalized absolute root to the normalized absolute target.
/// Distinct filesystem roots (such as Windows drives) have no relative path between them.
fn relative_path(root: &Path, target: &Path) -> Option<String> {
    let common = root
        .components()
        .zip(target.components())
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return None;
    }
    let up = root.components().count() - common;
    let mut path = PathBuf::new();
    path.extend(std::iter::repeat_n("..", up));
    path.extend(target.components().skip(common));
    let mut text = path.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        text.push('.');
    } else if crate::deps::is_absolute(&text) {
        // A first component like "a:b" can be a directory name on Unix.
        text.insert_str(0, "./");
    }
    Some(text)
}

/// The new value of a script dependency's path, if moving the metadata changes its base.
fn relocated_dependency_path(
    script_dir: &Path,
    root: &Path,
    path: &str,
) -> Result<Option<String>, String> {
    if script_dir == root || crate::deps::is_absolute(path) {
        return Ok(None);
    }
    let target = manifest::absolute(&script_dir.join(path.replace('\\', "/")));
    relative_path(root, &target).map(Some).ok_or_else(|| {
        format!(
            "cannot make the dependency path '{}' relative to '{}': the paths have different roots",
            target.display(),
            root.display()
        )
    })
}

/// The files of a package made from the script `from` (`--from`), and the script and its test
/// to take away afterwards.
fn from_script(
    from: &str,
    name: &str,
    dir: &Path,
    opts: &Options,
) -> Result<(Vec<NewFile>, Vec<PathBuf>), Failure> {
    let path = Path::new(from);
    let bytes = std::fs::read(from).map_err(|e| {
        let d = Diagnostic::new(
            Code::F(2),
            Severity::Error,
            format!(
                "cannot read `{from}`: {}",
                puy_host::HostError::from_io(&e).fixed_text()
            ),
            Stage::Driver,
        );
        output::emit_standalone(&d, opts, false);
        failure(2, String::new())
    })?;
    let loaded = manifest::load_by_metadata(from, &bytes);
    if loaded.diagnostics.iter().any(Diagnostic::is_error) {
        let mut sources = puy_core::source::SourceMap::new();
        sources.add(puy_core::source::SourceFile::new(from, bytes.clone()));
        for (shown, b) in &loaded.files {
            sources.add(puy_core::source::SourceFile::new(shown.clone(), b.clone()));
        }
        output::emit_diagnostics(&loaded.diagnostics, &sources, opts, false, None);
        return Err(failure(1, String::new()));
    }
    let m = loaded.manifest.as_ref().expect("a manifest without errors");
    let toolchain = m
        .toolchain
        .clone()
        .unwrap_or_else(manifest::Version::current)
        .to_string();
    let mut toml = package_table(name, &m.edition, &toolchain, false);
    let mut script = bytes.clone();
    if let Some((range, text)) = manifest::inline_metadata(&bytes) {
        let mut script_dir = manifest::absolute(path);
        script_dir.pop();
        let root = manifest::absolute(dir);
        let rest = crate::edit::remove_root_keys(text, &["toolchain", "edition"])
            .and_then(|rest| {
                crate::edit::rewrite_dependency_paths(&rest, |path| {
                    relocated_dependency_path(&script_dir, &root, path)
                })
            })
            .map_err(|e| {
                failure(
                    1,
                    format!(
                        "error: cannot move the inline metadata of `{from}`: {}",
                        e.message
                    ),
                )
            })?;
        let rest = rest.trim_start_matches(['\n', '\r', ' ', '\t']).trim_end();
        if !rest.is_empty() {
            // The keys before the first header belong to the root, so they go before `[package]`
            let first = rest
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('#'))
                .unwrap_or("");
            toml = if first.starts_with('[') {
                format!("{toml}\n{rest}\n")
            } else {
                format!("{rest}\n\n{toml}")
            };
        }
        // The comment goes, with the line break after it
        let mut end = range.end;
        if bytes[end..].starts_with(b"\r\n") {
            end += 2;
        } else if bytes[end..].starts_with(b"\n") {
            end += 1;
        }
        script = [&bytes[..range.start], &bytes[end..]].concat();
    }
    let file = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut files = vec![
        NewFile {
            rel: "puy.toml".to_string(),
            text: toml,
        },
        NewFile {
            rel: format!("bin/{file}"),
            text: String::from_utf8_lossy(&script).into_owned(),
        },
    ];
    let mut moved = vec![path.to_path_buf()];
    // The test next to the script goes with it
    if let Some(stem) = file.strip_suffix(".pas") {
        let test = path.with_file_name(format!("{stem}_test.pas"));
        if let Ok(b) = std::fs::read(&test) {
            files.push(NewFile {
                rel: format!("bin/{stem}_test.pas"),
                text: String::from_utf8_lossy(&b).into_owned(),
            });
            moved.push(test);
        }
    }
    Ok((files, moved))
}

/// `puy init` (`docs/spec/packages.md` 9.6).
pub fn init(args: &InitArgs, opts: &Options) -> u8 {
    match make(args, opts) {
        Ok(()) => 0,
        Err(f) => {
            if !f.message.is_empty() {
                eprintln!("{}", f.message);
            }
            f.code
        }
    }
}

fn make(args: &InitArgs, opts: &Options) -> Result<(), Failure> {
    let dir = PathBuf::from(args.dir.as_deref().unwrap_or("."));
    let shown = |rel: &str| match &args.dir {
        Some(d) => format!("{}/{rel}", d.trim_end_matches(['/', '\\'])),
        None => rel.to_string(),
    };
    if dir.join("puy.toml").exists() {
        return Err(failure(
            1,
            format!("error: `{}` already exists", shown("puy.toml")),
        ));
    }
    std::fs::create_dir_all(&dir).map_err(|e| {
        failure(
            1,
            format!(
                "error: cannot make `{}`: {}",
                dir.display(),
                puy_host::HostError::from_io(&e).fixed_text()
            ),
        )
    })?;
    let name = package_name(args, &dir)?;
    let (mut files, moved) = match &args.from {
        Some(from) => from_script(from, &name, &dir, opts)?,
        None => (template_files(&name, args.template)?, Vec::new()),
    };
    // An existing `.gitignore` is the user's: it stays as it is
    if !dir.join(".gitignore").exists() {
        files.insert(
            1,
            NewFile {
                rel: ".gitignore".to_string(),
                text: "dist/\n".to_string(),
            },
        );
    }
    // Nothing is written when a file is there already
    if let Some(f) = files.iter().find(|f| dir.join(&f.rel).exists()) {
        return Err(failure(
            1,
            format!("error: `{}` already exists", shown(&f.rel)),
        ));
    }
    for f in &files {
        let path = dir.join(&f.rel);
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, &f.text));
        if let Err(e) = written {
            return Err(failure(
                1,
                format!(
                    "error: cannot write `{}`: {}",
                    shown(&f.rel),
                    puy_host::HostError::from_io(&e).fixed_text()
                ),
            ));
        }
    }
    for m in &moved {
        if let Err(e) = std::fs::remove_file(m) {
            return Err(failure(
                1,
                format!(
                    "error: cannot remove `{}`: {}",
                    m.display(),
                    puy_host::HostError::from_io(&e).fixed_text()
                ),
            ));
        }
    }
    match opts.format {
        Format::Json => {
            let list: Vec<String> = files.iter().map(|f| json_string(&f.rel)).collect();
            let moved: Vec<String> = moved
                .iter()
                .map(|m| json_string(&m.to_string_lossy()))
                .collect();
            println!(
                "{{\"schema\":\"puy.init/1\",\"ok\":true,\"name\":{},\"files\":[{}],\"moved\":[{}]}}",
                json_string(&name),
                list.join(","),
                moved.join(",")
            );
        }
        Format::Text => {
            for f in &files {
                eprintln!("created `{}`", shown(&f.rel));
            }
            for m in &moved {
                eprintln!("moved `{}`", m.display());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{name_from_directory, relative_path, relocated_dependency_path};
    use std::path::Path;

    // A directory name is lowercased, with `-` for what a package name cannot have.
    #[test]
    fn names_from_directories() {
        for (dir, name) in [
            ("hello", "hello"),
            ("My_App", "my-app"),
            ("tool 2", "tool-2"),
            ("Ünicode", "-nicode"),
        ] {
            assert_eq!(name_from_directory(dir), name, "{dir}");
        }
    }

    // Only whole components match, with one parent step for each remaining root component.
    #[test]
    fn relative_path_from_a_different_depth() {
        assert_eq!(
            relative_path(
                Path::new("/project/apps/nested"),
                Path::new("/project/app/lib")
            ),
            Some("../../app/lib".to_owned())
        );
    }

    // A dependency at the package root is written as the current directory.
    #[test]
    fn relative_path_to_the_root_itself() {
        let root = Path::new("/project/app");
        assert_eq!(relative_path(root, root), Some(".".to_owned()));
    }

    // Dot segments and both dependency path separators are folded relative to the old base.
    #[test]
    fn relocated_path_folds_dot_segments() {
        let script_dir = super::manifest::absolute(Path::new("/project/tools/deep"));
        let root = super::manifest::absolute(Path::new("/project/app"));
        assert_eq!(
            relocated_dependency_path(&script_dir, &root, r"..\.\..\lib"),
            Ok(Some("../lib".to_owned()))
        );
    }

    // Absolute values are kept as written and are never based on either directory.
    #[test]
    fn absolute_dependency_paths_are_unchanged() {
        let script_dir = Path::new("/project/tools");
        let root = Path::new("/project/app");
        for path in ["/project/lib", r"C:\project\lib", r"\\server\share\lib"] {
            assert_eq!(
                relocated_dependency_path(script_dir, root, path),
                Ok(None),
                "{path}"
            );
        }
    }

    // Distinct Windows volumes have no common path components.
    #[cfg(windows)]
    #[test]
    fn cannot_relocate_dependency_between_drives() {
        assert_eq!(
            relocated_dependency_path(
                Path::new(r"C:\project\tools"),
                Path::new(r"D:\project\app"),
                "../lib",
            ),
            Err("cannot make the dependency path 'C:\\project\\lib' relative to 'D:\\project\\app': the paths have different roots".to_owned())
        );
    }
}
