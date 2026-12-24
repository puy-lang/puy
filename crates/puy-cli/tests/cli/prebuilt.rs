//! Prebuilt extensions (`docs/spec/build.md` 6.9, 6.10): the packages `puy extensions pack` makes
//! and `[extensions]` names with `prebuilt`. The packages of the tests are written here as
//! unpacked folders, with files that are no libraries: nothing but packing a library loads one.

use std::fs;
use std::path::{Path, PathBuf};

use super::{ensure_runtime, puy_in};

/// The declarations of the extension of the tests.
const UNIT: &str = "unit Acme.Sensor;
interface
type
  TSensor = class sealed(TRefObject)
  public
    constructor Create(Port: Integer); native;
    function Read: Integer; native;
  end;
function Scale(X: Integer): Integer; native;
implementation
end.
";

const PROGRAM: &str = "program App;
uses Acme.Sensor;
begin
  var S := TSensor.Create(1);
  WriteLn(Scale(S.Read));
end.
";

/// An empty directory for the test `name`.
fn directory(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("prebuilt")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The target of this computer as `puy build` names it.
fn host() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x64",
        ("linux", _) => "linux-arm64",
        ("macos", "x86_64") => "macos-x64",
        ("macos", _) => "macos-arm64",
        ("windows", "x86_64") => "windows-x64",
        _ => "windows-arm64",
    }
}

/// `host` as the target of a library.
fn host_library() -> String {
    match host() {
        linux if linux.starts_with("linux-") => format!("{linux}-gnu"),
        other => other.to_string(),
    }
}

/// A target that is not this computer's.
fn other_library() -> &'static str {
    if host() == "macos-arm64" {
        "windows-arm64"
    } else {
        "macos-arm64"
    }
}

/// Writes the unpacked package `folder` of `sensor` `version` with the declarations `unit` and a
/// library for each of `targets`.
fn write_package(folder: &Path, version: &str, unit: &str, targets: &[&str]) {
    let core = puy_runtime_native::c_abi::table_revision("core").expect("a table");
    let abi = puy_runtime_native::c_abi::abi_version();
    let mut text = format!(
        "format = 1\nname = \"sensor\"\nversion = \"{version}\"\nedition = \"2027\"\nabi = {abi}\n\
         \n[[table]]\nname = \"core\"\nrevision = {core}\n\
         \n[[unit]]\nname = \"Acme.Sensor\"\nfingerprint = \"{:016x}\"\n\
         functions = [\"TSensor.Create\", \"TSensor.Read\", \"Scale\"]\nclasses = [\"TSensor\"]\n\
         capabilities = [\"usb\"]\n",
        puy_core::ext::fingerprint(unit)
    );
    fs::create_dir_all(folder.join("units")).unwrap();
    fs::write(folder.join("units/Acme.Sensor.pas"), unit).unwrap();
    for target in targets {
        let bytes = format!("the library for {target}, {version}");
        let sha: String = ring::digest::digest(&ring::digest::SHA256, bytes.as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        fs::create_dir_all(folder.join("lib").join(target)).unwrap();
        fs::write(folder.join(format!("lib/{target}/sensor")), &bytes).unwrap();
        text.push_str(&format!(
            "\n[[library]]\ntarget = \"{target}\"\nfile = \"lib/{target}/sensor\"\nsize = {}\n\
             sha256 = \"{sha}\"\n",
            bytes.len()
        ));
    }
    fs::write(folder.join("extension.toml"), text).unwrap();
}

/// Writes the project of [`PROGRAM`] with the extension at `path` in `dir`.
fn write_project(dir: &Path, path: &str) {
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(dir.join("bin/app.pas"), PROGRAM).unwrap();
    write_manifest(dir, path);
}

fn write_manifest(dir: &Path, path: &str) {
    let text = format!(
        "[package]\nname = \"app\"\nedition = \"2027\"\n\n\
         [extensions]\nsensor = {{ prebuilt = \"{path}\" }}\n"
    );
    fs::write(dir.join("puy.toml"), text).unwrap();
}

/// Makes the package `ext/sensor.puyext` of `dir` with a library for each of `targets`.
fn pack(dir: &Path, version: &str, targets: &[&str]) {
    fs::create_dir_all(dir.join("ext")).unwrap();
    let folder = format!("sensor-{version}.puyext");
    write_package(&dir.join(&folder), version, UNIT, targets);
    let args = ["extensions", "pack", &folder, "-o", "ext/sensor.puyext"];
    puy_in(dir, &args, 0);
}

/// The standard error of `puy` with `args`, which must end with `code`.
fn error_of(dir: &Path, args: &[&str], code: i32) -> String {
    String::from_utf8(puy_in(dir, args, code).stderr).expect("UTF-8")
}

/// Asserts that `text` has each of `parts`.
#[track_caller]
fn assert_has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "no `{part}` in:\n{text}");
    }
}

// The declarations in a package are what a program is checked with, and the package is recorded in
// the lock file. No library is loaded: these are none.
#[test]
fn check_reads_the_declarations_of_a_package() {
    let dir = directory("check");
    write_project(&dir, "ext/sensor.puyext");
    pack(&dir, "1.2.0", &[other_library()]);
    puy_in(&dir, &["check", "bin/app.pas"], 0);
    let lock = fs::read_to_string(dir.join("puy.lock")).unwrap();
    assert_has(
        &lock,
        &[
            "[[extension]]\nname = \"sensor\"\nversion = \"1.2.0\"\nsource = \"path+ext/sensor.puyext\"\nsha256 = \"",
        ],
    );
    puy_in(&dir, &["check", "--locked", "bin/app.pas"], 0);

    let listed = puy_in(&dir, &["extensions"], 0).stdout;
    let listed = String::from_utf8(listed).expect("UTF-8");
    let row: Vec<&str> = listed.lines().nth(1).unwrap().split("  ").collect();
    assert_eq!(
        row.iter()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .collect::<Vec<_>>(),
        [
            "Acme.Sensor",
            "sensor 1.2.0 (prebuilt `ext/sensor.puyext`)",
            "usb"
        ]
    );

    fs::write(dir.join("bin/app.pas"), PROGRAM.replace("S.Read", "S.Rad")).unwrap();
    let text = error_of(&dir, &["check", "bin/app.pas"], 1);
    assert_has(&text, &["error[E0700]: `TSensor` has no member `Rad`"]);
}

// Another file at the same path is refused until `puy lock` records it; another path in `puy.toml`
// is recorded by itself, but not with `--locked`.
#[test]
fn package_other_than_the_recorded_one_is_refused() {
    let dir = directory("recorded");
    write_project(&dir, "ext/sensor.puyext");
    pack(&dir, "1.2.0", &[other_library()]);
    puy_in(&dir, &["sync"], 0);
    let recorded = fs::read_to_string(dir.join("puy.lock")).unwrap();

    pack(&dir, "1.3.0", &[other_library()]);
    let refused = [
        "error[E2517]: the extension `ext/sensor.puyext` is not the one recorded in `puy.lock`",
        "  --> puy.toml:6:1",
        "run `puy lock` to record it if you changed it",
    ];
    for args in [
        &["check", "bin/app.pas"][..],
        &["sync"],
        &["lock", "--locked"],
    ] {
        assert_has(&error_of(&dir, args, 1), &refused);
    }
    assert_eq!(fs::read_to_string(dir.join("puy.lock")).unwrap(), recorded);
    puy_in(&dir, &["lock"], 0);
    puy_in(&dir, &["check", "bin/app.pas"], 0);

    fs::rename(dir.join("ext/sensor.puyext"), dir.join("ext/new.puyext")).unwrap();
    write_manifest(&dir, "ext/new.puyext");
    let text = error_of(&dir, &["check", "--locked", "bin/app.pas"], 1);
    assert_has(&text, &["`puy.lock` needs to be updated"]);
    puy_in(&dir, &["check", "bin/app.pas"], 0);
    let lock = fs::read_to_string(dir.join("puy.lock")).unwrap();
    assert_has(&lock, &["source = \"path+ext/new.puyext\""]);
}

// An unpacked folder is for the author of the extension: it is read as it is, and not recorded.
// Declarations other than those the libraries were built with are refused.
#[test]
fn folder_with_other_declarations_is_refused() {
    let dir = directory("folder");
    write_project(&dir, "sensor");
    write_package(&dir.join("sensor"), "1.2.0", UNIT, &[other_library()]);
    puy_in(&dir, &["check", "bin/app.pas"], 0);
    assert!(!dir.join("puy.lock").exists());

    let changed = UNIT.replace("Port: Integer", "Port: Int64");
    fs::write(dir.join("sensor/units/Acme.Sensor.pas"), changed).unwrap();
    assert_has(
        &error_of(&dir, &["check", "bin/app.pas"], 1),
        &[
            "error[E2517]: invalid extension `sensor`: the declarations in \
           `units/Acme.Sensor.pas` are not those the libraries were built with",
        ],
    );
}

// A folder is refused for what an archive would be: a file in `units/` that is of no unit.
#[test]
fn folder_with_another_unit_is_refused() {
    let dir = directory("extra-unit");
    write_project(&dir, "sensor");
    write_package(&dir.join("sensor"), "1.2.0", UNIT, &[other_library()]);
    fs::write(dir.join("sensor/units/Extra.pas"), "unit Extra;").unwrap();
    assert_has(
        &error_of(&dir, &["check", "bin/app.pas"], 1),
        &["invalid extension `sensor`: `units/Extra.pas` is not of a unit in `extension.toml`"],
    );
}

// The declarations of a package cannot show the user's files through the diagnostics of an
// include file.
#[test]
fn declarations_include_no_file() {
    let dir = directory("include");
    write_project(&dir, "sensor");
    fs::write(dir.join("secret.txt"), "a secret").unwrap();
    let unit = UNIT.replace(
        "interface\n",
        "interface\n{$I ../secret.txt}\n{$I secret.txt}\n",
    );
    write_package(&dir.join("sensor"), "1.2.0", &unit, &[other_library()]);
    let text = error_of(&dir, &["check", "bin/app.pas"], 1);
    assert_has(&text, &["error[E0209]: include file `"]);
    assert!(!text.contains("a secret"), "{text}");
}

// A program that uses the extension does not run or build: without a library for the target that
// is why, and with one no runtime loads it yet. One that does not use it runs.
#[test]
fn program_with_the_extension_does_not_run() {
    ensure_runtime();
    let dir = directory("run");
    write_project(&dir, "ext/sensor.puyext");
    fs::write(
        dir.join("bin/other.pas"),
        "program Other;\nbegin\n  WriteLn('ok');\nend.\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("tests")).unwrap();
    fs::write(
        dir.join("tests/Sensor_test.pas"),
        "unit Sensor_test;\ninterface\nimplementation\nuses Acme.Sensor;\n\
         [Test]\nprocedure Scaled;\nbegin\n  Scale(1);\nend;\nend.\n",
    )
    .unwrap();
    let other = other_library();
    let missing = format!(
        "error[E2515]: the extension `sensor` has no library for `{}`\n  = note: it has libraries for `{other}`",
        host()
    );
    let not_yet =
        "error[E2517]: a program that uses the prebuilt extension `sensor` cannot run yet";
    let library = host_library();
    for (version, targets, expected) in [
        ("1.0.0", vec![other], missing.as_str()),
        ("1.1.0", vec![other, &library], not_yet),
    ] {
        pack(&dir, version, &targets);
        puy_in(&dir, &["lock"], 0);
        // Twice: the second run takes the compiled program from the cache
        for args in [
            &["run", "bin/app.pas"][..],
            &["run", "bin/app.pas"],
            &["test"],
            &["build", "app"],
        ] {
            assert_has(&error_of(&dir, args, 1), &[expected]);
        }
        assert!(!dir.join("dist").exists(), "{version}");
        let out = puy_in(&dir, &["run", "bin/other.pas"], 0).stdout;
        assert_eq!(out, b"ok\n", "{version}");
    }
    puy_in(&dir, &["build", "app", "--emit", "bytecode"], 0);
    assert!(dir.join("dist/app.puyc").is_file());
}

// Packages made for different targets are joined into one, the same for every order; what is not
// the same extension on both is refused.
#[test]
fn packages_of_targets_are_joined() {
    let dir = directory("join");
    let write = |name: &str, version: &str, unit: &str, target: &str| {
        write_package(&dir.join(name), version, unit, &[target]);
    };
    write("mac.puyext", "1.2.0", UNIT, "macos-arm64");
    write("win.puyext", "1.2.0", UNIT, "windows-x64");
    write("win-new.puyext", "1.3.0", UNIT, "windows-x64");
    let changed = UNIT.replace("Port: Integer", "Port: Int64");
    write("win-other.puyext", "1.2.0", &changed, "windows-x64");
    let pack = |inputs: &[&str], code: i32| {
        let args = [&["extensions", "pack"], inputs].concat();
        error_of(&dir, &args, code)
    };
    // The name of the file comes from the extension
    let text = pack(&["win.puyext", "mac.puyext"], 0);
    assert_eq!(
        text,
        "packed `sensor-1.2.0.puyext`: sensor 1.2.0 for macos-arm64, windows-x64\n"
    );
    pack(&["mac.puyext", "win.puyext", "-o", "again.puyext"], 0);
    assert_eq!(
        fs::read(dir.join("sensor-1.2.0.puyext")).unwrap(),
        fs::read(dir.join("again.puyext")).unwrap()
    );
    // The order a library registers its functions in is no difference
    let file = dir.join("win.puyext/extension.toml");
    let text = fs::read_to_string(&file).unwrap();
    let (from, to) = (
        "\"TSensor.Create\", \"TSensor.Read\", \"Scale\"",
        "\"Scale\", \"TSensor.Read\", \"TSensor.Create\"",
    );
    assert!(text.contains(from));
    fs::write(&file, text.replace(from, to)).unwrap();
    // Nor is a file the description does not name
    fs::write(dir.join("mac.puyext/README"), "read me").unwrap();
    pack(&["mac.puyext", "win.puyext", "-o", "order.puyext"], 0);
    assert_eq!(
        fs::read(dir.join("order.puyext")).unwrap(),
        fs::read(dir.join("again.puyext")).unwrap()
    );
    for (inputs, expected) in [
        (
            &["mac.puyext", "win-new.puyext"][..],
            "error[E2517]: `mac.puyext` is sensor 1.2.0 and `win-new.puyext` is sensor 1.3.0",
        ),
        (
            &["mac.puyext", "win-other.puyext"],
            "error[E2517]: `mac.puyext` and `win-other.puyext` have different declarations of the \
             unit `Acme.Sensor`",
        ),
        (
            &["again.puyext", "win.puyext"],
            "error[E2517]: `again.puyext` and `win.puyext` both have a library for `windows-x64`",
        ),
        (
            &["mac.puyext", "--version", "2.0.0"],
            "error[E2517]: the version of `mac.puyext` is `1.2.0`, not `2.0.0`",
        ),
    ] {
        assert_has(&pack(inputs, 1), &[expected]);
    }
}

// The declarations of a package are compared with what the libraries register, both ways: an
// extension in C has them written by hand.
#[test]
fn declarations_and_registrations_must_agree() {
    let dir = directory("agree");
    for (from, to, expected) in [
        (
            ", \"Scale\"]",
            "]",
            "error[E2517]: the declarations have the function `Acme.Sensor.Scale`, which the \
             library does not register",
        ),
        (
            "\"Scale\"]",
            "\"Scale\", \"Shift\"]",
            "error[E2517]: the library registers the function `Acme.Sensor.Shift`, which the \
             declarations do not have",
        ),
        (
            "classes = [\"TSensor\"]",
            "classes = []",
            "error[E2517]: the declarations have the class `Acme.Sensor.TSensor`, which the \
             library does not register",
        ),
    ] {
        let folder = dir.join("sensor.puyext");
        write_package(&folder, "1.2.0", UNIT, &["macos-arm64"]);
        let file = folder.join("extension.toml");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains(from), "{from}");
        fs::write(&file, text.replacen(from, to, 1)).unwrap();
        let args = ["extensions", "pack", "sensor.puyext", "-o", "out.puyext"];
        assert_has(&error_of(&dir, &args, 1), &[expected]);
        assert!(!dir.join("out.puyext").exists());
    }
}

// What cannot be loaded cannot be packed, and says why.
#[test]
fn file_that_is_no_library_is_not_packed() {
    let dir = directory("no-library");
    fs::write(dir.join("sensor.so"), "not a library").unwrap();
    let args = [
        "extensions",
        "pack",
        "sensor.so",
        "--name",
        "sensor",
        "--version",
        "1.0.0",
    ];
    let why = if cfg!(all(target_os = "linux", target_env = "gnu")) {
        "not a shared library of this system: "
    } else {
        "prebuilt extensions cannot be loaded on this system yet"
    };
    let expected = format!("error[E2517]: cannot load the extension `sensor.so`: {why}");
    assert_has(&error_of(&dir, &args, 1), &[&expected]);
}

// A library written in C is packed with the declarations next to it, and a program is checked with
// them. Declarations it was not built with are refused, with both fingerprints.
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#[test]
fn library_in_c_is_packed_with_its_declarations() {
    let dir = directory("c");
    let abi = Path::new(env!("CARGO_MANIFEST_DIR")).join("../puy-ext-abi");
    let target = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
    // It also writes when it is loaded, which C keeps in a buffer until the process ends
    fs::write(
        dir.join("demo.c"),
        "#include <stdio.h>\n#include \"example.c\"\n\
         __attribute__((constructor)) static void loaded(void) { printf(\"loaded\\n\"); }\n",
    )
    .unwrap();
    let built = cc::Build::new()
        .target(&target)
        .host(&target)
        .opt_level(1)
        .cargo_metadata(false)
        .try_get_compiler()
        .unwrap_or_else(|e| panic!("no C compiler: {e}"))
        .to_command()
        .args(["-shared", "-fPIC", "-I"])
        .arg(abi.join("include"))
        .arg("-I")
        .arg(abi.join("tests/c"))
        .arg("-o")
        .arg(dir.join("libdemo.so"))
        .arg(dir.join("demo.c"))
        .status()
        .expect("the C compiler runs");
    assert!(built.success());
    fs::create_dir_all(dir.join("units")).unwrap();
    let declarations = fs::read_to_string(abi.join("tests/c/example.pas")).unwrap();
    let unit = dir.join("units/Demo.Abi.pas");
    fs::write(&unit, &declarations).unwrap();
    let args = [
        "extensions",
        "pack",
        "libdemo.so",
        "--name",
        "demo",
        "--version",
        "1.0.0",
    ];
    assert_has(
        &error_of(&dir, &args, 1),
        &[
            "error[E2517]: `libdemo.so` does not carry the declarations of the unit `Demo.Abi`",
            "give the folder with `Demo.Abi.pas` with `--units <dir>`",
        ],
    );
    let args = [&args[..], &["--units", "units"]].concat();
    let text = error_of(&dir, &args, 0);
    let expected = format!(
        "packed `demo-1.0.0.puyext`: demo 1.0.0 for {}\n",
        host_library()
    );
    assert_eq!(text, expected);
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nedition = \"2027\"\n\n\
         [extensions]\ndemo = { prebuilt = \"demo-1.0.0.puyext\" }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app.pas"),
        "program App;\nuses Demo.Abi;\nbegin\n  WriteLn(TCounter.Create(1).Next);\nend.\n",
    )
    .unwrap();
    puy_in(&dir, &["check", "app.pas"], 0);

    fs::write(&unit, declarations.replace("Int64", "Integer")).unwrap();
    assert_has(
        &error_of(&dir, &args, 1),
        &[
            "error[E2517]: the declarations `units/Demo.Abi.pas` are not those `libdemo.so` was \
             built with",
            "the fingerprint in the library is 0x5b7d1694a3a925cd, and that of the file is 0x",
        ],
    );
}
