//! The test extensions as a shared library (`docs/design/c-abi.md` 3.9): the library of
//! `puy-test-extension`, built here from the sources of the extensions of the test runtime, runs
//! the same cases as they do, with the same expected results.
#![cfg(all(
    any(
        all(target_os = "linux", target_env = "gnu"),
        target_os = "macos",
        windows
    ),
    target_pointer_width = "64"
))]

#[allow(dead_code)]
mod runner;
mod shared_library;

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use puy_core::driver::{CompileOptions, compile};
use puy_core::source::MemorySourceProvider;
use puy_core::vm::{HashSeed, IsolateConfig};
use puy_host::{HostFuture, OutStream, ready};
use puy_runtime_native::{Reactor, RunResult, host_set, run_module};
use puy_testsuite::{CASES, Case, parse_config};
use shared_library::library;

/// Checks the library with the features `features`: whether it compiles, and what was said.
fn check(features: &str) -> (bool, String) {
    let output = Command::new(env!("CARGO"))
        .args(["check", "-p", "puy-test-extension", "--features", features])
        .arg("--target-dir")
        .arg(Path::new(env!("CARGO_TARGET_TMPDIR")).join("shared_ext"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("run cargo");
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.success(), said)
}

// `ctx.host()` goes past the file system the program installed, so a shared library has no such
// method (docs/spec/extensions.md 7.8): a source that uses it compiles only linked in.
#[test]
fn the_host_is_not_for_a_shared_library() {
    let (compiles, said) = check("uses-host");
    assert!(compiles, "{said}");
    let (compiles, said) = check("uses-host,puy-ext/shared");
    assert!(!compiles);
    assert!(said.contains("no method named `host` found"), "{said}");
}

/// Whether the case uses the units of the library.
fn uses_library(case: &Case) -> bool {
    let src = String::from_utf8_lossy(case.source());
    let units = [
        "TestExt",
        "TestExt.Files",
        "TestExt.FilesUnsaid",
        "TestExt.Nullable",
        "TestExt.Offload",
    ];
    let names = |unit: &&str| {
        src.split(|c: char| !c.is_alphanumeric() && c != '.' && c != '_')
            .any(|w| w == *unit)
    };
    case.group == "golden"
        && parse_config(case.source()).is_ok_and(|cfg| cfg.test_ext)
        && units.iter().any(names)
}

// The same source of an extension behaves the same linked in and as a shared library: the values,
// the classes, the exceptions, the callbacks, the waits and the reports of the cases are those of
// the runner that links it in.
#[test]
fn the_cases_of_the_extensions_run_with_the_library() {
    runner::INSTEAD
        .set(library().to_vec())
        .expect("only this test sets it");
    let cases: Vec<&'static Case> = CASES.iter().filter(|c| uses_library(c)).collect();
    assert!(cases.len() > 30, "{}", cases.len());
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(e) = runner::run_case(case) {
                        failures.lock().unwrap().push(e);
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

// The sources a library carries declare what it registers and nothing else, methods and classes
// included: the package of an extension is refused otherwise (`docs/spec/build.md` 6.10).
#[test]
fn the_library_registers_what_its_sources_declare() {
    let mut extensions = puy_core::ext::ExtensionSet::new();
    let names: Vec<&str> = library().iter().map(|e| e.unit).collect();
    for e in library() {
        extensions.add(e);
    }
    let out = compile(
        "p.pas",
        format!("program P;\nuses {};\nbegin\nend.\n", names.join(", ")).into_bytes(),
        &mut MemorySourceProvider::new(),
        &CompileOptions {
            extensions,
            ..Default::default()
        },
    );
    let program = out.stages.hir.expect("analyzed");
    let declared = puy_core::ir::lower::declared_extensions(&program);
    assert!(names.contains(&"TestExt"), "{names:?}");
    for e in library() {
        let mut functions: Vec<&str> = e.functions.iter().map(|f| f.name).collect();
        let classes: Vec<&str> = e.classes.iter().map(|c| c.name).collect();
        let d = declared
            .iter()
            .find(|d| d.unit == e.unit)
            .unwrap_or_else(|| panic!("{} is declared", e.unit));
        let mut names = d.functions.clone();
        functions.sort_unstable();
        names.sort_unstable();
        assert_eq!(names, functions, "{}", e.unit);
        assert_eq!(d.classes, classes, "{}", e.unit);
    }
}

#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl puy_host::Console for Output {
    fn write(&mut self, _: OutStream, bytes: &[u8]) -> HostFuture<()> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        ready(Ok(()))
    }

    fn read(&mut self, _: usize) -> HostFuture<Vec<u8>> {
        ready(Ok(Vec::new()))
    }
}

/// Runs a program of the statements `body` with `TestExt.Shared`: what it wrote, and what leaked.
fn run(body: &str) -> (String, Vec<(String, u64)>) {
    let mut extensions = puy_stdlib_ext::extensions();
    for e in library() {
        extensions.add(e);
    }
    let src = format!("program P;\nuses Puy.Runtime, TestExt.Shared;\nbegin\n{body}\nend.\n");
    let opts = CompileOptions {
        extensions: extensions.clone(),
        ..Default::default()
    };
    let mut files = MemorySourceProvider::new();
    let out = compile("p.pas", src.into_bytes(), &mut files, &opts);
    let errors: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    let module = out.stages.module.unwrap_or_else(|| panic!("{errors:?}"));
    let reactor = Reactor::new().expect("a reactor");
    let mut host = host_set(Some(&reactor));
    let output = Output::default();
    host.console = Some(Box::new(output.clone()));
    let config = IsolateConfig {
        hash_seed: HashSeed::Fixed(0),
        extensions,
        leak_check: true,
        ..Default::default()
    };
    let args = vec!["p".into()];
    let last = match run_module(Arc::new(module), host, reactor, config, args, |_| {}, None) {
        Ok(RunResult::Exit { last, .. }) => last,
        Ok(RunResult::Fatal(e)) => panic!("{}", e.text()),
        Err(e) => panic!("{e}"),
    };
    let text = String::from_utf8(output.0.lock().unwrap().clone()).expect("UTF-8 output");
    (text, last.leaks)
}

// An array of numbers is read where the program holds it, and one of each type comes back whole:
// those without a kind of their own in the ABI, and those of values that are not numbers in Rust.
// (`Integer`, `UInt64` and `Single` are in the case `ext_borrowed_numbers`, which the library runs too.)
#[test]
fn arrays_of_numbers() {
    let (out, leaks) = run(
        "var A: TArray<Integer> := [1, 2, 3];\nWriteLn(SamePlace(A, A));\n\
         for var X in ReverseCardinals([1, High(Cardinal)]) do Write(X, ' ');\n\
         for var X in ReverseInt64s([High(Int64), Low(Int64)]) do Write(X, ' ');\n\
         for var X in ReverseDoubles([0.5, -1.5]) do Write(X:0:1, ' ');\nWriteLn;\n\
         for var X in ToWords([-1, 2, Low(SmallInt)]) do Write(X, ' ');\n\
         for var X in ToShortInts([1, 255]) do Write(X, ' ');\n\
         for var X in FlipAll([True, False]) do Write(X, ' ');\nWriteLn(Length(ToWords(nil)));",
    );
    assert_eq!(
        out,
        "TRUE\n4294967295 1 -9223372036854775808 9223372036854775807 -1.5 0.5 \n\
         65535 2 32768 1 -1 FALSE TRUE 0\n"
    );
    assert_eq!(leaks, []);
}

// What is allocated before the entry point is called (by an initializer of the library) can be
// grown and freed after it (docs/spec/c-abi.md 7).
#[test]
fn memory_from_before_the_entry_point() {
    let (out, _) = run("WriteLn(EarlyLength);\nWriteLn(EarlyLength);");
    assert_eq!(out, "19\n9\n");
}

// A reference that a thread-local value of the library holds when the isolate ends is a leak, as
// with a static extension, and is not given back to the isolate that is gone.
#[test]
fn a_reference_dropped_after_the_isolate() {
    let run_it = || run("KeepPastTheEnd(procedure(X: Integer) begin end);");
    let (_, leaks) = std::thread::spawn(run_it).join().expect("the test runs");
    assert_eq!(leaks.len(), 1, "{leaks:?}");
}

/// Runs the ignored test `name` in a process of its own: its exit code and standard error.
fn in_a_process(name: &str) -> (Option<i32>, String) {
    let output = Command::new(std::env::current_exe().expect("the path of the test"))
        .args(["--exact", name, "--ignored", "--nocapture"])
        .env(shared_library::PATH_VAR, shared_library::path())
        .output()
        .expect("the test runs");
    let err = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.code(), err)
}

// A panic of the library ends the process with F0001 and the place of the panic, in a call and in
// a wait, though its `std` is not that of the runtime (docs/spec/extensions.md 5.3).
#[test]
fn a_panic_is_reported() {
    for (name, message) in [
        ("panics_in_a_call", "the extension panicked: あ"),
        ("panics_in_a_wait", "the extension panicked later"),
    ] {
        let (code, err) = in_a_process(name);
        assert_eq!(code, Some(101), "{name}: {err}");
        let line = format!("fatal[F0001]: internal error: {message} (");
        let found = err.lines().find(|l| l.starts_with(&line));
        assert!(
            found.is_some_and(|l| l.contains("lib.rs:")),
            "{name}: {err}"
        );
    }
}

#[test]
#[ignore = "run by `a_panic_is_reported`, whose process it ends"]
fn panics_in_a_call() {
    run("PanicNow('あ');");
}

#[test]
#[ignore = "run by `a_panic_is_reported`, whose process it ends"]
fn panics_in_a_wait() {
    run("PanicLater;");
}
