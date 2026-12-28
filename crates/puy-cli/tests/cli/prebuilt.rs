//! Prebuilt extensions (`docs/spec/build.md` 6.9, 6.10): the packages `puy extensions pack` makes
//! and `[extensions]` names with `prebuilt`. The packages of the tests are written here as
//! unpacked folders, with files that are no libraries, but for the tests that run a program with a
//! library written in C.

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
use super::{Outcome, notices_note, run_with_env};
use super::{
    ensure_runtime, linked_runtime_archive, puy_in, run_with_mirror, runtime_archive_name,
    write_mirror,
};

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

/// The files of the declarations cached for the packages of `dir`.
fn cached(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir.join("puy-home/cache/prebuilt")).unwrap();
    let mut files: Vec<PathBuf> = entries.map(|e| e.unwrap().path()).collect();
    files.sort();
    files
}

/// The version of `sensor` that `puy extensions` lists in `dir`.
fn listed_version(dir: &Path) -> String {
    let out = String::from_utf8(puy_in(dir, &["extensions"], 0).stdout).expect("UTF-8");
    let (_, rest) = out.split_once(" sensor ").expect("the extension is listed");
    rest.split(' ').next().unwrap().to_string()
}

// The second reading of a package takes the declarations from the cache and does not unpack the
// package: seen by an entry that says something else. The entry holds no library, and is one of
// the entries `puy cache` counts and removes.
#[test]
fn declarations_are_taken_from_the_cache() {
    let dir = directory("cached");
    write_project(&dir, "ext/sensor.puyext");
    pack(&dir, "1.3.0", &[other_library()]);
    let other = fs::read(dir.join("ext/sensor.puyext")).unwrap();
    pack(&dir, "1.2.0", &[other_library()]);
    puy_in(&dir, &["check", "bin/app.pas"], 0);
    let lock = fs::read_to_string(dir.join("puy.lock")).unwrap();
    let files = cached(&dir);
    let [entry] = &files[..] else {
        panic!("{files:?}");
    };
    let name = entry.file_name().unwrap().to_string_lossy().into_owned();
    let sha256 = name.strip_suffix(".tar.gz").expect("an archive");
    assert_has(&lock, &[&format!("sha256 = \"{sha256}\"")]);
    // As a package, the entry is one without its library
    fs::copy(entry, dir.join("entry.puyext")).unwrap();
    assert_has(
        &error_of(&dir, &["extensions", "pack", "entry.puyext"], 1),
        &[&format!("it has no `lib/{}/sensor`", other_library())],
    );

    assert_eq!(listed_version(&dir), "1.2.0");
    fs::write(entry, other).unwrap();
    assert_eq!(listed_version(&dir), "1.3.0");

    let info = String::from_utf8(puy_in(&dir, &["cache", "info"], 0).stdout).expect("UTF-8");
    assert_has(&info, &["  extensions     1 item"]);
    puy_in(&dir, &["cache", "clean"], 0);
    assert_eq!(cached(&dir), [] as [PathBuf; 0]);
    assert_eq!(listed_version(&dir), "1.2.0");
}

// Another package at the same path is not taken for the one in the cache, though its modification
// time is the same: the declarations are those of the file as it is.
#[test]
fn changed_package_is_read_anew() {
    let dir = directory("cached-changed");
    write_project(&dir, "ext/sensor.puyext");
    pack(&dir, "1.2.0", &[other_library()]);
    let file = dir.join("ext/sensor.puyext");
    let time = fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(listed_version(&dir), "1.2.0");
    pack(&dir, "1.3.0", &[other_library()]);
    let opened = fs::OpenOptions::new().write(true).open(&file).unwrap();
    opened.set_modified(time).unwrap();
    drop(opened);
    assert_eq!(listed_version(&dir), "1.3.0");
    assert_eq!(cached(&dir).len(), 2);
}

// A damaged entry is not used: the package is read whole, and the entry is written again.
#[test]
fn damaged_cache_is_replaced() {
    let dir = directory("cached-damaged");
    write_project(&dir, "ext/sensor.puyext");
    pack(&dir, "1.2.0", &[other_library()]);
    puy_in(&dir, &["check", "bin/app.pas"], 0);
    let entry = cached(&dir).remove(0);
    let good = fs::read(&entry).unwrap();
    let mut flipped = good.clone();
    flipped[good.len() / 2] ^= 0x10;
    for (what, bytes) in [
        ("empty", &[][..]),
        ("cut", &good[..good.len() / 2]),
        ("flipped", &flipped),
    ] {
        fs::write(&entry, bytes).unwrap();
        puy_in(&dir, &["check", "bin/app.pas"], 0);
        assert!(fs::read(&entry).unwrap() == good, "{what}");
    }
}

// A cache that cannot be written changes nothing but the time: here a file is where its directory
// would be.
#[test]
fn cache_that_cannot_be_written_is_no_error() {
    let dir = directory("cached-unwritable");
    write_project(&dir, "ext/sensor.puyext");
    pack(&dir, "1.2.0", &[other_library()]);
    fs::create_dir_all(dir.join("puy-home/cache")).unwrap();
    fs::write(dir.join("puy-home/cache/prebuilt"), "").unwrap();
    for _ in 0..2 {
        let out = puy_in(&dir, &["check", "bin/app.pas"], 0);
        assert_eq!(String::from_utf8(out.stderr).expect("UTF-8"), "");
    }
    assert_eq!(listed_version(&dir), "1.2.0");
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

// Without a library for the target, a program that uses the extension does not run or build, and
// says which targets have one. One that does not use it runs.
#[test]
fn program_without_a_library_for_the_target() {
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
    pack(&dir, "1.0.0", &[other]);
    puy_in(&dir, &["lock"], 0);
    // Twice: the second run takes the compiled program from the cache
    for args in [
        &["run", "bin/app.pas"][..],
        &["run", "bin/app.pas"],
        &["test"],
        &["build", "app"],
    ] {
        assert_has(&error_of(&dir, args, 1), &[&missing]);
    }
    assert!(!dir.join("dist").exists());
    let out = puy_in(&dir, &["run", "bin/other.pas"], 0).stdout;
    assert_eq!(out, b"ok\n");
    puy_in(&dir, &["build", "app", "--emit", "bytecode"], 0);
    assert!(dir.join("dist/app.puyc").is_file());
}

// The libc of the runtime of Linux: two extensions that have none in common are refused with what
// each has, and so is one without a library for the libc asked for, with who asked. Nothing is
// compiled for a computer, so the target need not be this one's.
#[test]
fn extensions_and_the_libc_of_linux() {
    let dir = directory("libc");
    let two = |first: &str, second: &str, executable: &str| {
        write_project(&dir, "sensor");
        write_package(&dir.join("sensor"), "1.0.0", UNIT, &[first]);
        let unit =
            "unit Acme.Motor;\ninterface\nfunction Turn: Integer; native;\nimplementation\nend.\n";
        write_package(&dir.join("motor"), "1.0.0", UNIT, &[second]);
        let file = dir.join("motor/extension.toml");
        let text = fs::read_to_string(&file).unwrap();
        let (sensor, motor) = (
            puy_core::ext::fingerprint(UNIT),
            puy_core::ext::fingerprint(unit),
        );
        let text = text
            .replace("name = \"sensor\"", "name = \"motor\"")
            .replace("Acme.Sensor", "Acme.Motor")
            .replace(&format!("{sensor:016x}"), &format!("{motor:016x}"))
            .replace(
                "\"TSensor.Create\", \"TSensor.Read\", \"Scale\"",
                "\"Turn\"",
            )
            .replace("classes = [\"TSensor\"]", "classes = []");
        fs::write(file, text).unwrap();
        fs::remove_file(dir.join("motor/units/Acme.Sensor.pas")).unwrap();
        fs::write(dir.join("motor/units/Acme.Motor.pas"), unit).unwrap();
        fs::write(
            dir.join("puy.toml"),
            format!(
                "[package]\nname = \"app\"\nedition = \"2027\"\n\n[extensions]\n\
                 sensor = {{ prebuilt = \"sensor\" }}\nmotor = {{ prebuilt = \"motor\" }}\n\
                 {executable}"
            ),
        )
        .unwrap();
        fs::write(
            dir.join("bin/app.pas"),
            "program App;\nuses Acme.Sensor, Acme.Motor;\nbegin\n  WriteLn(Scale(Turn));\nend.\n",
        )
        .unwrap();
    };
    two("linux-arm64-musl", "linux-arm64-gnu", "");
    let text = error_of(&dir, &["build", "app", "--target", "linux-arm64"], 1);
    assert_has(
        &text,
        &[
            "error[E2515]: no runtime of `linux-arm64` loads every prebuilt extension of the \
             program: some have a library for musl only, and some for glibc only\n",
            "  = note: `sensor` has libraries for `linux-arm64-musl`\n",
            "  = note: `motor` has libraries for `linux-arm64-gnu`\n",
        ],
    );
    let text = error_of(&dir, &["build", "app", "--target", "linux-arm64-gnu"], 1);
    assert_has(
        &text,
        &[
            "error[E2515]: the extension `sensor` has no library for `linux-arm64-gnu`\n",
            "  = note: `--target linux-arm64-gnu` asks for `gnu`\n",
        ],
    );
    two(
        "linux-arm64-gnu",
        "linux-arm64-gnu",
        "\n[executable]\nlinux-libc = \"gnu\"\n\n[executable.app]\nlinux-libc = \"musl\"\n",
    );
    let text = error_of(&dir, &["build", "app", "--target", "linux-arm64"], 1);
    assert_has(
        &text,
        &[
            "error[E2515]: the extension `sensor` has no library for `linux-arm64-musl`\n",
            "  = note: `linux-libc` (puy.toml [executable.app]) asks for `musl`\n",
        ],
    );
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
    let expected = "error[E2517]: cannot load the extension `sensor.so`: not a shared library of \
                    this system: ";
    assert_has(&error_of(&dir, &args, 1), &[expected]);
}

// From any computer, `puy build` makes the executables of Linux from the runtime for the libraries
// of the extension: with glibc the runtime with the library attached, with musl the stub with the
// runtime, its loader and the library. An archive of the other libc is refused.
#[test]
fn executables_of_linux_are_built_from_any_computer() {
    let dir = directory("cross");
    write_project(&dir, "sensor");
    // Not this computer, which would take the runtime next to `puy`
    let (cpu, described) = if host() == "linux-arm64" {
        ("linux-x64", "native-linux-x86_64")
    } else {
        ("linux-arm64", "native-linux-aarch64")
    };
    let (gnu, musl) = (format!("{cpu}-gnu"), format!("{cpu}-musl"));
    write_package(&dir.join("sensor"), "1.0.0", UNIT, &[&gnu, &musl]);
    let mirror = |archives: [(&str, &str); 2]| {
        let archives = archives.map(|(target, libc)| {
            let archive = linked_runtime_archive(target, described, libc);
            (runtime_archive_name(target), archive)
        });
        write_mirror(&dir.join("mirror"), &archives);
    };
    let build = |target: &str| {
        let r = run_with_mirror(&dir, &["build", "app", "--target", target]);
        (r.code, String::from_utf8(r.stderr).expect("UTF-8"))
    };
    mirror([(&gnu, "musl"), (&musl, "musl")]);
    let (code, text) = build(&gnu);
    assert_eq!(code, 1, "{text}");
    assert_has(
        &text,
        &["`describe.json` does not describe the runtime of puy "],
    );
    mirror([(&gnu, "gnu"), (&musl, "musl")]);
    for (target, outer, inner, linked) in [
        // Musl first: it runs everywhere
        (
            cpu,
            "the stub",
            &["the runtime", "the loader"][..],
            "musl, with its loader",
        ),
        (gnu.as_str(), "the runtime", &[], "glibc"),
    ] {
        let (code, text) = build(target);
        assert_eq!(code, 0, "{text}");
        let report = format!("\n  linux runtime: {linked} (prebuilt extensions: sensor)\n");
        // The notices are of the runtime chosen (`docs/spec/build.md` 2.7)
        let chosen = if inner.is_empty() { &gnu } else { &musl };
        let note = notices_note(&format!(" --target {chosen}"));
        assert_has(&text, &[&report, &note]);
        let args = ["licenses", "--include-toolchain", "--target", chosen];
        let r = run_with_mirror(&dir, &args);
        assert_eq!(
            String::from_utf8_lossy(&r.stderr),
            "note: the notices of the extensions are not included; add them yourself: `sensor`\n"
        );
        let row = format!("puy ({chosen})  {}  MIT  ", puy_core::VERSION);
        assert_has(&String::from_utf8_lossy(&r.stdout), &[&row]);
        let made = fs::read(dir.join(format!("dist/{target}/app"))).unwrap();
        assert!(made.starts_with(outer.as_bytes()), "{target}");
        let made = String::from_utf8_lossy(&made).into_owned();
        let libc = if inner.is_empty() { "gnu" } else { "musl" };
        let library = format!("the library for {cpu}-{libc}, 1.0.0");
        assert_has(&made, inner);
        assert_has(&made, &["sensor", &library]);
    }

    // Next to the executable, the programs of a folder share the libraries: not those of two libcs
    let manifest = fs::read_to_string(dir.join("puy.toml")).unwrap();
    fs::write(dir.join("bin/tool.pas"), PROGRAM).unwrap();
    let with = |tool: &str| {
        let text = format!(
            "{manifest}\n[executable]\nseparate-extensions = true\nlinux-libc = \"musl\"\n\n\
             [executable.tool]\nlinux-libc = \"{tool}\"\n"
        );
        fs::write(dir.join("puy.toml"), text).unwrap();
        fs::remove_dir_all(dir.join("dist")).unwrap();
        let r = run_with_mirror(&dir, &["build", "--target", cpu]);
        (r.code, String::from_utf8(r.stderr).expect("UTF-8"))
    };
    let (code, text) = with("musl");
    let path = format!("dist/{cpu}/extensions/sensor.so");
    assert_eq!(code, 0, "{text}");
    let line = format!("\n  prebuilt extensions in `{path}`\n");
    assert_eq!(text.matches(&line).count(), 2, "{text}");
    assert_eq!(
        fs::read_to_string(dir.join(&path)).unwrap(),
        format!("the library for {cpu}-musl, 1.0.0")
    );
    let made = fs::read(dir.join(format!("dist/{cpu}/app"))).unwrap();
    assert!(!String::from_utf8_lossy(&made).contains("the library for"));
    let (code, text) = with("gnu");
    assert_eq!(code, 1, "{text}");
    let refused = format!("different libraries would be written to `{path}`");
    assert_has(&text, &[&refused, "`tool` needs another one"]);
    assert!(!dir.join(&path).exists());
}

/// The library [`build_library_in_c`] makes.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
const LIBRARY: &str = if cfg!(windows) {
    "demo.dll"
} else if cfg!(target_os = "macos") {
    "libdemo.dylib"
} else {
    "libdemo.so"
};

/// Builds `demo.c` in `dir`, the example extension in C followed by `more`, as [`LIBRARY`] with
/// the compiler `compiler` (the one of this target without one).
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
fn build_library_in_c(dir: &Path, compiler: Option<&str>, more: &str) {
    let abi = Path::new(env!("CARGO_MANIFEST_DIR")).join("../puy-ext-abi");
    let target = env!("PUY_BUILD_TARGET");
    fs::write(
        dir.join("demo.c"),
        format!("#include \"example.c\"\n{more}"),
    )
    .unwrap();
    let (mut command, msvc) = match compiler {
        Some(compiler) => (std::process::Command::new(compiler), false),
        None => {
            let tool = cc::Build::new()
                .target(target)
                .host(target)
                .opt_level(1)
                .cargo_metadata(false)
                .try_get_compiler()
                .unwrap_or_else(|e| panic!("no C compiler: {e}"));
            (tool.to_command(), tool.is_like_msvc())
        }
    };
    command.arg("-I").arg(abi.join("include"));
    command.arg("-I").arg(abi.join("tests/c")).arg("demo.c");
    if msvc {
        command.arg("-LD").arg(format!("-Fe:{LIBRARY}"));
    } else {
        command.args(["-shared", "-fPIC", "-o", LIBRARY]);
    }
    let built = command
        .current_dir(dir)
        .output()
        .expect("the C compiler runs");
    assert!(
        built.status.success(),
        "{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    fs::create_dir_all(dir.join("units")).unwrap();
    // Git may have changed the ends of the lines (Windows), and the fingerprint is of the bytes
    let unit = fs::read_to_string(abi.join("tests/c/example.pas")).unwrap();
    let unit = unit.replace("\r\n", "\n");
    fs::write(dir.join("units/Demo.Abi.pas"), unit).unwrap();
}

/// Runs `puy` in `dir`, which must end with `code`, with the archives of the toolchains in `mirror`.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
#[track_caller]
fn puy_with(mirror: &str, dir: &Path, args: &[&str], stdin: &str, code: i32) -> Outcome {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let env = vec![("PUY_TOOLCHAIN_MIRROR".to_string(), mirror.to_string())];
    let out = run_with_env(dir, &args, stdin.as_bytes(), env);
    let error = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.code, code, "puy {}\n{error}", args.join(" "));
    out
}

/// Packs [`LIBRARY`] of `dir` as `demo.puyext`, in a project with `program` and a test of it.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
fn write_project_in_c(mirror: &str, dir: &Path, program: &str) {
    let args = [
        "extensions",
        "pack",
        LIBRARY,
        "--name",
        "demo",
        "--version",
        "1.0.0",
        "--units",
        "units",
        "-o",
        "demo.puyext",
    ];
    puy_with(mirror, dir, &args, "", 0);
    for folder in ["bin", "tests"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    fs::write(
        dir.join("puy.toml"),
        "[package]\nname = \"app\"\nedition = \"2027\"\n\n\
         [extensions]\ndemo = { prebuilt = \"demo.puyext\" }\n",
    )
    .unwrap();
    fs::write(dir.join("bin/app.pas"), program).unwrap();
    fs::write(
        dir.join("tests/Demo_test.pas"),
        "unit Demo_test;\ninterface\nimplementation\nuses Demo.Abi;\n\
         [Test]\nprocedure Counts;\nbegin\n  var C := TCounter.Create(3);\n  C.Next;\n  \
         Assert(C.Next = 4);\nend;\n\
         [Test]\nprocedure Fails;\nbegin\n  var C := TCounter.Create(3);\n  \
         Assert(C.Next = 5);\nend;\nend.\n",
    )
    .unwrap();
}

/// Counts with the extension and starts itself again with an argument.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
const COUNTS_IN_C: &str = "program App;
uses Demo.Abi, Puy.OS, Puy.Process;
begin
  var C := TCounter.Create(41);
  C.Next;
  WriteLn(C.Next, ' ', ParamStr(1), ' ', GetExecutablePath);
  if ParamStr(1) <> 'again' then
    Write(TCommand.CreateSelf.Arg('again').Output.StdoutText);
end.
";

/// Runs the executable `path` of [`COUNTS_IN_C`] in the folder `cwd`, with the cache of the files
/// it unpacks in `home`: what it wrote, and what to the standard error.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
fn run_counts(path: &Path, cwd: &Path, home: &Path) -> (String, String) {
    let folder = ["LOCALAPPDATA", "HOME", "XDG_CACHE_HOME"].map(|name| (name, home));
    let out = std::process::Command::new(path)
        .arg("a")
        .current_dir(cwd)
        .envs(folder)
        .output()
        .unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    (text(&out.stdout), text(&out.stderr))
}

/// Checks that the executable `path` runs, as [`run_counts`] does.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
#[track_caller]
fn assert_counts(path: &Path, cwd: &Path, home: &Path) {
    let (out, error) = run_counts(path, cwd, home);
    let shown = path.display();
    assert_eq!(out, format!("42 a {shown}\n42 again {shown}\n"), "{error}");
}

/// The files unpacked into the cache in `home` (`docs/spec/build.md` 7.4) with the ending of a
/// library.
#[cfg(any(windows, target_os = "macos"))]
fn unpacked_libraries(home: &Path) -> Vec<PathBuf> {
    let folder = if cfg!(windows) {
        "puy/unpacked"
    } else {
        "Library/Caches/puy/unpacked"
    };
    let suffix = &std::env::consts::DLL_SUFFIX[1..];
    fs::read_dir(home.join(folder))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == suffix))
        .collect()
}

// On Windows and macOS this `puy` loads the library for `run`, `test` and the options of them, and
// the executable that holds it, compressed or not, unpacks it once into the cache: under the name
// of its SHA-256, again when it has changed, and with the files unused for 90 days removed. The
// signature of macOS covers the library.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn program_runs_with_the_library_of_windows_and_macos() {
    ensure_runtime();
    let dir = directory("native");
    build_library_in_c(&dir, None, "");
    write_project_in_c("no-mirror", &dir, COUNTS_IN_C);
    // Twice: the second run takes the compiled program from the cache
    for _ in 0..2 {
        let out = puy_in(&dir, &["run", "bin/app.pas", "a"], 0).stdout;
        let out = String::from_utf8(out).unwrap().replace("\r\n", "\n");
        let puy = Path::new(env!("CARGO_BIN_EXE_puy")).display();
        assert_eq!(out, format!("42 a {puy}\n42 again {puy}\n"));
    }
    let out = puy_in(&dir, &["test", "--coverage"], 1).stdout;
    assert_has(
        &String::from_utf8_lossy(&out),
        &["ok    Demo_test.Counts", "FAIL  Demo_test.Fails"],
    );
    let library = fs::read(dir.join(LIBRARY)).unwrap();
    let folder = dir.join("dist").join(host());
    let exe = folder.join(format!("app{}", std::env::consts::EXE_SUFFIX));
    for args in [&["build", "app"][..], &["build", "app", "--compress"]] {
        let home = dir.join(format!("home{}", args.len()));
        let text = error_of(&dir, args, 0);
        assert_has(&text, &["\n  prebuilt extensions: demo\n"]);
        assert!(!exe.with_file_name("extensions").exists());
        #[cfg(target_os = "macos")]
        assert_signed(&exe);
        for _ in 0..2 {
            assert_counts(&exe, &dir, &home);
        }
        let [cached] = &unpacked_libraries(&home)[..] else {
            panic!("{:?}", unpacked_libraries(&home));
        };
        assert_eq!(fs::read(cached).unwrap(), library);
        // Changed with its length kept, and used last two days ago, beside one of 91 days ago
        let mut changed = library.clone();
        let at = changed.len() / 2;
        changed[at] ^= 0xFF;
        fs::write(cached, &changed).unwrap();
        let old = cached.with_file_name("old");
        fs::write(&old, "old").unwrap();
        assert_counts(&exe, &dir, &home);
        assert_eq!(fs::read(cached).unwrap(), library, "unpacked again");
        for (path, days) in [(cached, 2), (&old, 91)] {
            let time = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86400);
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(time).unwrap();
        }
        assert_counts(&exe, &dir, &home);
        assert!(!old.exists());
        assert!(cached.exists());
    }
    #[cfg(windows)]
    for (dpi_aware, home) in [("true", "dpi"), ("false", "no-dpi")] {
        // The manifest of the program is that of the runtime it unpacks
        let args = ["build", "app", "--compress", "--dpi-aware", dpi_aware];
        error_of(&dir, &args, 0);
        let home = dir.join(home);
        assert_counts(&exe, &dir, &home);
        let runtime = fs::read_dir(home.join("puy/unpacked"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "exe"))
            .expect("the runtime is unpacked");
        let runtime = fs::read(runtime).unwrap();
        let declared = runtime.windows(12).any(|w| w == b"PerMonitorV2");
        assert_eq!(declared.to_string(), dpi_aware);
    }
}

/// Checks the signature of `path` with `codesign`.
#[cfg(target_os = "macos")]
#[track_caller]
fn assert_signed(path: &Path) {
    let out = std::process::Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(path)
        .output()
        .expect("run codesign");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{error}");
}

// With `separate-extensions`, the library is in the folder `extensions` next to the executable and
// is loaded from there, wherever the executable is started from and whatever its name is. Without
// it, the program does not start.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
#[test]
fn library_next_to_the_executable() {
    ensure_runtime();
    let dir = directory("separate");
    build_library_in_c(&dir, None, "");
    write_project_in_c("no-mirror", &dir, COUNTS_IN_C);
    let manifest = fs::read_to_string(dir.join("puy.toml")).unwrap();
    let separate = format!("{manifest}\n[executable]\nseparate-extensions = true\n");
    fs::write(dir.join("puy.toml"), separate).unwrap();
    let folder = dir.join("dist").join(host());
    let exe = folder.join(format!("app{}", std::env::consts::EXE_SUFFIX));
    let file = format!("demo{}", std::env::consts::DLL_SUFFIX);
    let library = folder.join("extensions").join(&file);
    let home = dir.join("home");
    for args in [&["build", "app"][..], &["build", "app", "--compress"]] {
        let text = error_of(&dir, args, 0);
        let line = format!(
            "\n  prebuilt extensions in `dist/{}/extensions/{file}`\n",
            host()
        );
        assert_has(&text, &[&line]);
        assert_eq!(
            fs::read(&library).unwrap(),
            fs::read(dir.join(LIBRARY)).unwrap()
        );
        // Elsewhere, under another name
        let moved = dir.join(format!("moved{}", args.len()));
        fs::rename(&folder, &moved).unwrap();
        let app = moved.join(format!("other{}", std::env::consts::EXE_SUFFIX));
        fs::rename(moved.join(exe.file_name().unwrap()), &app).unwrap();
        assert_counts(&app, Path::new(env!("CARGO_MANIFEST_DIR")), &home);
        // The links to the executable are followed
        #[cfg(unix)]
        {
            let link = dir.join(format!("link{}", args.len()));
            std::os::unix::fs::symlink(&app, &link).unwrap();
            let (out, error) = run_counts(&link, &dir, &home);
            assert!(out.starts_with("42 a "), "{out}{error}");
        }
        let gone = moved.join("extensions").join(&file);
        fs::remove_file(&gone).unwrap();
        let (out, error) = run_counts(&app, &dir, &home);
        assert_eq!(out, "");
        // The path has the links of the folders followed too
        let start = "fatal[F0009]: cannot load the extension `";
        let end = format!("{file}`: file not found\n");
        assert!(error.starts_with(start) && error.ends_with(&end), "{error}");
    }
    // The argument wins, and the report of JSON has the path
    let json = |args: &[&str]| {
        let args = [&["build", "app", "--format", "json"], args].concat();
        String::from_utf8(puy_in(&dir, &args, 0).stdout).unwrap()
    };
    let path = format!(
        "\"prebuilt\":[{{\"name\":\"demo\",\"path\":\"dist/{}/extensions/{file}\"}}]",
        host()
    );
    assert_has(&json(&[]), &[&path]);
    fs::remove_dir_all(&folder).unwrap();
    let inside = json(&["--separate-extensions", "false"]);
    assert_has(
        &inside,
        &["\"prebuilt\":[{\"name\":\"demo\",\"path\":null}]"],
    );
    assert!(!library.exists());
    assert_counts(&exe, &dir, &home);
    // A path that ends as a folder is refused, not cut inside a character
    fs::create_dir_all(dir.join("あ")).unwrap();
    let text = error_of(&dir, &["build", "app", "-o", "あ/"], 1);
    assert_has(&text, &["error[E2515]: cannot write `あ/`"]);
    // Nor are the libraries written for an executable that cannot be
    error_of(&dir, &["build", "app", "-o", "あ"], 1);
    assert!(!dir.join("extensions").exists());
    // A program cannot have the name of the folder
    let made = "both/extensions";
    let text = error_of(&dir, &["build", "app", "-o", made], 1);
    let refused = format!(
        "error[E2515]: `{made}` would be both a program and the folder of the prebuilt extensions"
    );
    assert_has(&text, &[&refused]);
    assert!(!dir.join("both").exists());
}

// What is not a library ends the program before it starts, with F0009: from `puy run`, and from an
// executable, which only copies it.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
#[test]
fn file_that_is_no_library_is_f0009() {
    ensure_runtime();
    let dir = directory("not-a-library");
    write_project(&dir, "sensor");
    write_package(&dir.join("sensor"), "1.0.0", UNIT, &[&host_library()]);
    let refused =
        "fatal[F0009]: cannot load the extension `sensor`: not a shared library of this system: ";
    assert_has(&error_of(&dir, &["run", "bin/app.pas"], 101), &[refused]);
    error_of(&dir, &["build", "app"], 0);
    let folder = dir.join("dist").join(host());
    let exe = folder.join(format!("app{}", std::env::consts::EXE_SUFFIX));
    let (out, error) = run_counts(&exe, &dir, &dir.join("home"));
    assert_eq!(out, "");
    assert_has(&error, &[refused]);
    assert_eq!(error.lines().count(), 1, "{error}");
}

/// Counts with the extension, starts itself again with an argument, and lists the descriptors a
/// child process gets.
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
const PROGRAM_IN_C: &str = "program App;
uses Demo.Abi, Puy.OS, Puy.Process;
begin
  var C := TCounter.Create(41);
  C.Next;
  WriteLn(C.Next, ' ', ParamStr(1), ' ', GetExecutablePath);
  if ParamStr(1) <> 'again' then
  begin
    Write(TCommand.CreateSelf.Arg('again').Output.StdoutText);
    Write(TCommand.Create('/bin/ls').Arg('-l').Arg('/proc/self/fd').Output.StdoutText);
  end;
end.
";

/// Checks what [`PROGRAM_IN_C`] wrote as the executable `path`, run with the argument `a`: the
/// child it listed the descriptors of has none that starting the program needed (it may have others,
/// which the one who runs the tests left open).
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#[track_caller]
fn assert_output_in_c(output: Vec<u8>, path: &Path) {
    let text = String::from_utf8(output).expect("UTF-8");
    let path = path.display();
    let rest = text.strip_prefix(&format!("42 a {path}\n42 again {path}\n"));
    let descriptors = rest.unwrap_or_else(|| panic!("{text}"));
    assert_has(descriptors, &[" 0 -> ", " 1 -> ", " 2 -> "]);
    for left in ["memfd:".to_string(), format!("-> {path}")] {
        assert!(!descriptors.contains(&left), "{left}: {descriptors}");
    }
}

/// Runs the executable `path` with the argument `a` and checks what it writes.
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#[track_caller]
fn assert_runs(path: &Path) {
    let out = std::process::Command::new(path).arg("a").output().unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{error}");
    assert_output_in_c(out.stdout, path);
}

// A program with an extension in C runs, is tested and is measured with glibc, and is built into
// one executable that holds the library; nothing of it is left open for the children.
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#[test]
fn program_runs_with_the_library_of_glibc() {
    ensure_runtime();
    let dir = directory("glibc");
    build_library_in_c(&dir, None, "");
    write_project_in_c("no-mirror", &dir, PROGRAM_IN_C);
    let puy = Path::new(env!("CARGO_BIN_EXE_puy"));
    // Twice: the second run takes the compiled program from the cache
    for _ in 0..2 {
        let out = puy_in(&dir, &["run", "bin/app.pas", "a"], 0).stdout;
        assert_output_in_c(out, puy);
    }
    let out = puy_in(&dir, &["test"], 1).stdout;
    assert_has(
        &String::from_utf8_lossy(&out),
        &["ok    Demo_test.Counts", "FAIL  Demo_test.Fails"],
    );
    let text = error_of(&dir, &["run", "--profile", "bin/app.pas", "again"], 0);
    assert_has(&text, &["profile: ", "App.<main>"]);

    for args in [
        &["build", "app"][..],
        &["build", "app", "--compress", "--target", HOST_GNU],
    ] {
        let text = error_of(&dir, args, 0);
        assert_has(
            &text,
            &[
                "\n  linux runtime: glibc 2.",
                " or later (prebuilt extensions: demo)",
            ],
        );
    }
    assert_tests_of_a_workspace("no-mirror", &dir);
    // The executables hold all they need
    for name in ["demo.puyext", "libdemo.so"] {
        fs::remove_file(dir.join(name)).unwrap();
    }
    for target in [host(), HOST_GNU] {
        assert_runs(&dir.join(format!("dist/{target}/app")));
    }
}

/// Writes in `dir` a workspace of the members `plain`, which uses no extension, `first` and
/// `second`, which use `demo.puyext`, each with one test, and checks that `puy test` at its root
/// runs each of them once.
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#[track_caller]
fn assert_tests_of_a_workspace(mirror: &str, dir: &Path) {
    let root = dir.join("workspace");
    let members = [("first", true), ("plain", false), ("second", true)];
    for (name, uses) in members {
        let tests = root.join(name).join("tests");
        fs::create_dir_all(&tests).unwrap();
        fs::write(
            root.join(name).join("puy.toml"),
            format!("[package]\nname = \"{name}\"\nedition = \"2027\"\n"),
        )
        .unwrap();
        let (unit, value) = if uses {
            ("Demo.Abi", "TCounter.Create(1).Next")
        } else {
            ("System.SysUtils", "StrToInt('1')")
        };
        fs::write(
            tests.join(format!("{name}_test.pas")),
            format!(
                "unit {name}_test;\ninterface\nimplementation\nuses {unit};\n\
                 [Test]\nprocedure One;\nbegin\n  Assert({value} = 1);\nend;\nend.\n"
            ),
        )
        .unwrap();
    }
    fs::copy(dir.join("demo.puyext"), root.join("demo.puyext")).unwrap();
    // The one that uses none is tested before and after those that do
    for order in [["first", "plain", "second"], ["plain", "first", "second"]] {
        let members = order.map(|m| format!("\"{m}\"")).join(", ");
        fs::write(
            root.join("puy.toml"),
            format!(
                "[workspace]\nmembers = [{members}]\n\n\
                 [workspace.extensions]\ndemo = {{ prebuilt = \"demo.puyext\" }}\n"
            ),
        )
        .unwrap();
        let out = puy_with(mirror, &root, &["test"], "", 0);
        let text = String::from_utf8(out.stdout).expect("UTF-8");
        let lines: Vec<&str> = text
            .lines()
            .filter(|l| l.starts_with("member ") || l.starts_with("ok "))
            .map(|l| l.split(" (").next().unwrap())
            .collect();
        let expected: Vec<String> = order
            .iter()
            .flat_map(|m| [format!("member `{m}`"), format!("ok    {m}_test.One")])
            .collect();
        assert_eq!(lines, expected, "{text}");
    }
}

/// The target of this computer with glibc.
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
const HOST_GNU: &str = if cfg!(target_arch = "x86_64") {
    "linux-x64-gnu"
} else {
    "linux-arm64-gnu"
};

// A library that cannot be loaded ends the program before it starts, with F0009 and the name of
// the extension: here one that needs a glibc of the future.
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#[test]
fn library_that_cannot_be_loaded_is_f0009() {
    ensure_runtime();
    let dir = directory("f0009");
    write_project(&dir, "sensor");
    write_package(&dir.join("sensor"), "1.0.0", UNIT, &[&host_library()]);
    let file = dir.join("sensor/extension.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text}glibc = \"9.99\"\n")).unwrap();
    let refused = "fatal[F0009]: cannot load the extension `sensor`: it needs glibc 9.99 or later, \
                   and this system has glibc 2.";
    assert_has(&error_of(&dir, &["run", "bin/app.pas"], 101), &[refused]);
    let text = error_of(&dir, &["build", "app"], 0);
    assert_has(
        &text,
        &["  linux runtime: glibc 9.99 or later (prebuilt extensions: sensor)"],
    );
    let out = std::process::Command::new(dir.join(format!("dist/{}/app", host())))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(101));
    assert_has(&String::from_utf8_lossy(&out.stderr), &[refused]);
}

// With the library of musl, the commands are handed over to the `puy` of the toolchain that loads
// it, and the executable holds the runtime with its loader, compressed or not. Needs the archives
// of the toolchain: `PUY_TEST_MUSL_MIRROR` names a mirror with them (CI makes one on a push to
// `main`; `docs/design/testing.md`).
#[cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#[test]
fn program_runs_with_the_library_of_musl() {
    let Ok(mirror) = std::env::var("PUY_TEST_MUSL_MIRROR") else {
        eprintln!("skipped: PUY_TEST_MUSL_MIRROR is not set");
        return;
    };
    let dir = directory("musl");
    build_library_in_c(&dir, Some("musl-gcc"), "");
    write_project_in_c(&mirror, &dir, PROGRAM_IN_C);
    let puy = |args: &[&str], code| puy_with(&mirror, &dir, args, "", code);
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("UTF-8");
    let this = Path::new(env!("CARGO_BIN_EXE_puy"));
    for _ in 0..2 {
        let out = puy(&["run", "bin/app.pas", "a"], 0).stdout;
        assert_output_in_c(out, this);
    }
    // A program from the standard input, which this `puy` read
    let program = PROGRAM_IN_C.replace("ParamStr(1)", "'again'");
    let out = puy_with(&mirror, &dir, &["run", "-"], &program, 0).stdout;
    assert_eq!(text(out), format!("42 again {}\n", this.display()));
    // Warnings are reported once, by the `puy` that runs the program
    let program = PROGRAM.replace("Acme.Sensor", "Demo.Abi");
    let program = program.replace(
        "TSensor.Create(1);",
        "TCounter.Create(1);\n  var Unused := 1;",
    );
    let program = program.replace("Scale(S.Read)", "S.Next");
    fs::write(dir.join("bin/warns.pas"), program).unwrap();
    let error = text(puy(&["run", "bin/warns.pas"], 0).stderr);
    assert_eq!(error.matches("warning[").count(), 1, "{error}");

    let out = puy(&["test", "--coverage"], 1).stdout;
    assert_has(
        &text(out),
        &["ok    Demo_test.Counts", "FAIL  Demo_test.Fails"],
    );
    let error = puy(&["run", "--profile", "bin/app.pas", "again"], 0).stderr;
    assert_has(&text(error), &["profile: ", "App.<main>"]);
    for args in [&["build", "app"][..], &["build", "app", "--compress"]] {
        let report = text(puy(args, 0).stderr);
        assert_has(
            &report,
            &["\n  linux runtime: musl, with its loader (prebuilt extensions: demo)\n"],
        );
        let made = dir.join(format!("dist/{}/app", host()));
        assert_runs(&made);
        // The loader of musl lists libraries when it is started by a name that ends with `ldd`
        let named = made.with_file_name("appldd");
        fs::rename(&made, &named).unwrap();
        assert_runs(&named);
    }
    // The loader takes no library of glibc from the environment
    let libm = std::process::Command::new("cc")
        .arg("-print-file-name=libm.so.6")
        .output()
        .unwrap();
    let libm = text(libm.stdout);
    for command in [
        &mut std::process::Command::new(dir.join(format!("dist/{}/appldd", host()))),
        std::process::Command::new(this)
            .args(["run", "bin/app.pas"])
            .env("PUY_HOME", "puy-home"),
    ] {
        let out = command
            .arg("again")
            .current_dir(&dir)
            .env("LD_PRELOAD", libm.trim())
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.stdout.starts_with(b"42 again "), "{error}");
    }
    assert_tests_of_a_workspace(&mirror, &dir);
}

// A library written in C is packed with the declarations next to it, and a program is checked with
// them. Declarations it was not built with are refused, with both fingerprints.
#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
#[test]
fn library_in_c_is_packed_with_its_declarations() {
    let dir = directory("c");
    // It also writes when it is loaded, which C keeps in a buffer until the process ends
    let writes = if cfg!(target_env = "msvc") {
        ""
    } else {
        "#include <stdio.h>\n\
         __attribute__((constructor)) static void loaded(void) { printf(\"loaded\\n\"); }\n"
    };
    build_library_in_c(&dir, None, writes);
    let unit = dir.join("units/Demo.Abi.pas");
    let declarations = fs::read_to_string(&unit).unwrap();
    let args = [
        "extensions",
        "pack",
        LIBRARY,
        "--name",
        "demo",
        "--version",
        "1.0.0",
    ];
    assert_has(
        &error_of(&dir, &args, 1),
        &[
            &format!(
                "error[E2517]: `{LIBRARY}` does not carry the declarations of the unit `Demo.Abi`"
            ),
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
            &format!(
                "error[E2517]: the declarations `units/Demo.Abi.pas` are not those `{LIBRARY}` \
                 was built with"
            ),
            "the fingerprint in the library is 0x5b7d1694a3a925cd, and that of the file is 0x",
        ],
    );
}

#[cfg(all(not(target_env = "musl"), target_pointer_width = "64"))]
mod crlf {
    use super::*;

    const PACK: &[&str] = &[
        "extensions",
        "pack",
        LIBRARY,
        "--name",
        "demo",
        "--version",
        "1.0.0",
        "--units",
        "units",
    ];

    fn declarations(dir: &Path) -> (PathBuf, String) {
        build_library_in_c(dir, None, "");
        let unit = dir.join("units/Demo.Abi.pas");
        let crlf = fs::read_to_string(&unit).unwrap().replace('\n', "\r\n");
        (unit, crlf)
    }

    // Git may check out LF declarations as CRLF. The package must still be identical,
    // including the unit source and its fingerprint.
    #[test]
    fn pack_normalizes_crlf_for_an_lf_library() {
        let dir = directory("c-crlf");
        let (unit, crlf) = declarations(&dir);
        puy_in(&dir, &[PACK, &["-o", "lf.puyext"]].concat(), 0);
        fs::write(unit, crlf).unwrap();
        puy_in(&dir, PACK, 0);
        assert_eq!(
            fs::read(dir.join("demo-1.0.0.puyext")).unwrap(),
            fs::read(dir.join("lf.puyext")).unwrap()
        );
    }

    // A mismatch after normalization must report the original file's fingerprint.
    #[test]
    fn pack_rejects_crlf_declarations_that_differ() {
        let dir = directory("c-crlf-changed");
        let (unit, crlf) = declarations(&dir);
        let changed = crlf.replace("Int64", "Integer");
        fs::write(unit, &changed).unwrap();
        assert_has(
            &error_of(&dir, PACK, 1),
            &[
                "error[E2517]: the declarations ",
                &format!(
                    "that of the file is 0x{:016x}",
                    puy_core::ext::fingerprint(&changed)
                ),
            ],
        );
    }

    // A library built with CRLF must keep those bytes. Repacking checks the stored
    // declarations against the library's fingerprint without normalizing them.
    #[test]
    fn pack_preserves_crlf_for_a_crlf_library() {
        let dir = directory("c-crlf-library");
        // The quoted include in demo.c finds this local copy first.
        let example =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../puy-ext-abi/tests/c/example.c");
        let source = fs::read_to_string(example).unwrap();
        fs::write(
            dir.join("example.c"),
            source.replace("0x5b7d1694a3a925cd", "0x2a72ae8a16851991"),
        )
        .unwrap();
        let (unit, crlf) = declarations(&dir);
        fs::write(&unit, &crlf).unwrap();
        puy_in(&dir, PACK, 0);
        puy_in(
            &dir,
            &[
                "extensions",
                "pack",
                "demo-1.0.0.puyext",
                "-o",
                "again.puyext",
            ],
            0,
        );
        fs::write(unit, crlf.replace("\r\n", "\n")).unwrap();
        assert_has(
            &error_of(&dir, PACK, 1),
            &["the fingerprint in the library is 0x2a72ae8a16851991"],
        );
    }
}
