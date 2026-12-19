//! Embeds the cases under `tests/` at build time (`docs/design/testing.md` chapter 2).
//!
//! A case is a set of files sharing a stem. Each `<stem>.pas` is a case, and the `<stem>.*` files
//! in the same directory belong to it. Since they are embedded with `include_bytes!`, running the tests
//! needs no file system (works under `wasmtime` too).

use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let tests_dir = manifest.join("../../tests");
    let tests_dir = tests_dir.canonicalize().unwrap_or(tests_dir);
    println!("cargo:rerun-if-changed={}", tests_dir.display());
    let mut cases: Vec<(String, String, Vec<PathBuf>)> = Vec::new(); // (group, name, files)
    // (group, name, directory, stem, files)
    let mut package_cases: Vec<(String, String, PathBuf, String, Vec<PathBuf>)> = Vec::new();
    // `examples/` (the sample programs next to `tests/`) is a group of its own: each program, and
    // each package directory with `puy.toml` (its program is `main.pas`), runs with leak checking
    // and must finish cleanly, with no expectation files (`docs/design/testing.md` 3.11)
    let examples_dir = tests_dir.join("../examples");
    println!("cargo:rerun-if-changed={}", examples_dir.display());
    // `web/` holds the cases of the browser runtime: they are in the table for `check-web`, but get
    // no test of their own here (`docs/design/testing.md` 3.12)
    for group in ["diff", "golden", "lifetime", "examples", "web"] {
        let dir = if group == "examples" {
            examples_dir.clone()
        } else {
            tests_dir.join(group)
        };
        if !dir.is_dir() {
            continue;
        }
        let mut files: Vec<PathBuf> = Vec::new();
        collect(&dir, &mut files);
        // `examples/web/` holds the browser examples and their native server, which do not run
        // here: `check-web-build` builds them for `web` and runs them (`docs/design/testing.md`
        // 3.11). The formatter's checks below still cover them.
        if group == "examples" {
            let web = dir.join("web");
            files.retain(|f| !f.starts_with(&web));
        }
        // `dist/` in a package holds what `puy build` wrote there (an example built in place,
        // as `docs/guide/embedded-site.md` does): not files of the case, and no reason to run
        // this again when they change
        let dists: Vec<PathBuf> = files
            .iter()
            .filter(|f| f.file_name().is_some_and(|n| n == "puy.toml"))
            .filter_map(|f| f.parent().map(|p| p.join("dist")))
            .collect();
        files.retain(|f| !dists.iter().any(|d| f.starts_with(d)));
        files.sort();
        for f in &files {
            println!("cargo:rerun-if-changed={}", f.display());
        }
        // A directory with `puy.toml` is one case: a package whose program is `main.pas`
        // (`docs/design/testing.md` 3.6). Its files are named by their path inside it.
        let packages: Vec<PathBuf> = files
            .iter()
            .filter(|f| f.file_name().is_some_and(|n| n == "puy.toml"))
            .filter_map(|f| f.parent().map(Path::to_path_buf))
            .collect();
        for pkg in &packages {
            // An example with `[extensions]` needs Cargo to build its custom puy, which this
            // runner cannot do: `examples_expr_calc_with_cargo` in `puy-cli` runs it
            // (`docs/design/testing.md` 3.11). Its files stay out of the other cases below.
            if group == "examples" && has_extensions(pkg) {
                continue;
            }
            let name = case_name(group, &pkg.file_name().unwrap().to_string_lossy());
            let mine: Vec<PathBuf> = files
                .iter()
                .filter(|f| f.starts_with(pkg))
                .cloned()
                .collect();
            let stem = package_stem(pkg, &mine);
            package_cases.push((group.to_string(), name, pkg.clone(), stem, mine));
        }
        let files: Vec<PathBuf> = files
            .into_iter()
            .filter(|f| !packages.iter().any(|p| f.starts_with(p)))
            .collect();
        // Group by stem
        let pas: Vec<&PathBuf> = files
            .iter()
            .filter(|f| {
                f.extension().is_some_and(|e| e == "pas")
                    && !f.to_string_lossy().ends_with(".fixed.pas")
            })
            .collect();
        // The examples follow the same layout as `examples_run_cleanly` in `puy-cli`: programs and
        // package directories directly under `examples/`, nothing deeper (`docs/design/testing.md`
        // 3.11). Anything else would run here but be skipped there.
        if group == "examples" {
            for p in packages.iter().chain(pas.iter().copied()) {
                assert!(
                    p.parent() == Some(dir.as_path()),
                    "examples must be directly under `examples/`: {}",
                    p.display()
                );
            }
        }
        for p in pas {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            let parent = p.parent().unwrap();
            let mine: Vec<PathBuf> = files
                .iter()
                .filter(|f| f.parent() == Some(parent) && stem_of(f) == stem)
                .cloned()
                .collect();
            let name = case_name(group, &stem);
            cases.push((group.to_string(), name, mine));
        }
    }
    // The formatter's cases (`docs/design/testing.md` 3.2): `<name>.pas` is the input, and the
    // files of the same stem (`<name>.fmt.pas`, `.diag`, `.json`) its expectations
    let fmt_dir = tests_dir.join("fmt");
    let mut fmt_cases: Vec<(String, String, Vec<PathBuf>)> = Vec::new(); // (name, dir, files)
    if fmt_dir.is_dir() {
        let mut files: Vec<PathBuf> = Vec::new();
        collect(&fmt_dir, &mut files);
        files.sort();
        for f in &files {
            println!("cargo:rerun-if-changed={}", f.display());
        }
        for p in files.iter().filter(|f| {
            f.extension().is_some_and(|e| e == "pas") && !f.to_string_lossy().ends_with(".fmt.pas")
        }) {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            let parent = p.parent().unwrap();
            let mine: Vec<PathBuf> = files
                .iter()
                .filter(|f| f.parent() == Some(parent) && stem_of(f) == stem)
                .cloned()
                .collect();
            let rel = parent.strip_prefix(&tests_dir).unwrap();
            let rel: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            fmt_cases.push((stem, rel.join("/"), mine));
        }
    }
    // A duplicate name is an error in the cases
    let mut names: Vec<&str> = cases
        .iter()
        .map(|c| c.1.as_str())
        .chain(package_cases.iter().map(|c| c.1.as_str()))
        .collect();
    names.sort();
    for w in names.windows(2) {
        if w[0] == w[1] {
            panic!("duplicate test case name: {}", w[0]);
        }
    }
    // The formatter's cases are tests of their own binary (`fmt_<name>`), so their names need only
    // differ among themselves
    let mut fmt_names: Vec<&str> = fmt_cases.iter().map(|c| c.0.as_str()).collect();
    fmt_names.sort();
    for w in fmt_names.windows(2) {
        if w[0] == w[1] {
            panic!("duplicate formatter case name: {}", w[0]);
        }
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut cases_rs = String::new();
    cases_rs.push_str(
        "/// Table of embedded cases (generated by build.rs).\npub static CASES: &[Case] = &[\n",
    );
    let mut tests_rs = String::new();
    for (group, name, files) in &cases {
        let stem = match group.as_str() {
            "examples" => name.strip_prefix("example_"),
            "web" => name.strip_prefix("web_"),
            _ => None,
        }
        .unwrap_or(name);
        cases_rs.push_str(&format!(
            "    Case {{ group: {group:?}, name: {name:?}, stem: {stem:?}, package: false, files: &[\n"
        ));
        for f in files {
            let fname = f.file_name().unwrap().to_string_lossy();
            cases_rs.push_str(&format!(
                "        ({fname:?}, include_bytes!({:?})),\n",
                f.display().to_string()
            ));
        }
        cases_rs.push_str("    ] },\n");
    }
    for (group, name, dir, stem, files) in &package_cases {
        cases_rs.push_str(&format!(
            "    Case {{ group: {group:?}, name: {name:?}, stem: {stem:?}, package: true, files: &[\n"
        ));
        for f in files {
            let rel: Vec<String> = f
                .strip_prefix(dir)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let rel = rel.join("/");
            cases_rs.push_str(&format!(
                "        ({rel:?}, include_bytes!({:?})),\n",
                f.display().to_string()
            ));
        }
        cases_rs.push_str("    ] },\n");
    }
    for (group, name) in cases
        .iter()
        .map(|c| (&c.0, &c.1))
        .chain(package_cases.iter().map(|c| (&c.0, &c.1)))
    {
        if group == "web" {
            continue;
        }
        let fn_name = format!("{group}_{}", name.replace('-', "_"));
        tests_rs.push_str(&format!(
            "#[test]\nfn {fn_name}() -> Result<(), String> {{\n    runner::run_case(puy_testsuite::find_case({name:?}).unwrap())\n}}\n\n"
        ));
    }
    cases_rs.push_str("];\n");
    cases_rs.push_str(
        "/// Table of the formatter's cases (generated by build.rs).\npub static FMT_CASES: &[FmtCase] = &[\n",
    );
    let mut fmt_tests_rs = String::new();
    for (name, dir, files) in &fmt_cases {
        cases_rs.push_str(&format!(
            "    FmtCase {{ name: {name:?}, dir: {dir:?}, files: &[\n"
        ));
        for f in files {
            let fname = f.file_name().unwrap().to_string_lossy();
            cases_rs.push_str(&format!(
                "        ({fname:?}, include_bytes!({:?})),\n",
                f.display().to_string()
            ));
        }
        cases_rs.push_str("    ] },\n");
        let fn_name = format!("fmt_{}", name.replace('-', "_"));
        fmt_tests_rs.push_str(&format!(
            "#[test]\nfn {fn_name}() -> Result<(), String> {{\n    run_fmt_case(puy_testsuite::find_fmt_case({name:?}).unwrap())\n}}\n\n"
        ));
    }
    cases_rs.push_str("];\n");
    // Every Pascal source under `tests/` and `examples/`, for the formatter's checks over all the
    // sources (`docs/design/formatter.md` 8.3). The standard library comes from `puy-stdlib`.
    let mut all_pas: Vec<PathBuf> = Vec::new();
    collect(&tests_dir, &mut all_pas);
    collect(&examples_dir, &mut all_pas);
    all_pas.retain(|f| f.extension().is_some_and(|e| e == "pas"));
    all_pas.sort();
    // The paths from the repository root: `examples_dir` is `tests/../examples`, which
    // `strip_prefix` would keep as it is
    let root = tests_dir.parent().unwrap();
    let all_pas: Vec<PathBuf> = all_pas
        .into_iter()
        .map(|f| f.canonicalize().unwrap_or(f))
        .collect();
    let mut fmt_sources_rs = String::from(
        "/// Every `.pas` under `tests/` and `examples/`: its path from the repository root, its\n\
         /// text and the error codes its case expects (generated by build.rs).\n\
         const ALL_SOURCES: &[(&str, &[u8], &[&str])] = &[\n",
    );
    for f in &all_pas {
        let codes = expected_codes(f, &tests_dir);
        println!("cargo:rerun-if-changed={}", f.display());
        let rel: Vec<String> = f
            .strip_prefix(root)
            .unwrap()
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        fmt_sources_rs.push_str(&format!(
            "    ({:?}, include_bytes!({:?}), &{codes:?}),\n",
            rel.join("/"),
            f.display().to_string()
        ));
    }
    fmt_sources_rs.push_str("];\n");
    fs::write(out_dir.join("fmt_sources.rs"), fmt_sources_rs).unwrap();
    cases_rs.push_str(&format!("/// Absolute path of `tests/` (used to write expectations with `PUY_UPDATE_GOLDEN=1`).\npub const TESTS_DIR: &str = {:?};\n", tests_dir.display().to_string()));
    fs::write(out_dir.join("cases.rs"), cases_rs).unwrap();
    fs::write(out_dir.join("tests.rs"), tests_rs).unwrap();
    fs::write(out_dir.join("fmt_tests.rs"), fmt_tests_rs).unwrap();
}

/// The examples share names with cases (`hello`), so their names (programs and packages) get a
/// prefix.
fn case_name(group: &str, name: &str) -> String {
    match group {
        "examples" => format!("example_{name}"),
        "web" => format!("web_{name}"),
        _ => name.to_string(),
    }
}

/// The file a package case passes to the compiler, without `.pas`: `main`, or for a package
/// without `main.pas` its one test unit under `src/` (`src/Calc_test`; `docs/design/testing.md`
/// 3.6), so that a case can check a test unit with its paired unit.
fn package_stem(pkg: &Path, files: &[PathBuf]) -> String {
    if pkg.join("main.pas").is_file() {
        return "main".to_string();
    }
    let tests: Vec<String> = files
        .iter()
        .filter_map(|f| f.strip_prefix(pkg).ok())
        .map(|f| {
            f.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/")
        })
        .filter(|f| f.starts_with("src/") && f.to_ascii_lowercase().ends_with("_test.pas"))
        .collect();
    match tests.as_slice() {
        [one] => one.strip_suffix(".pas").unwrap().to_string(),
        _ => panic!(
            "package case {} needs `main.pas` or exactly one `src/**/*_test.pas`",
            pkg.display()
        ),
    }
}

/// The error codes (`E0400`) the expectations of the case of the source `f` name: the files of
/// its stem next to it, or every file of the package or the `tests/cli/` case it is in. The
/// formatter may refuse the source only for those errors (`docs/design/formatter.md` 8.3); `*`
/// allows any.
fn expected_codes(f: &Path, tests_dir: &Path) -> Vec<String> {
    let cli = tests_dir.join("cli");
    let case_root = f
        .ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(tests_dir))
        .find(|d| d.join("puy.toml").is_file() || d.parent() == Some(cli.as_path()));
    let mut files: Vec<PathBuf> = Vec::new();
    match case_root {
        Some(dir) => collect(dir, &mut files),
        None => {
            let stem = stem_of(f);
            if let Ok(entries) = fs::read_dir(f.parent().unwrap()) {
                files.extend(
                    entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_file() && stem_of(p) == stem),
                );
            }
        }
    }
    let mut codes: Vec<String> = Vec::new();
    // A case of `puy fix` (with the expected `.fixed.pas`) may show only what the fix did: its
    // sources may have any error
    if files
        .iter()
        .any(|p| p.to_string_lossy().ends_with(".fixed.pas"))
    {
        codes.push("*".to_string());
    }
    for file in files
        .iter()
        .filter(|p| p.extension().is_none_or(|e| e != "pas"))
    {
        let Ok(bytes) = fs::read(file) else {
            continue;
        };
        for (i, w) in bytes.windows(5).enumerate() {
            let before = i.checked_sub(1).map(|j| bytes[j]);
            let after = bytes.get(i + 5);
            if w[0] == b'E'
                && w[1..].iter().all(u8::is_ascii_digit)
                && !before.is_some_and(|b| b.is_ascii_alphanumeric())
                && !after.is_some_and(u8::is_ascii_alphanumeric)
            {
                codes.push(String::from_utf8_lossy(w).into_owned());
            }
        }
    }
    codes.sort();
    codes.dedup();
    codes
}

fn stem_of(f: &Path) -> String {
    let name = f.file_name().unwrap().to_string_lossy();
    name.split('.').next().unwrap().to_string()
}

/// Whether the package in `dir` has an `[extensions]` table in its `puy.toml`.
fn has_extensions(dir: &Path) -> bool {
    fs::read_to_string(dir.join("puy.toml"))
        .expect("read puy.toml")
        .lines()
        .any(|line| line.trim() == "[extensions]")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p
            .file_name()
            .is_some_and(|n| n != ".gitkeep" && n != ".gitattributes" && n != "README.md")
        {
            out.push(p);
        }
    }
}
