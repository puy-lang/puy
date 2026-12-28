//! The runtime without the compiler (`docs/spec/build.md` 1): the program is compiled here
//! into a `.puyc` (with the build section `puy build` writes) and run by the `puy-runtime`
//! executable without a program attached. These are Rust tests because nothing in `puy` makes a
//! `.puyc` file yet for a `tests/cli/` case to run.

#![cfg(not(target_os = "wasi"))]

use std::path::PathBuf;
use std::process::{Command, Output};

use puy_core::bytecode::BuildSection;
use puy_core::driver::{CompileOptions, compile};
use puy_core::source::MemorySourceProvider;

/// A directory of its own for a test's files, removed with everything in it when dropped.
struct TestDir(PathBuf);

impl TestDir {
    fn new(name: &str) -> TestDir {
        let dir =
            std::env::temp_dir().join(format!("puy-runtime-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the test directory");
        TestDir(dir)
    }

    /// The path of the file `name` in the directory, as text.
    fn file(&self, name: &str) -> String {
        self.0
            .join(name)
            .to_str()
            .expect("a UTF-8 path")
            .to_string()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Compiles `source` (a script) with `build` and writes it to `<name>.puyc` in a directory of
/// its own: the directory, and the path of the file.
fn puyc(name: &str, source: &str, build: Option<BuildSection>) -> (TestDir, String) {
    let options = CompileOptions {
        build_info: build,
        ..Default::default()
    };
    puyc_with(name, source, options)
}

/// [`puyc`] with the options of the compilation (the extensions are the runtime's).
fn puyc_with(name: &str, source: &str, options: CompileOptions) -> (TestDir, String) {
    let options = CompileOptions {
        extensions: puy_runtime_native::extensions(),
        run: true,
        ..options
    };
    let mut provider = MemorySourceProvider::new();
    let out = compile(
        "main.pas",
        source.as_bytes().to_vec(),
        &mut provider,
        &options,
    );
    assert!(
        !out.diagnostics.iter().any(|d| d.is_error()),
        "{:?}",
        out.diagnostics
    );
    let dir = TestDir::new(name);
    let path = dir.file(&format!("{name}.puyc"));
    std::fs::write(&path, out.module.expect("compiled")).expect("write the module");
    (dir, path)
}

/// Runs `puy-runtime` with `args`, without the runtime settings of the environment that the
/// cases look at.
fn runtime(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy-runtime"));
    command.args(args);
    for var in [
        "PUY_SHUTDOWN_GRACE",
        "PUY_RUNTIME_INFO",
        "PUY_RUNTIME_INFO_FILE",
        "PUY_LONG_HOST_OPERATION",
        "PUY_RUNTIME_WARNINGS",
        "PUY_VARIABLE_DUMP",
        "PUY_PROFILE",
        "PUY_PROFILE_OUT",
    ] {
        command.env_remove(var);
    }
    for (var, value) in env {
        command.env(var, value);
    }
    command.output().expect("run puy-runtime")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// A build section of a release build of the package `app` 1.2.0 with `[runtime]`
/// `shutdown-grace = 250`.
fn release_build() -> BuildSection {
    BuildSection {
        release: true,
        package: "app".into(),
        package_version: "1.2.0".into(),
        program: "hello".into(),
        toolchain_version: puy_core::VERSION.into(),
        toolchain_commit: "0123456789abcdef0123456789abcdef01234567".into(),
        toolchain_dirty: false,
        settings: vec![("shutdown-grace".into(), "250".into())],
    }
}

/// Prints the build information and the value and source of `shutdown-grace`.
const BUILD_AND_GRACE: &str = "uses Puy.Runtime;
var B := TRuntime.BuildInfo;
WriteLn(Ord(B.Kind), ' ', B.PackageName, ' ', B.PackageVersion, ' ', B.ProgramName, ' ',
  B.ToolchainVersion = TRuntime.Version, ' ', B.ToolchainCommit, ' ', B.ToolchainDirty);
for var S in TRuntime.Snapshot.Settings do
  if S.Name = 'shutdown-grace' then
    WriteLn(S.Value, ' ', Ord(S.Source));
";

// `run <file.puyc> -- args` runs the module: `ParamStr(0)` is the file, the rest are the
// program's, and the exit code is the program's.
#[test]
fn runs_a_module_with_its_arguments() {
    let (_dir, path) = puyc(
        "args",
        "WriteLn(ParamCount, ' ', ParamStr(1), ' ', ParamStr(2), ' ', ParamStr(0) <> '');\nHalt(3);",
        None,
    );
    let out = runtime(&["run", &path, "--", "a b", "--describe"], &[]);
    assert_eq!(text(&out.stdout), "2 a b --describe TRUE\n");
    assert_eq!(text(&out.stderr), "");
    assert_eq!(out.status.code(), Some(3));
}

// `run <file.puyc>` starts itself again with `run`, the module made absolute and `--`
// (`TRuntime.SelfCommand`; `docs/spec/stdlib/Puy.Runtime/README.md` 7): the child runs the same
// module and gets every argument after `--` as the program's.
#[test]
fn run_starts_the_same_module_again() {
    let (dir, path) = puyc(
        "self",
        "uses Puy.OS, Puy.Process, Puy.Runtime, System.SysUtils;
if ParamStr(1) = 'child' then
begin
  WriteLn('child ', ParamCount, ' ', ParamStr(2));
  Halt(0);
end;
var C := TRuntime.SelfCommand;
WriteLn(Length(C), ' ', C[0] = GetExecutablePath, ' ', C[1], ' ', C[2] = ExpandFileName(ParamStr(0)),
  ' ', C[2] <> ParamStr(0), ' ', C[3]);
Write(TCommand.CreateSelf.Args(['child', '--']).Output.StdoutText);
",
        None,
    );
    // A relative module, so that the absolute one differs from it. It is resolved from the working
    // directory as the OS reports it (on macOS `/private/var/…` for the temporary `/var/…`), as
    // `ExpandFileName` resolves it
    let relative = std::path::Path::new(&path)
        .file_name()
        .and_then(|n| n.to_str())
        .expect("a file name")
        .to_string();
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy-runtime"));
    command
        .args(["run", &relative])
        .current_dir(&dir.0)
        .env_remove("PUY_RUNTIME_INFO");
    let out = command.output().expect("run puy-runtime");
    assert_eq!(text(&out.stderr), "");
    assert_eq!(text(&out.stdout), "4 TRUE run TRUE TRUE --\nchild 2 --\n");
    assert_eq!(out.status.code(), Some(0));
}

// The build section gives `TRuntime.BuildInfo`, and its settings stand where `[runtime]` stands:
// source `rsConfig` (1), below an environment variable (`rsEnvironment`, 2).
#[test]
fn build_section_gives_build_info_and_settings() {
    let (_dir, path) = puyc("build", BUILD_AND_GRACE, Some(release_build()));
    let out = runtime(&["run", &path], &[]);
    assert_eq!(
        text(&out.stdout),
        "1 app 1.2.0 hello TRUE 0123456789abcdef0123456789abcdef01234567 FALSE\n250 1\n"
    );
    assert_eq!(out.status.code(), Some(0));
    let out = runtime(&["run", &path], &[("PUY_SHUTDOWN_GRACE", "100")]);
    assert_eq!(
        text(&out.stdout),
        "1 app 1.2.0 hello TRUE 0123456789abcdef0123456789abcdef01234567 FALSE\n100 2\n"
    );
}

// The runtime warnings of the build section are the program's (`docs/spec/tasks.md` 10.0): the
// exception of a task nobody reads is not warned of, unless an environment variable turns the
// warning on again; the time of the warning of a long operation is in the table.
#[test]
fn build_section_sets_runtime_warnings() {
    let build = BuildSection {
        settings: vec![
            ("long-host-operation".into(), "2500".into()),
            (
                "runtime-warnings".into(),
                "unretrieved-task-exception=off".into(),
            ),
        ],
        ..release_build()
    };
    let source = "uses System.SysUtils, Puy.Tasks, Puy.Runtime;
for var S in TRuntime.Snapshot.Settings do
  if (S.Name = 'long-host-operation') or (S.Name = 'runtime-warnings') then
    WriteLn(S.Name, ' ', S.Value, ' ', Ord(S.Source));
TTask.Detached(procedure begin raise EConvertError.Create('lost') end);
TTask.Yield;
";
    let (_dir, path) = puyc("warnings", source, Some(build));
    let out = runtime(&["run", &path], &[]);
    assert_eq!(
        text(&out.stdout),
        "long-host-operation 2500 1\nruntime-warnings unretrieved-task-exception=off 1\n"
    );
    assert_eq!(text(&out.stderr), "");
    let out = runtime(&["run", &path], &[("PUY_RUNTIME_WARNINGS", "")]);
    assert_eq!(
        text(&out.stdout),
        "long-host-operation 2500 1\nruntime-warnings  2\n"
    );
    assert!(
        text(&out.stderr).contains("code=W0030 name=unretrieved-task-exception"),
        "{}",
        text(&out.stderr)
    );
}

// A module without the build section is a debug build with every text empty, and the runtime
// settings take their defaults.
#[test]
fn module_without_build_section_has_default_build_info() {
    let (_dir, path) = puyc("nobuild", BUILD_AND_GRACE, None);
    let out = runtime(&["run", &path], &[]);
    assert_eq!(text(&out.stdout), "0    FALSE  FALSE\n3000 0\n");
}

// A setting of the build section that cannot be used is F0006 and the program does not start
// (`docs/spec/build.md` 1.4): a value, and a name that is not a setting.
#[test]
fn invalid_setting_in_build_section_is_f0006() {
    for (idx, (name, value, message)) in [
        (
            "shutdown-grace",
            "soon",
            "fatal[F0006]: invalid runtime setting `runtime.shutdown-grace`: ",
        ),
        (
            "no-such-setting",
            "1",
            "fatal[F0006]: invalid runtime setting `runtime.no-such-setting`: not a runtime setting\n",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let build = BuildSection {
            settings: vec![(name.into(), value.into())],
            ..release_build()
        };
        let (_dir, path) = puyc(&format!("invalid{idx}"), "WriteLn('started');", Some(build));
        let out = runtime(&["run", &path], &[]);
        assert_eq!(text(&out.stdout), "", "{idx}");
        assert!(text(&out.stderr).starts_with(message), "{idx}: {}", text(&out.stderr));
        assert_eq!(out.status.code(), Some(101), "{idx}");
    }
}

// A file that is not a module is F0004.
#[test]
fn invalid_module_is_f0004() {
    let dir = TestDir::new("bad");
    let bad = dir.file("bad.puyc");
    std::fs::write(&bad, b"not a module").expect("write the file");
    let out = runtime(&["run", &bad], &[]);
    assert!(
        text(&out.stderr).starts_with("fatal[F0004]: invalid bytecode module"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(101));
}

// A file that cannot be read is F0002 with exit code 2, as for `puy run`.
#[test]
fn unreadable_module_is_f0002() {
    let dir = TestDir::new("missing");
    let missing = dir.file("missing.puyc");
    let out = runtime(&["run", &missing], &[]);
    assert!(
        text(&out.stderr).starts_with(&format!("error[F0002]: cannot read `{missing}`: ")),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(2));
}

// The runtime writes the runtime information `PUY_RUNTIME_INFO` asks for, as `puy run` does
// (`docs/spec/stdlib/Puy.Runtime/README.md` 5.6): with `startup`, the first line of stderr.
#[test]
fn runtime_information_is_written_on_request() {
    let (_dir, path) = puyc("info", "WriteLn('ran');", None);
    let out = runtime(&["run", &path], &[("PUY_RUNTIME_INFO", "startup")]);
    assert_eq!(text(&out.stdout), "ran\n");
    let stderr = text(&out.stderr);
    assert!(
        stderr.starts_with("{\"schema\":\"puy.runtime-info/1\",") && stderr.lines().count() == 1,
        "{stderr}"
    );
    let out = runtime(&["run", &path], &[]);
    assert_eq!(text(&out.stderr), "");
}

/// A program that ends with an uncaught exception in a routine with an argument.
const FAILS: &str = "procedure Fail(Code: Integer);
begin
  WriteLn(1 div (Code - Code));
end;

Fail(3);
";

/// The report of [`FAILS`] without the values of the variables.
const FAILS_REPORT: &str = "error: uncaught exception EDivByZero: division by zero
  at Script.Fail (main.pas:3)
  at Script.<main> (main.pas:6)
";

// A program built with `--variable-dump` shows the variables of an uncaught exception only when
// `PUY_VARIABLE_DUMP=1` is set where it runs (`docs/spec/exceptions.md` 7.3).
#[test]
fn variables_are_shown_on_request() {
    let options = CompileOptions {
        variable_dump: true,
        ..Default::default()
    };
    let (_dir, path) = puyc_with("variables", FAILS, options);
    let shown = "error: uncaught exception EDivByZero: division by zero
  at Script.Fail (main.pas:3)
      Code = 3
  at Script.<main> (main.pas:6)
";
    for (value, expected) in [("0", FAILS_REPORT), ("1", shown)] {
        let out = runtime(&["run", &path], &[("PUY_VARIABLE_DUMP", value)]);
        assert_eq!(text(&out.stderr), expected, "{value}");
        assert_eq!(out.status.code(), Some(1), "{value}");
    }
    assert_eq!(
        text(&runtime(&["run", &path], &[]).stderr),
        FAILS_REPORT,
        "not set"
    );
}

// A program built without `--variable-dump` says after the report why it shows no variables, when
// they were asked for (`docs/spec/exceptions.md` 7.3).
#[test]
fn note_explains_the_missing_variables() {
    let (_dir, path) = puyc("no-variables", FAILS, None);
    let out = runtime(&["run", &path], &[("PUY_VARIABLE_DUMP", "1")]);
    let note = "note: the values of the variables are not available: the program was not built \
                with `puy build --debug --variable-dump`\n";
    assert_eq!(text(&out.stderr), format!("{FAILS_REPORT}{note}"));
    assert_eq!(text(&runtime(&["run", &path], &[]).stderr), FAILS_REPORT);
}

// Without the report of an exception there is nothing to explain.
#[test]
fn no_note_about_variables_without_an_exception() {
    let (_dir, path) = puyc("no-exception", "WriteLn(1);", None);
    let out = runtime(&["run", &path], &[("PUY_VARIABLE_DUMP", "1")]);
    assert_eq!(text(&out.stderr), "");
}

// `PUY_PROFILE=1` profiles any program, after its other reports and before the runtime information
// of the end; `PUY_PROFILE_OUT` alone does nothing (`docs/spec/profile.md`).
#[test]
fn profile_is_written_on_request() {
    let (dir, path) = puyc("profile", FAILS, None);
    let file = dir.file("paths.txt");
    let out_only = [("PUY_PROFILE_OUT", file.as_str())];
    let out = runtime(&["run", &path], &out_only);
    assert_eq!(text(&out.stderr), FAILS_REPORT);
    assert!(!std::path::Path::new(&file).exists());
    let asked = [
        out_only[0],
        ("PUY_PROFILE", "1"),
        ("PUY_RUNTIME_INFO", "exit"),
    ];
    let out = runtime(&["run", &path], &asked);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    let rest = stderr.strip_prefix(FAILS_REPORT).expect("the report first");
    assert!(rest.starts_with("profile: "), "{stderr}");
    assert!(rest.contains("  1  Script.Fail\n"), "{stderr}");
    let last = stderr.lines().last().expect("a line");
    assert!(
        last.starts_with("{\"schema\":\"puy.runtime-info/1\""),
        "{stderr}"
    );
    assert!(std::path::Path::new(&file).exists());
}

// `PUY_TRACE` traces any program, before the reports of its end; the other variables alone do nothing
// (`docs/spec/trace.md`).
#[test]
fn trace_is_written_on_request() {
    let (dir, path) = puyc("trace", FAILS, None);
    let file = dir.file("trace.txt");
    let others = [
        ("PUY_TRACE_OUT", file.as_str()),
        ("PUY_TRACE_FORMAT", "json"),
        ("PUY_TRACE_EVENTS", "calls"),
    ];
    let out = runtime(&["run", &path], &others);
    assert_eq!(text(&out.stderr), FAILS_REPORT);
    assert!(!std::path::Path::new(&file).exists());
    let asked = [
        others[0],
        others[1],
        others[2],
        ("PUY_TRACE", "Script.Fail"),
    ];
    let out = runtime(&["run", &path], &asked);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stderr), FAILS_REPORT);
    let trace = std::fs::read_to_string(&file).expect("the file");
    let lines: Vec<&str> = trace.lines().collect();
    let [enter, leave] = lines[..] else {
        panic!("{trace}");
    };
    assert!(enter.contains("\"event\":\"enter\""), "{trace}");
    assert!(leave.contains("\"event\":\"leave\""), "{trace}");
    assert!(leave.contains("\"raised\":\""), "{trace}");
    let out = runtime(&["run", &path], &[("PUY_TRACE", "1"), others[2]]);
    let stderr = text(&out.stderr);
    let trace = stderr.strip_suffix(FAILS_REPORT).expect("the report last");
    assert!(trace.contains("  main    enter Script.Fail ("), "{stderr}");
}

// `PUY_TRACE_VALUES=1` adds the arguments to the trace of a program built with `--variable-dump`,
// and says that there are none for another one (`docs/spec/trace.md` 1).
#[test]
fn trace_has_values_on_request() {
    let asked = [
        ("PUY_TRACE", "Script.Fail"),
        ("PUY_TRACE_EVENTS", "calls"),
        ("PUY_TRACE_VALUES", "1"),
    ];
    let note = "trace: the values are not available: ";
    for (name, variable_dump) in [("trace-values", true), ("trace-no-values", false)] {
        let options = CompileOptions {
            variable_dump,
            ..Default::default()
        };
        let (_dir, path) = puyc_with(name, FAILS, options);
        let stderr = text(&runtime(&["run", &path], &asked).stderr);
        assert_eq!(stderr.starts_with(note), !variable_dump, "{stderr}");
        assert_eq!(stderr.contains(") Code = 3\n"), variable_dump, "{stderr}");
        assert!(stderr.ends_with(FAILS_REPORT), "{stderr}");
    }
}

// `PUY_TRACE_REFS` follows the reference counts of any program: nothing is compiled for it.
#[test]
fn trace_follows_reference_counts_on_request() {
    let (_dir, path) = puyc("trace-refs", FAILS, None);
    let env = [("PUY_TRACE_REFS", "System.Exception")];
    let stderr = text(&runtime(&["run", &path], &env).stderr);
    assert!(
        stderr.contains(" 0 -> 1 created at Script.Fail ("),
        "{stderr}"
    );
    let freed = " 1 -> 0 freed at Script.<main> (main.pas:6)\n";
    assert!(
        stderr.ends_with(&format!("{freed}{FAILS_REPORT}")),
        "{stderr}"
    );
}

// Without a program and without arguments, the runtime says what it is; a command it does not
// know is a usage error. Both end with exit code 2.
#[test]
fn usage_without_a_program() {
    let out = runtime(&[], &[]);
    assert_eq!(
        text(&out.stderr),
        "usage: puy-runtime run <file.puyc> [-- <arguments>...]\n       puy-runtime --describe\n\
         note: this is the runtime `puy build` makes executables from\n"
    );
    assert_eq!(out.status.code(), Some(2));
    for (idx, args) in [
        &["--version"][..],
        &["run"],
        &["run", "x.puyc", "y"],
        &["--describe", "x"],
    ]
    .into_iter()
    .enumerate()
    {
        let out = runtime(args, &[]);
        assert!(text(&out.stderr).starts_with("usage: "), "{idx}");
        assert_eq!(out.status.code(), Some(2), "{idx}");
    }
}

// `--describe` writes one line of JSON: the version, the profile, and each extension unit with
// its fingerprint, its declared capabilities and its declaration.
#[test]
fn describe_lists_the_extensions() {
    let out = runtime(&["--describe"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let line = text(&out.stdout);
    assert_eq!(line.lines().count(), 1, "{line}");
    let head = format!(
        "{{\"schema\":\"puy.runtime-description/1\",\"version\":\"{}\",\"target\":\"",
        puy_core::VERSION
    );
    assert!(line.starts_with(&head), "{line}");
    // The runtime is built with the profile of this test
    let profile = if cfg!(debug_assertions) {
        "\",\"profile\":\"debug\",\"fingerprint\":\""
    } else {
        "\",\"profile\":\"release\",\"fingerprint\":\""
    };
    assert!(line.contains(profile), "{line}");
    assert!(
        line.contains("{\"unit\":\"Puy.Runtime.Native\",\"fingerprint\":\""),
        "{line}"
    );
    assert!(
        line.contains("\"declaration\":\"unit Puy.Runtime.Native;"),
        "{line}"
    );
}

// The runtime of Windows is linked with room after its section table for the sections
// `puy build` adds, so that every program can be attached to it (`docs/spec/build.md` 3.1).
#[cfg(windows)]
#[test]
fn windows_runtime_has_room_for_the_program() {
    use puy_runtime_native::payload::pe;
    let exe = std::fs::read(env!("CARGO_BIN_EXE_puy-runtime")).expect("read the runtime");
    let headers = pe::Headers::parse(&exe).expect("a PE32+ executable");
    let room = pe::room(&exe, &headers);
    assert!(
        room >= pe::ADDED_SECTIONS,
        "room for {room} section headers, {} needed",
        pe::ADDED_SECTIONS
    );
}

// The runtime of macOS is linked with the reserved section for the program, all zeros, in its
// own segment right before `__LINKEDIT`, where `puy build` can grow it (`docs/spec/build.md` 4.1).
#[cfg(target_os = "macos")]
#[test]
fn macos_runtime_has_the_reserved_section() {
    use puy_runtime_native::payload::macho;
    let exe = std::fs::read(env!("CARGO_BIN_EXE_puy-runtime")).expect("read the runtime");
    let headers = macho::Headers::parse(&exe).expect("a 64-bit Mach-O executable");
    let (segment, section) = macho::payload_section(&headers).expect("the reserved section");
    assert_eq!(section.size, macho::RESERVED as u64);
    let start = section.offset as usize;
    assert!(exe[start..start + macho::RESERVED].iter().all(|b| *b == 0));
    let linkedit = headers
        .segment(b"__LINKEDIT\0\0\0\0\0\0")
        .expect("the segment __LINKEDIT");
    assert_eq!(segment.fileoff + segment.filesize, linkedit.fileoff);
    assert_eq!(segment.vmaddr + segment.vmsize, linkedit.vmaddr);
}
