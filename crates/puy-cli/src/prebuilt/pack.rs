//! `puy extensions pack` (`docs/spec/build.md` 6.10): makes the package of a prebuilt extension
//! from a shared library, and joins the packages made on the computers of other targets into one.
//!
//! A library is machine code: a child process of puy (the hidden command [`DESCRIBE_COMMAND`]) loads it
//! and writes what it registers as JSON, so that one that crashes does not take puy with it.

use std::path::Path;

use puy_core::diagnostics::Diagnostic;
use puy_core::diagnostics::json::JsonWriter;
use puy_core::driver::{CompileOptions, compile};
use puy_core::ext::fingerprint;
use puy_core::ir::lower::declared_extensions;
use puy_core::package::EDITIONS;
use puy_core::source::MemorySourceProvider;

use super::link::Linking;
use super::{
    DESCRIBE_COMMAND, DESCRIPTION, EXTENSION, Files, Library, MAX_BYTES, Package, Unit, e2517,
    hex64, is_package, unit_file,
};
use crate::archive::{Archive, sha256_hex};
use crate::args::{Format, Options, PackArgs};
use crate::json::Json;
use crate::output;

/// Why nothing is packed.
enum Stop {
    /// The error to report
    Error(Box<Diagnostic>),
    /// The errors were reported
    Reported,
}

impl From<String> for Stop {
    fn from(message: String) -> Stop {
        Stop::Error(Box::new(e2517(message)))
    }
}

/// An E2517 with `message` and `note`.
fn noted<T>(message: String, note: String) -> Result<T, Stop> {
    Err(Stop::Error(Box::new(e2517(message).with_note(note))))
}

/// What the hidden command writes: the registration table of the library at `path`, or why it
/// cannot be loaded.
pub fn describe(path: &str) -> u8 {
    #[cfg(target_pointer_width = "64")]
    let described =
        crate::runtime::c_abi::describe_library(Path::new(path)).map_err(|e| e.to_string());
    #[cfg(not(target_pointer_width = "64"))]
    let described: Result<String, String> = Err(format!(
        "cannot load the extension `{path}`: prebuilt extensions need a 64-bit system"
    ));
    match described {
        Ok(json) => {
            // On a line of its own: the library may have written to the standard output
            println!("\n{json}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// `puy extensions pack`. Returns the exit code.
pub fn pack(args: &PackArgs, opts: &Options) -> u8 {
    let packed = match pack_inputs(args, opts) {
        Ok(packed) => packed,
        Err(Stop::Error(d)) => {
            output::emit_standalone_with_notes(&d, opts);
            return 1;
        }
        Err(Stop::Reported) => return 1,
    };
    let p = &packed.package;
    if opts.format == Format::Json {
        let mut w = JsonWriter::new();
        w.begin_object();
        w.field_string("schema", "puy.extensions-pack/1");
        w.field_string("path", &packed.path);
        w.field_string("sha256", &packed.sha256);
        w.field_string("name", &p.name);
        w.field_string("version", &p.version.to_string());
        w.field_array("units");
        for u in &p.units {
            w.string(&u.name);
        }
        w.end_array().end_field();
        w.field_array("targets");
        for t in p.targets() {
            w.string(t);
        }
        w.end_array().end_field();
        w.end_object();
        println!("{}", w.finish());
    } else {
        let targets: Vec<&str> = p.targets().collect();
        eprintln!(
            "packed `{}`: {} {} for {}",
            packed.path,
            p.name,
            p.version,
            targets.join(", ")
        );
    }
    0
}

/// A package that was written.
struct Packed {
    package: Package,
    path: String,
    sha256: String,
}

fn pack_inputs(args: &PackArgs, opts: &Options) -> Result<Packed, Stop> {
    // The first input gives the declarations, and the others must have the same
    let mut joined: Option<(&str, Package, Files)> = None;
    for input in &args.inputs {
        let (mut package, files) = if is_package(input) {
            let (package, files, _) = super::read(Path::new(input), input)?;
            (package, files)
        } else {
            from_library(input, args, opts)?
        };
        package.sort();
        joined = Some(match joined.take() {
            None => (input, package, files),
            Some((first, mut all, mut all_files)) => {
                join((first, &mut all), (input, &package))?;
                let libraries = package.libraries.iter().map(|l| &l.file);
                all_files.extend(libraries.map(|file| (file.clone(), files[file].clone())));
                (first, all, all_files)
            }
        });
    }
    let (_, mut package, inputs) = joined.expect("the command has an input");
    for (what, given, has) in [
        ("name", &args.name, package.name.clone()),
        ("version", &args.version, package.version.to_string()),
    ] {
        if let Some(given) = given.as_ref().filter(|g| **g != has) {
            let input = &args.inputs[0];
            return Err(format!("the {what} of `{input}` is `{has}`, not `{given}`").into());
        }
    }
    check_units(&package, opts)?;
    // The same package for every order of the inputs: only the files it names are taken
    package.sort();
    let units = package.units.iter().map(|u| unit_file(&u.name));
    let mut files: Files = units
        .chain(package.libraries.iter().map(|l| l.file.clone()))
        .map(|file| {
            let bytes = inputs[&file].clone();
            (file, bytes)
        })
        .collect();
    files.insert(DESCRIPTION.to_string(), package.description().into_bytes());
    let size: usize = files.values().map(Vec::len).sum();
    if size > MAX_BYTES {
        return Err(format!(
            "cannot pack the extension: its files hold more than {MAX_BYTES} bytes"
        )
        .into());
    }
    let bytes = Archive { files }
        .write()
        .map_err(|why| format!("cannot pack the extension: {why}"))?;
    let path = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{}-{}.{EXTENSION}", package.name, package.version));
    crate::deps::write_atomically(Path::new(&path), &bytes).map_err(|e| {
        format!(
            "cannot write `{path}`: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        )
    })?;
    Ok(Packed {
        package,
        path,
        sha256: sha256_hex(&bytes),
    })
}

/// Adds the libraries of the package of `input` to that of `first`, which must be the same
/// extension: the declarations are the same on every target.
fn join(
    (first, all): (&str, &mut Package),
    (input, package): (&str, &Package),
) -> Result<(), Stop> {
    let id = |p: &Package| format!("{} {}", p.name, p.version);
    if id(all) != id(package) {
        return Err(format!("`{first}` is {} and `{input}` is {}", id(all), id(package)).into());
    }
    let differ = |what: String| {
        noted(
            format!("`{first}` and `{input}` {what}"),
            "the declarations of an extension are the same on every target: tell the systems \
             apart inside the functions"
                .to_string(),
        )
    };
    let only = |a: &Package, b: &Package| {
        let of_b = |u: &&Unit| !b.units.iter().any(|v| v.name == u.name);
        a.units.iter().find(of_b).map(|u| u.name.clone())
    };
    if let Some(unit) = only(all, package).or_else(|| only(package, all)) {
        return differ(format!("do not both have the unit `{unit}`"));
    }
    for u in &all.units {
        if !package.units.contains(u) {
            return differ(format!(
                "have different declarations of the unit `{}`",
                u.name
            ));
        }
    }
    let built = |p: &Package| (p.edition.clone(), p.abi, p.tables.clone());
    if built(all) != built(package) {
        return noted(
            format!("`{first}` and `{input}` were built for different versions of puy"),
            "build the library of every target with the same `puy-ext` or `puy_extension.h`"
                .to_string(),
        );
    }
    for l in &package.libraries {
        if all.libraries.iter().any(|a| a.target == l.target) {
            return Err(format!(
                "`{first}` and `{input}` both have a library for `{}`",
                l.target
            )
            .into());
        }
        all.libraries.push(l.clone());
    }
    Ok(())
}

/// How the `puy` that loads the library `input` (`bytes`) is linked, by the libc the library needs,
/// and the target of the library.
fn loader_of(input: &str, bytes: &[u8]) -> Result<(Option<Linking>, String), Stop> {
    let host = crate::build::host_target()
        .ok_or_else(|| format!("cannot pack `{input}`: this computer has no target"))?;
    let Some(own) = Linking::of_this_puy() else {
        return Ok((None, host.to_string()));
    };
    let needed = puy_exe::elf::needed_libraries(bytes).map_err(|why| {
        format!("cannot load the extension `{input}`: not a shared library of this system: {why}")
    })?;
    // glibc numbers its library, and musl does not
    let linking = if needed.iter().any(|n| n.starts_with("libc.so.")) {
        Linking::Gnu
    } else if needed
        .iter()
        .any(|n| n == "libc.so" || n.starts_with("libc.musl-"))
    {
        Linking::Musl
    } else if own == Linking::Static {
        // It needs neither
        Linking::Gnu
    } else {
        own
    };
    Ok((Some(linking), linking.toolchain(host)))
}

/// The package of the shared library `input`, for this computer's target.
fn from_library(input: &str, args: &PackArgs, opts: &Options) -> Result<(Package, Files), Stop> {
    let bytes = std::fs::read(input).map_err(|e| {
        let why = match e.kind() {
            std::io::ErrorKind::NotFound => "file not found".to_string(),
            _ => puy_host::HostError::from_io(&e).fixed_text().to_string(),
        };
        format!("cannot load the extension `{input}`: {why}")
    })?;
    let (linking, target) = loader_of(input, &bytes)?;
    let described = load_in_child(input, linking, opts)?;
    let broken = || format!("cannot load the extension `{input}`: its description is not valid");
    let list = |json: &Json, key: &str| match json.get(key) {
        Some(Json::Array(items)) => Some(items.clone()),
        _ => None,
    };
    let text = |json: &Json, key: &str| Some(json.get(key)?.as_str()?.to_string());
    let number = |json: &Json, key: &str| match json.get(key) {
        Some(Json::Number(n)) => n.parse::<u32>().ok(),
        _ => None,
    };
    let names = |json: &Json, key: &str| {
        list(json, key)?
            .iter()
            .map(|i| i.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()
    };
    let abi = number(&described, "abi").ok_or_else(broken)?;
    let tables = list(&described, "tables")
        .and_then(|t| {
            t.iter()
                .map(|t| Some((text(t, "name")?, number(t, "revision")?)))
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(broken)?;
    let mut units = list(&described, "units")
        .and_then(|u| {
            u.iter()
                .map(|u| {
                    Some(Unit {
                        name: text(u, "name")?,
                        fingerprint: hex64(&text(u, "fingerprint")?)?,
                        functions: names(u, "functions")?,
                        classes: names(u, "classes")?,
                        capabilities: names(u, "capabilities")?,
                        source: text(u, "source")?,
                    })
                })
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(broken)?;
    let mut files = Files::new();
    for u in &mut units {
        if !super::is_unit_name(&u.name) {
            return Err(format!(
                "`{input}` registers the unit `{}`, which is not a name",
                u.name
            )
            .into());
        }
        if u.source.is_empty() {
            u.source = declarations(input, u, args)?;
        }
        files.insert(unit_file(&u.name), u.source.clone().into_bytes());
    }
    let glibc = match target.ends_with("-gnu") {
        true => puy_exe::elf::needed_glibc(&bytes)
            .map_err(|why| format!("cannot pack `{input}`: {why}"))?,
        false => None,
    };
    let file_name = Path::new(input)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file = format!("lib/{target}/{file_name}");
    if !crate::archive::safe_path(&file) {
        return Err(
            format!("cannot pack `{input}`: `{file_name}` cannot be a name in a package").into(),
        );
    }
    let library = Library {
        file: file.clone(),
        size: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
        glibc,
        target,
    };
    files.insert(file, bytes);
    let (Some(name), Some(version)) = (&args.name, &args.version) else {
        unreachable!("a library is given with `--name` and `--version`");
    };
    let version = crate::manifest::Version::parse(version).expect("checked with the arguments");
    Ok((
        Package {
            name: name.clone(),
            version,
            // The declarations are written for this puy
            edition: EDITIONS.last().expect("an edition").to_string(),
            abi,
            tables,
            units,
            libraries: vec![library],
        },
        files,
    ))
}

/// The declarations of the unit `u`, which the library `input` does not carry (one written in
/// C): the file of the unit in the folder of `--units`.
fn declarations(input: &str, u: &Unit, args: &PackArgs) -> Result<String, Stop> {
    let Some(dir) = &args.units else {
        return noted(
            format!(
                "`{input}` does not carry the declarations of the unit `{}`",
                u.name
            ),
            format!("give the folder with `{}.pas` with `--units <dir>`", u.name),
        );
    };
    let path = format!("{}{}.pas", crate::deps::as_prefix(dir), u.name);
    let bytes = std::fs::read(&path).map_err(|e| {
        format!(
            "cannot read the declarations `{path}`: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        )
    })?;
    let source = String::from_utf8(bytes)
        .map_err(|_| format!("the declarations `{path}` are not valid UTF-8"))?;
    let found = fingerprint(&source);
    if found != u.fingerprint {
        // Git may have checked out LF declarations with CRLF on Windows.
        if source.contains("\r\n") {
            let lf = source.replace("\r\n", "\n");
            if fingerprint(&lf) == u.fingerprint {
                return Ok(lf);
            }
        }
        return noted(
            format!("the declarations `{path}` are not those `{input}` was built with"),
            format!(
                "the fingerprint in the library is 0x{:016x}, and that of the file is \
                 0x{found:016x}",
                u.fingerprint
            ),
        );
    }
    Ok(source)
}

/// Loads the library `input` in a child process, of the `puy` that is linked as `linking`, and
/// returns what it registers.
fn load_in_child(input: &str, linking: Option<Linking>, opts: &Options) -> Result<Json, Stop> {
    let cannot = |e: std::io::Error| {
        format!(
            "cannot run puy to load `{input}`: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        )
    };
    let mut puy = match linking {
        Some(linking) => {
            let offline = opts.offline || crate::config::offline_by_environment();
            super::start::puy(linking, offline).map_err(Stop::Error)?.0
        }
        None => std::process::Command::new(crate::own_executable().map_err(cannot)?),
    };
    let out = puy
        .args([DESCRIBE_COMMAND, input])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(cannot)?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    // The library may write before the description, and after it what C keeps in a buffer until
    // the end of the process
    let described = stdout
        .lines()
        .filter_map(|line| crate::json::parse(line).ok())
        .find(|json| json.get("abi").is_some());
    if out.status.success()
        && let Some(json) = described
    {
        return Ok(json);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let last = stderr.lines().rfind(|l| !l.trim().is_empty());
    match last {
        Some(why) if out.status.code() == Some(1) && why.starts_with("cannot load") => {
            Err(why.to_string().into())
        }
        _ => noted(
            format!("cannot load the extension `{input}`: the process that loaded it stopped"),
            last.map_or_else(|| out.status.to_string(), |l| l.trim().to_string()),
        ),
    }
}

/// Checks the declarations of the package: that they compile, and that the libraries register
/// what they declare and nothing else.
fn check_units(package: &Package, opts: &Options) -> Result<(), Stop> {
    let mut set = crate::runtime::extensions();
    let units = package.extensions();
    if let Some(why) = super::conflict(&package.name, &units, &set, &[]) {
        return Err(why.into());
    }
    for e in &units {
        set.add(e);
    }
    let names: Vec<&str> = units.iter().map(|e| e.unit).collect();
    let program = format!(
        "program Pack;\nuses\n  {};\nbegin\nend.\n",
        names.join(", ")
    );
    let mut out = compile(
        "<pack>",
        program.into_bytes(),
        &mut MemorySourceProvider::new(),
        &CompileOptions {
            extensions: set,
            ..Default::default()
        },
    );
    out.diagnostics.retain(Diagnostic::is_error);
    if !out.diagnostics.is_empty() {
        output::emit_diagnostics(&out.diagnostics, &out.sources, opts, false, None);
        return Err(Stop::Reported);
    }
    let program = out.stages.hir.expect("a program without errors");
    let declared = declared_extensions(&program);
    for u in &package.units {
        let Some(d) = declared
            .iter()
            .find(|d| d.unit.eq_ignore_ascii_case(&u.name))
        else {
            return Err(format!("the unit `{}` has no declarations", u.name).into());
        };
        for (what, declared, registered) in [
            ("function", &d.functions, &u.functions),
            ("class", &d.classes, &u.classes),
        ] {
            let missing = |from: &[String], of: &[String]| {
                of.iter()
                    .find(|name| !from.iter().any(|n| n.eq_ignore_ascii_case(name)))
                    .cloned()
            };
            if let Some(name) = missing(registered, declared) {
                return Err(format!(
                    "the declarations have the {what} `{}.{name}`, which the library does not \
                     register",
                    u.name
                )
                .into());
            }
            if let Some(name) = missing(declared, registered) {
                return Err(format!(
                    "the library registers the {what} `{}.{name}`, which the declarations do not \
                     have",
                    u.name
                )
                .into());
            }
        }
    }
    Ok(())
}
