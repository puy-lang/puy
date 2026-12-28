//! Prebuilt extensions written in C (`docs/spec/c-abi.md`): shared libraries built here with the C
//! compiler, loaded with the native runtime's loader, and called from Pascal programs. They are
//! not cases, since a program cannot name a library yet.
//!
//! Building this workspace takes a C compiler already (ring and SQLite), so there is no way to run
//! without one: the tests fail if there is none. The extensions use the threads of POSIX, so they
//! are not for Windows, whose loader `shared_ext.rs` and the tests of `puy` cover.
#![cfg(all(
    any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"),
    target_pointer_width = "64"
))]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

use puy_core::driver::{CompileOptions, compile};
use puy_core::ext::{Extension, fingerprint};
use puy_core::log::{LogConfig, LogTime};
use puy_core::source::MemorySourceProvider;
use puy_core::vm::{ExitStatus, HashSeed, IsolateConfig};
use puy_host::{HostFuture, OutStream, ready};
use puy_runtime_native::c_abi::{LoadError, LoadFailure, load_extensions};
use puy_runtime_native::{Reactor, RunResult, host_set, run_module};

/// Builds the shared library `name` of `tests/c/<source>.c` with the macros `defines`.
fn build(name: &str, source: &str, defines: &[&str]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("c_abi");
    std::fs::create_dir_all(&dir).expect("the directory of the test is writable");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let system = match std::env::consts::OS {
        "macos" => "apple-darwin",
        _ => "unknown-linux-gnu",
    };
    let target = format!("{}-{system}", std::env::consts::ARCH);
    let compiler = cc::Build::new()
        .target(&target)
        .host(&target)
        .opt_level(1)
        .cargo_metadata(false)
        .try_get_compiler()
        .unwrap_or_else(|e| panic!("no C compiler: {e}"));
    // Under a name of this process: another run of the tests may have the last one open
    let library = dir.join(format!("{name}-{}.so", std::process::id()));
    let output = compiler
        .to_command()
        .args([
            "-std=c11",
            "-D_POSIX_C_SOURCE=200809L",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .args(["-shared", "-fPIC", "-pthread"])
        .args(defines)
        .arg("-I")
        .arg(root.join("../puy-ext-abi/include"))
        .arg("-o")
        .arg(&library)
        .arg(root.join(format!("tests/c/{source}.c")))
        .output()
        .unwrap_or_else(|e| panic!("cannot run the C compiler: {e}"));
    assert!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    library
}

/// Builds a library, loads it, and removes its file (it stays loaded).
fn load(name: &str, source: &str, defines: &[&str]) -> Result<Vec<&'static Extension>, LoadError> {
    let library = build(name, source, defines);
    let loaded = load_extensions(&library);
    std::fs::remove_file(&library).expect("the library was built");
    loaded
}

/// The unit `Demo.C` of `tests/c/calls.c`.
fn demo() -> &'static Extension {
    static DEMO: OnceLock<&Extension> = OnceLock::new();
    DEMO.get_or_init(|| {
        let units = load("calls", "calls", &[]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(units.len(), 1);
        units[0]
    })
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

/// The log of a program.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl puy_host::LogSink for Log {
    fn write_record(&mut self, bytes: &[u8]) -> Result<(), puy_host::HostError> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(())
    }
}

/// How a program ended: its status, or the text of its fatal error.
type End = Result<ExitStatus, String>;

/// Runs the program `body` (declarations and the main block) with the extension `run`, compiled
/// with the declarations of `declared`: what it wrote, and how it ended.
fn run_with(declared: &'static Extension, run: &'static Extension, body: &str) -> (String, End) {
    let r = run_program(declared, run, body);
    assert_eq!(r.leaks, Vec::<(String, u64)>::new());
    (r.out, r.end)
}

/// What a program did.
struct Run {
    out: String,
    /// The log, as text without the time.
    log: String,
    end: End,
    leaks: Vec<(String, u64)>,
}

fn run_program(declared: &'static Extension, run: &'static Extension, body: &str) -> Run {
    let src = format!(
        "program P;\nuses System.SysUtils, Puy.Tasks, Puy.Isolates, {}{}{}{};\n{body}\n",
        declared.unit,
        if body.contains("TLog") {
            ", Puy.Logging"
        } else {
            ""
        },
        if body.contains("THolder") {
            ", TestExt"
        } else {
            ""
        },
        if body.contains("TMemoryFileSystem") {
            ", Puy.Testing"
        } else {
            ""
        }
    );
    let linked = puy_stdlib_ext::extensions().with(&puy_testsuite::ext::TEST_EXT);
    let opts = CompileOptions {
        extensions: linked.clone().with(declared),
        ..Default::default()
    };
    let out = compile(
        "p.pas",
        src.into_bytes(),
        &mut MemorySourceProvider::new(),
        &opts,
    );
    let errors: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    let module = out
        .stages
        .module
        .unwrap_or_else(|| panic!("compiled: {errors:?}"));
    let reactor = Reactor::new().expect("a reactor");
    let mut host = host_set(Some(&reactor));
    let output = Output::default();
    host.console = Some(Box::new(output.clone()));
    let log = Log::default();
    host.log = Some(Box::new(log.clone()));
    let config = IsolateConfig {
        hash_seed: HashSeed::Fixed(0),
        extensions: linked.with(run),
        leak_check: true,
        log: LogConfig {
            time: LogTime::None,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut leaks = Vec::new();
    let end = match run_module(
        Arc::new(module),
        host,
        reactor,
        config,
        vec!["p".into()],
        |_| {},
        None,
    ) {
        Ok(RunResult::Exit { program, last }) => {
            leaks.clone_from(&last.leaks);
            Ok(if program.failed() { *program } else { *last })
        }
        Ok(RunResult::Fatal(e)) => Err(e.text()),
        Err(e) => Err(e.to_string()),
    };
    let text =
        |o: &Mutex<Vec<u8>>| String::from_utf8(o.lock().unwrap().clone()).expect("UTF-8 output");
    Run {
        out: text(&output.0),
        log: text(&log.0),
        end,
        leaks,
    }
}

fn run(body: &str) -> (String, End) {
    run_with(demo(), demo(), body)
}

/// What the statements `statements` write, in a program that ends with code 0.
fn written(statements: &str) -> String {
    let (out, end) = run(&format!("begin\n{statements}\nend."));
    match end {
        Ok(st) => assert_eq!(st.code, 0, "{out}"),
        Err(e) => panic!("fatal: {e}\n{out}"),
    }
    out
}

/// The fatal error of the statement `statement`. The `except` and `finally` around it do not run.
fn fatal(statement: &str) -> String {
    let (out, end) = run(&format!(
        "begin\n  try\n    try\n      {statement};\n      WriteLn('after');\n    except\n      \
         WriteLn('caught');\n    end;\n  finally\n    WriteLn('finally');\n  end;\nend."
    ));
    assert_eq!(out, "", "{statement}");
    end.expect_err(statement)
}

/// The waits of `Demo.C` are counted for the whole process: the tests that read the counts run one
/// at a time, and so do those that make waits.
fn waits() -> std::sync::MutexGuard<'static, ()> {
    static WAITS: Mutex<()> = Mutex::new(());
    WAITS.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- Values (4.1 to 4.3) ----

// Ordinals and reals go in and come out, more arguments than are kept on the stack too.
#[test]
fn numbers_cross_the_boundary() {
    assert_eq!(
        written(
            "WriteLn(Add(2, -5));\nWriteLn(Nine(1, 2, 3, 4, 5, 6, 7, 8, 9));\n\
             WriteLn(Half(1.5, 3.25):0:4);\nTouch;"
        ),
        "-3\n123456789\n2.3750\n"
    );
}

// A string is shown in the form the VM holds (PUY_ASCII = 4, PUY_UTF16 = 5), a UTF8String as
// PUY_UTF8 = 6 and a TBytes as PUY_BYTES = 7, with their lengths; empty ones too.
#[test]
fn texts_are_shown_in_the_form_of_the_vm() {
    assert_eq!(
        written("WriteLn(Kinds('abc', 'é', [1, 2]));\nWriteLn(Kinds('aあ', '', nil));"),
        "4:3 6:2 7:2\n5:2 6:0 7:0\n"
    );
}

// Text and bytes come back from the argument itself, from literals and from the buffers of the
// result. A lone surrogate stays in a `string`.
#[test]
fn texts_come_back() {
    assert_eq!(
        written(
            "WriteLn(Echo('abc'), Echo(''), Echo('日本'), EchoUtf8('né'));\n\
             WriteLn(Greeting(False));\nvar S := Greeting(True);\n\
             WriteLn(Length(S), ' ', Ord(S[1]), ' ', Ord(S[4]));\n\
             var B := Repeated(7, 1000);\nWriteLn(Length(B), ' ', B[0], ' ', B[999]);\n\
             WriteLn(Length(Repeated(7, 0)));"
        ),
        "abc日本né\nhello\n4 12354 55296\n1000 7 7\n0\n"
    );
}

// Too long a buffer is refused with NULL, which the extension can answer with an exception.
#[test]
fn too_long_a_buffer_is_null() {
    assert_eq!(
        written(
            "try\n  Repeated(1, 2147483648);\nexcept\n  on E: EDemoError do WriteLn(E.Message);\nend;"
        ),
        "the count is too large\n"
    );
}

// Records and arrays go in and out nested, and PUY_NOTHING gives a field its default value.
#[test]
fn records_and_arrays_nest() {
    let (out, end) = run(
        "var A, B: TArray<TPoint>; P: TPoint;\nbegin\n  SetLength(A, 3);\n  \
         A[0].X := 1.5; A[0].Name := 'one';\n  A[1].X := 2.5; A[1].Name := 'drop';\n  \
         A[2].X := 3.5; A[2].Name := '三';\n  B := Mirror(A);\n  \
         for P in B do WriteLn(P.X:0:1, ' [', P.Name, ']');\n  \
         WriteLn(Length(Mirror(nil)));\nend.",
    );
    assert_eq!(end.map(|st| st.code), Ok(0));
    assert_eq!(out, "-3.5 [三]\n-2.5 []\n-1.5 [one]\n0\n");
}

// An array of numbers is shown as a whole, in the kind of the declared type of its elements:
// PUY_INT32S = 13, PUY_UINT32S = 14, PUY_INT64S = 15 (the ordinals held in 8 bytes too),
// PUY_SINGLES = 16 and PUY_DOUBLES = 17; an empty one too.
#[test]
fn arrays_of_numbers_are_shown_as_a_whole() {
    assert_eq!(
        written(
            "WriteLn(NumberKinds([1, 2], [3], [4, 5, 6], [7], [8, 9], [True], [0.5], [1.5, 2.5]));\n\
             WriteLn(NumberKinds(nil, nil, nil, nil, nil, nil, nil, nil));"
        ),
        "13:2 14:1 15:3 15:1 15:2 15:1 16:1 17:2\n13:0 14:0 15:0 15:0 15:0 15:0 16:0 17:0\n"
    );
}

// Arrays of numbers come back with the least and greatest values of their types, a UInt64 by its
// bits; numbers of another kind and numbers one by one are converted to the declared type.
#[test]
fn arrays_of_numbers_come_back() {
    let (out, end) = run("var S: TArray<Single>; D: TArray<Double>;\nbegin\n  \
         for var X in EchoIntegers([Low(Integer), 0, High(Integer)]) do Write(X, ' ');\n  \
         WriteLn;\n  for var X in EchoCardinals([0, High(Cardinal)]) do Write(X, ' ');\n  \
         WriteLn;\n  for var X in EchoUInt64s([0, High(UInt64)]) do Write(X, ' ');\n  WriteLn;\n  \
         S := EchoSingles([0.5, -0.0]);\n  WriteLn(S[0]:0:2, ' ', 1 / S[1] < 0);\n  \
         D := EchoDoubles([1e300, -2.5]);\n  WriteLn(D[0] = 1e300, ' ', D[1]:0:2);\n  \
         for var X in Widened([7, -8]) do Write(X:0:1, ' ');\n  WriteLn;\n  \
         for var X in OneByOne do Write(X, ' ');\n  WriteLn;\n  \
         for var X in RereadNumbers do Write(X, ' ');\n  WriteLn;\n  \
         WriteLn(Length(EchoIntegers(nil)));\nend.");
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    assert_eq!(
        out,
        "-2147483648 0 2147483647 \n0 4294967295 \n0 18446744073709551615 \n0.50 TRUE\n\
         TRUE -2.50\n7.0 -8.0 \n-1 2147483647 3 \n4 -5 \n0\n"
    );
}

// The elements are those of the array itself, not a copy; a function that calls back gets a copy,
// since the callback may change the array.
#[test]
fn arrays_of_numbers_are_passed_in_place() {
    assert_eq!(
        written(
            "var A: TArray<Integer> := [10, 20, 30];\nWriteLn(InPlace(A, A));\n\
             WriteLn(InPlaceCallsBack(A, A));"
        ),
        "TRUE\nFALSE\n"
    );
}

// The copy a function that calls back gets has the kind and the values of the array, for each
// kind, also when it is empty.
#[test]
fn copied_arrays_of_numbers_keep_their_kinds() {
    let (out, end) = run("var S: TArray<Single>; D: TArray<Double>;\nbegin\n  \
         WriteLn(CopiedKinds([1], [2], [3], [0.5], [1.5]));\n  \
         WriteLn(CopiedKinds(nil, nil, nil, nil, nil));\n  \
         for var X in CopiedCardinals([7, High(Cardinal)]) do Write(X, ' ');\n  \
         for var X in CopiedUInt64s([7, High(UInt64)]) do Write(X, ' ');\n  \
         S := CopiedSingles([0.5, -0.0]);\n  WriteLn(S[0]:0:2, ' ', 1 / S[1] < 0);\n  \
         D := CopiedDoubles([1e300, -2.5]);\n  WriteLn(D[0] = 1e300, ' ', D[1]:0:2);\nend.");
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    assert_eq!(
        out,
        "13:1 14:1 15:1 16:1 17:1\n13:0 14:0 15:0 16:0 17:0\n\
         7 4294967295 7 18446744073709551615 0.50 TRUE\nTRUE -2.50\n"
    );
}

// A subrange and a distinct type have the kind of the type they are of, but only TBytes is
// PUY_BYTES: a distinct type of Byte is PUY_INT64S.
#[test]
fn arrays_of_ranges_have_the_kind_of_their_base() {
    assert_eq!(
        written(
            "WriteLn(RangeKinds([1], [2], [3], [4]));\nWriteLn(RangeKinds(nil, nil, nil, nil));"
        ),
        "13:1 14:1 13:1 15:1\n13:0 14:0 13:0 15:0\n"
    );
}

// The rows of an array have the kinds an argument has, at any depth and also when they are empty;
// those of a TBytes (PUY_BYTES = 7) and of strings (PUY_ARRAY = 9 of PUY_ASCII = 4) stay as they
// are.
#[test]
fn rows_of_numbers_are_shown_as_a_whole() {
    assert_eq!(
        written(
            "WriteLn(RowKinds([[1, 2], [], nil], [[3], []], [[4], []], [[0.5], []], [[[1.5, 2.5], []], []], \
             [[1], []], [['a'], []]));\nWriteLn(RowKinds(nil, nil, nil, nil, nil, nil, nil));"
        ),
        "9:3[13:2 13:0 13:0] 9:2[14:1 14:0] 9:2[15:1 15:0] 9:2[16:1 16:0] \
         9:2[9:2[17:2 17:0] 9:0] 9:2[7:1 7:0] 9:2[9:1[4:1] 9:0]\n9:0 9:0 9:0 9:0 9:0 9:0 9:0\n"
    );
}

/// A `TArray<TOuter>` of two records, the first of which has its fields filled.
const OUTER: &str = "var A: TArray<TOuter>;\nbegin\n  SetLength(A, 2);\n  A[0].Name := 'one';\n  \
                     A[0].Series.I := [Low(Integer), 2];\n  A[0].Series.C := [High(Cardinal)];\n  \
                     A[0].Series.L := [Low(Int64), 0, 1];\n  A[0].Series.U := [High(UInt64)];\n  \
                     A[0].Series.W := [65535];\n  A[0].Series.F := [True, False];\n  \
                     A[0].Series.S := [0.5];\n  A[0].Series.D := [1e300, -2.5];\n  \
                     A[0].Series.B := [7];\n  A[0].Series.T := ['a'];\n  \
                     A[0].Rows := [[1.5, -0.0], []];\n";

// The arrays of numbers in the fields of a record have the kinds an argument has, also when the
// record is in a record or an array, or at its default value. The copy a function that calls back gets is the same.
#[test]
fn fields_of_numbers_are_shown_as_a_whole() {
    let (out, end) = run(&format!(
        "{OUTER}  WriteLn(SeriesKinds(A[0].Series));\n  WriteLn(SeriesKinds(Default(TSeries)));\n  \
         WriteLn(OuterKinds(A));\n  WriteLn(OuterKindsCallsBack(A) = OuterKinds(A));\nend."
    ));
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    let full = "8:10[13:2 14:1 15:3 15:1 15:1 15:2 16:1 17:2 7:1 9:1[4:1]]";
    let empty = "8:10[13:0 14:0 15:0 15:0 15:0 15:0 16:0 17:0 7:0 9:0]";
    assert_eq!(
        out,
        format!(
            "{full}\n{empty}\n9:2[8:3[4:3 {full} 9:2[16:2 16:0]] 8:3[4:0 {empty} 9:0]]\nTRUE\n"
        )
    );
}

// What an argument shows is a result as it is: the arrays in it come back with the same values.
#[test]
fn nested_arrays_of_numbers_come_back() {
    let (out, end) = run(&format!(
        "{OUTER}  var B := EchoOuter(A);\n  WriteLn(OuterKinds(B) = OuterKinds(A));\n  \
         var X := B[0].Series;\n  \
         WriteLn(X.I[0], ' ', X.C[0], ' ', X.L[0], ' ', X.U[0], ' ', X.W[0], ' ', X.F[0], X.F[1]);\n  \
         WriteLn(X.S[0]:0:1, ' ', X.D[0] = 1e300, ' ', X.D[1]:0:1, ' ', X.B[0], ' ', X.T[0]);\n  \
         WriteLn(B[0].Rows[0][0]:0:1, ' ', 1 / B[0].Rows[0][1] < 0);\nend."
    ));
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    assert_eq!(
        out,
        "TRUE\n-2147483648 4294967295 -9223372036854775808 18446744073709551615 65535 TRUEFALSE\n\
         0.5 TRUE -2.5 7 a\n1.5 TRUE\n"
    );
}

// The rows of an array are read and given as a whole.
#[test]
fn arrays_of_numbers_inside_an_array() {
    assert_eq!(
        written(
            "for var Row in Rows([[1, 2, 3], [], [4]]) do\nbegin\n  \
             for var X in Row do Write(X, ' ');\n  WriteLn('|');\nend;"
        ),
        "3 2 1 |\n|\n4 |\n"
    );
}

// Any kind that holds values of the declared type will do; numbers outside it, wrong pointers,
// flags and reals for ordinals are F0001.
#[test]
fn wrong_arrays_of_numbers_are_fatal() {
    let sums = "for var Kind in [0, 1, 2, 8] do\nbegin\n  var Sum := 0;\n  \
                for var X in BadNumbers(Kind) do Sum := Sum + X;\n  WriteLn(Sum);\nend;";
    assert_eq!(written(sums), "65536\n65536\n0\n65536\n");
    let gave = |what: &str| format!("the extension gave {what} (in `Demo.C.BadNumbers`)");
    let mismatch =
        |what: &str| format!("internal error: extension function `BadNumbers` gave {what}");
    for (kind, message) in [
        (3, mismatch("70000, outside the range 0..65535 of its type")),
        (
            4,
            gave("a value with a pointer or a length that is not valid"),
        ),
        (
            5,
            gave("a value with a pointer or a length that is not valid"),
        ),
        (6, gave("a value with the unknown flags 0x1")),
        (7, mismatch("Float(1.5) for a value of kind `int`")),
    ] {
        assert_eq!(fatal(&format!("BadNumbers({kind})")), message, "{kind}");
    }
}

// A result of the extension's own shows what was put in it, and takes a part of it again.
#[test]
fn results_are_read_back() {
    assert_eq!(written("WriteLn(Reread);"), "inner\n");
}

// `utf16_to_utf8` writes the whole characters that fit and returns the length of the whole text;
// a lone surrogate is U+FFFD.
#[test]
fn utf16_to_utf8_cuts_between_characters() {
    assert_eq!(
        written(
            "WriteLn(Truncated('aあb', 3));\nWriteLn(Truncated('aあb', 4));\n\
             WriteLn(Truncated('aあb', 5));\nWriteLn(Truncated(#$D800, 8));"
        ),
        "a....... 5\naあ.... 5\naあb... 5\n\u{FFFD}..... 3\n"
    );
}

// ---- How a call ends (4.4) ----

// PUY_RAISE raises the class the error names, with the value the class has a property for. A
// field beyond the `size` of the error is absent.
#[test]
fn errors_become_exceptions() {
    let body = "procedure Show(Kind: Integer);\nbegin\n  try\n    Fail(Kind);\n  except\n    \
         on E: EInOutError do\n      WriteLn(E.ClassName, ' ', E.Message, ' ', E.ErrorCode, ' ', Ord(E.ErrorKind));\n    \
         on E: EConvertError do\n      WriteLn(E.ClassName, ' ', E.Message, ' [', E.Value, ']');\n    \
         on E: Exception do\n      WriteLn(E.ClassName, ' ', E.Message);\n  end;\nend;\n\
         var I: Integer;\nbegin\n  for I := 0 to 4 do Show(I);\nend.";
    let (out, end) = run(body);
    assert_eq!(end.map(|st| st.code), Ok(0));
    assert_eq!(
        out,
        "EDemoError from C: あ\nEInOutError from C: あ 42 0\nEConvertError from C: あ [4x]\n\
         EInOutError from C: あ 2 1\nEConvertError from C: あ []\n"
    );
}

// PUY_FATAL ends the isolate with the message of the extension; a class that is not there is an
// error of the extension.
#[test]
fn fatal_errors_of_an_extension() {
    assert_eq!(fatal("Fail(5)"), "from C: あ (in `Demo.C.Fail`)");
    assert_eq!(
        fatal("Fail(6)"),
        "internal error: an extension raised `ENoSuchClass`, which is not an exception class it \
         can see"
    );
}

// PUY_HALT ends the program as `Halt` does: `finally` runs, `except` does not catch it.
#[test]
fn halt_from_an_extension() {
    let (out, end) = run(
        "begin\n  try\n    try\n      Stop;\n    except\n      WriteLn('caught');\n    \
         end;\n    WriteLn('after');\n  finally\n    WriteLn('finally');\n  end;\nend.",
    );
    assert!(end.expect("not fatal").halted);
    assert_eq!(out, "finally\n");
}

// What a function must not give is F0001 with the name of the function, whatever it returns.
#[test]
fn wrong_results_are_fatal() {
    let gave = |what: &str| format!("the extension gave {what} (in `Demo.C.Bad`)");
    let returned = |what: &str| format!("the extension returned {what} (in `Demo.C.Bad`)");
    let mismatch = |what: &str| format!("internal error: extension function `Bad` gave {what}");
    let cases = [
        (0, returned("`PUY_OK` without a value in the result")),
        (1, returned("`PUY_RAISE` without an error in the result")),
        (2, returned("`PUY_FATAL` without an error in the result")),
        (
            3,
            returned("`PUY_RERAISE` without an exception object in the result"),
        ),
        (
            4,
            returned("`PUY_REFUSED`, which is not for an extension to return"),
        ),
        (5, returned("the unknown status 99")),
        (
            6,
            returned("`PUY_PENDING` from a function without `PUY_SUSPENDS`"),
        ),
        (7, gave("a `PUY_UTF8` value that is not valid UTF-8")),
        (8, gave("a `PUY_ASCII` value with a byte that is not ASCII")),
        (9, gave("a value with the unknown flags 0x1")),
        (10, gave("a value of the unknown kind 77")),
        (
            11,
            gave("a value with a pointer or a length that is not valid"),
        ),
        (12, gave("a value that nests too deep")),
        (13, mismatch("Float(1.5) for a value of kind `int`")),
        (14, gave("an error with text that is not valid UTF-8")),
        (15, gave("an error with the unknown extra 9")),
        (16, gave("a value of the unknown kind 77")),
        (17, returned("`PUY_OK` without a value in the result")),
        (18, gave("a reference it does not have")),
        (
            19,
            gave("a `PUY_ASCII` value with a byte that is not ASCII"),
        ),
        (
            20,
            mismatch("5000000000, outside the range -2147483648..2147483647 of its type"),
        ),
        (21, gave("a value that is NULL")),
    ];
    for (kind, message) in cases {
        assert_eq!(fatal(&format!("Bad({kind})")), message, "{kind}");
    }
    // A buffer of a kind that has none is NULL, and the result stays usable
    assert_eq!(written("WriteLn(Bad(22));"), "1\n");
    assert_eq!(
        fatal("BadProcedure"),
        "the extension gave a value for a procedure (in `Demo.C.BadProcedure`)"
    );
}

// A failure of a runtime function that a procedure leaves in its result and does not return is
// ignored.
#[test]
fn a_procedure_may_ignore_a_failure() {
    assert_eq!(written("Ignored;\nWriteLn('after');"), "after\n");
}

// ---- The functions of `core` (7, 8) ----

// The environment is that of the isolate: a change is seen by the extension and by Pascal, both
// ways, and a name that cannot be set raises.
#[test]
fn environment_of_the_isolate() {
    assert_eq!(
        written(
            "WriteLn(Env('PUY_C_ABI'));\nPutEnv('PUY_C_ABI', 'あ');\n\
             WriteLn(Env('PUY_C_ABI'), ' ', GetEnvironmentVariable('PUY_C_ABI'), ' ', EnvHas('PUY_C_ABI'));\n\
             PutEnv('PUY_C_ABI', '');\nWriteLn(Env('PUY_C_ABI'), ' ', EnvHas('PUY_C_ABI'));\n\
             try\n  PutEnv('A=B', 'x');\nexcept\n  on E: EArgumentException do WriteLn(E.Message);\nend;"
        ),
        "(not set)\nあ あ TRUE\n(not set) FALSE\ninvalid environment variable name 'A=B'\n"
    );
}

// The clock, the random numbers and the memory are the runtime's, and `call` is refused
// (PUY_REFUSED = 6) in a function that does not say it calls back.
#[test]
fn functions_of_core() {
    assert_eq!(
        written(
            "WriteLn(Clock > 1700000000000000000);\nWriteLn(RandomDiffers);\nWriteLn(Memory);\n\
             WriteLn(RefusedCall);"
        ),
        "TRUE\nTRUE\n1\n6\n"
    );
}

// ---- Waits (6) ----

// A wait is polled until it is done: woken from its own `poll`, or from another thread while the
// other tasks run. It may end with an exception, and sees the isolate while polled.
#[test]
fn waits_end() {
    let _waits = waits();
    assert_eq!(
        written(
            "WriteLn(CountDown(0), ' ', CountDown(3));\n\
             var F := TTask.Future<Integer>(function: Integer begin Result := OnThread(50); end);\n\
             Sleep(1);\nWriteLn('others run');\nWriteLn(F.Value);\n\
             try\n  LaterFail;\nexcept\n  on E: EDemoError do WriteLn(E.Message);\nend;\n\
             PutEnv('PUY_C_ABI', 'seen');\nWriteLn(PollEnv('PUY_C_ABI'));"
        ),
        "done done\nothers run\n50\nfrom a wait\nseen\n"
    );
}

// What a deadline does to a wait, by its cancel mode (docs/spec/tasks.md 5.4): `drop` drops it,
// `detach` abandons it and polls on behind, `complete` finishes it first unless the scope abandons
// blocking operations. Each is dropped once, and told once that it was abandoned.
#[test]
fn deadlines_follow_the_cancel_mode() {
    let _waits = waits();
    let body = "procedure Run(const Name: string; const Proc: TProc; Options: TTimeoutOptions = []);\n\
         begin\n  try\n    TTask.WithTimeout(0, Proc, Options);\n    WriteLn(Name, ': no exception');\n  \
         except\n    on E: ETimeoutError do WriteLn(Name, ': timeout');\n  end;\nend;\n\
         begin\n  WriteLn(Report);\n  \
         Run('drop', procedure begin WaitDrop(1000000000); end);\n  WriteLn(Report);\n  \
         Run('detach', procedure begin WaitDetach(3); end);\n  Sleep(20);\n  WriteLn(Report);\n  \
         Run('complete', procedure begin WaitComplete(3); end);\n  WriteLn(Report);\n  \
         Run('abandon', procedure begin WaitComplete(3); end, [TTimeoutOption.AbandonBlocking]);\n  \
         Sleep(20);\n  WriteLn(Report);\nend.";
    let (out, end) = run(body);
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    // The counts before are those of the other tests of the process
    let counts = |line: &str| -> (i32, i32) {
        let n: Vec<i32> = line
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        (n[0], n[1])
    };
    let (d, a) = counts(lines[0]);
    assert_eq!(
        [lines[1], lines[3], lines[5], lines[7]],
        [
            "drop: timeout",
            "detach: timeout",
            "complete: timeout",
            "abandon: timeout"
        ]
    );
    assert_eq!(counts(lines[2]), (d + 1, a), "drop");
    assert_eq!(counts(lines[4]), (d + 2, a + 1), "detach");
    assert_eq!(counts(lines[6]), (d + 3, a + 1), "complete");
    assert_eq!(counts(lines[8]), (d + 4, a + 2), "abandon");
}

// A wait that is not used is dropped once after the function returned; one without `poll` or
// `drop`, and one put in the result of `poll`, are errors of the extension.
#[test]
fn waits_that_are_not_used_are_dropped() {
    let _waits = waits();
    let dropped = || -> i32 {
        let report = written("WriteLn(Report);");
        let n = report.trim_start_matches("dropped ").split(',').next();
        n.and_then(|n| n.parse().ok()).expect("a count")
    };
    let gave = |what: &str| format!("the extension gave {what} (in `Demo.C.BadWait`)");
    let before = dropped();
    assert_eq!(fatal("BadWait(0)"), gave("a wait without `poll`"));
    assert_eq!(dropped(), before + 1);
    assert_eq!(fatal("BadWait(1)"), gave("a wait without `drop`"));
    assert_eq!(fatal("BadWait(2)"), gave("a wait in the result of `poll`"));
    assert_eq!(dropped(), before + 2);
    assert_eq!(written("WriteLn(BadWait(3));"), "3\n");
    assert_eq!(dropped(), before + 3);
    assert_eq!(
        fatal("BadWait(4)"),
        "the extension returned `PUY_OK` without a value in the result (in `Demo.C.BadWait`)"
    );
    assert_eq!(dropped(), before + 4);
    assert_eq!(
        fatal("BadWait(5)"),
        gave("a wait whose reserved field is not 0")
    );
    assert_eq!(dropped(), before + 5);
    // Not from inside the function that frees the result
    assert_eq!(written("WriteLn(BadWait(6));"), format!("{}\n", before + 5));
    assert_eq!(dropped(), before + 6);
    // One left until `isolate_end`, which frees its result
    assert_eq!(written("Keep;"), "");
    assert_eq!(dropped(), before + 7);
}

// ---- References, classes and callbacks (5) ----

/// The unit `Demo.Objects` of `tests/c/objects.c`.
fn objects() -> &'static Extension {
    static OBJECTS: OnceLock<&Extension> = OnceLock::new();
    OBJECTS.get_or_init(|| {
        let units = load("objects", "objects", &[]).unwrap_or_else(|e| panic!("{e}"));
        units[0]
    })
}

/// The instances of `tests/c/objects.c` are counted for the whole process: the tests that read the
/// count run one at a time, and so do those that make instances.
fn boxes() -> std::sync::MutexGuard<'static, ()> {
    static BOXES: Mutex<()> = Mutex::new(());
    BOXES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs the program `body` with `Demo.Objects`, which leaks nothing.
fn run_objects(body: &str) -> Run {
    let r = run_program(objects(), objects(), body);
    assert_eq!(r.leaks, Vec::<(String, u64)>::new(), "{body}");
    r
}

/// What `statements` write with `Demo.Objects`, in a program that ends with code 0.
fn objects_written(statements: &str) -> String {
    let r = run_objects(&format!("begin\n{statements}\nend."));
    assert_eq!(r.end.map(|st| st.code), Ok(0), "{}", r.out);
    r.out
}

/// The fatal error of `statement` with `Demo.Objects`.
fn objects_fatal(statement: &str) -> String {
    let r = run_program(
        objects(),
        objects(),
        &format!("begin\n  {statement};\nend."),
    );
    assert_eq!(r.out, "", "{statement}");
    r.end.expect_err(statement)
}

const ID: &str = "function(X: Integer): Integer begin Result := X end";

// An instance holds the pointer of the library, which is released once, when the last reference is
// gone: before the next function of the library runs. `nil` is PUY_NIL.
#[test]
fn instances_hold_a_pointer() {
    let _boxes = boxes();
    assert_eq!(
        objects_written(
            "var Before := Released;\nvar A := TBox.Create(5);\nvar B := A.Same;\n\
             WriteLn(A.Value, ' ', A = B, ' ', Sum(A, A), ' ', Sum(A, nil));\nA := nil;\n\
             WriteLn(Released - Before, ' ', B.Value);\nB := nil;\nWriteLn(Released - Before);"
        ),
        "5 TRUE 10 105\n0 5\n1\n"
    );
}

// `ref_count` does not count the reference the call holds, and a value the library keeps lives on
// until it lets go of it, in the release of an instance too.
#[test]
fn references_are_counted() {
    let _boxes = boxes();
    assert_eq!(
        objects_written(&format!(
            "var A := TBox.Create(1);\nWriteLn(A.RefCount);\nvar B := A;\nWriteLn(A.RefCount);\n\
             B := TBox.Create(2);\nB.Link(A);\nWriteLn(A.RefCount);\nB := nil;\nWriteLn(A.RefCount);\n\
             A.Keep({ID});\nWriteLn(A.Run(3));\nA.Keep(function(X: Integer): Integer begin Result := X * 2 end);\n\
             WriteLn(A.Run(3));"
        )),
        "1\n2\n2\n1\n3\n6\n"
    );
}

// What the pointer of an instance must be: of the class the function is declared to return, of a
// class that is registered, and in a result. One that is not used is released all the same.
#[test]
fn wrong_instances_are_fatal() {
    let _boxes = boxes();
    let gave = |what: &str| format!("the extension gave {what} (in `Demo.Objects.Bad`)");
    let released = || -> i32 {
        let n = objects_written("WriteLn(Released);");
        n.trim().parse().expect("a count")
    };
    assert_eq!(
        objects_fatal("Bad(0)"),
        "internal error: extension function `Bad` gave an object of another type than its class holds"
    );
    assert_eq!(
        objects_fatal("Bad(1)"),
        gave("a new object of the class 0x7, which it does not register")
    );
    let before = released();
    assert_eq!(
        objects_fatal("Bad(2)"),
        gave("a value with the unknown flags 0x1")
    );
    assert_eq!(released(), before + 1);
    assert_eq!(
        objects_fatal("Bad(3)"),
        "the extension returned `PUY_RERAISE` without an exception object in the result (in `Demo.Objects.Bad`)"
    );
    assert_eq!(released(), before + 2);
    assert_eq!(
        objects_written(
            "try\n  Bad(4);\nexcept\n  on E: EArgumentException do WriteLn(E.Message);\nend;\n\
             WriteLn(Bad(5) = nil);"
        ),
        "no box\nTRUE\n"
    );
    assert_eq!(released(), before + 4);
    // Released once the function returned, not while it runs
    assert_eq!(
        objects_written("var N := Released;\nWriteLn(Unused - N);\nWriteLn(Released - N);"),
        "0\n1\n"
    );
    assert_eq!(
        objects_fatal("Bad(6)"),
        gave("a reference it does not have")
    );
    assert_eq!(
        objects_fatal("BadPair"),
        "the extension gave a new object where there can be none (in `Demo.Objects.BadPair`)"
    );
}

// `PUY_NO_REENTRY`: a callback that has another call take the instance raises; the same instance
// twice in one call does not, and neither does another instance.
#[test]
fn reentry_is_refused_where_the_class_says() {
    assert_eq!(
        objects_written(&format!(
            "var A := TGuarded.Create;\nvar B := TGuarded.Create;\nWriteLn(A.Run({ID}, A));\n\
             WriteLn(A.Run(function(X: Integer): Integer begin Result := 10 + B.Run(function(Y: Integer): Integer begin Result := Y end, nil) end, nil));\n\
             try\n  A.Run(function(X: Integer): Integer begin Result := B.Run(function(Y: Integer): Integer begin Result := Y end, A) end, nil);\n\
             except\n  on E: EInvalidOperation do WriteLn(E.Message);\nend;\nWriteLn(A.Run({ID}, nil));"
        )),
        "2\n10\nthe extension object is in use by a call in progress\n0\n"
    );
}

// The instances are told apart, not their pointers: those of a class without a value of its own may
// all have the same.
#[test]
fn reentry_is_of_the_instance() {
    let id = ID.replace('X', "Y");
    assert_eq!(
        objects_written(&format!(
            "var A := Stateless;\nvar B := Stateless;\n\
             WriteLn(A.Run(function(X: Integer): Integer begin Result := 10 + B.Run({id}, nil) end, nil));\n\
             try\n  A.Run(function(X: Integer): Integer begin Result := A.Run({id}, nil) end, nil);\n\
             except\n  on E: EInvalidOperation do WriteLn(E.Message);\nend;"
        )),
        "10\nthe extension object is in use by a call in progress\n"
    );
}

// A callback takes and gives values, its exception is raised again as the same object or caught,
// and an instance it gives has the pointer of the library.
#[test]
fn callbacks_run_pascal() {
    let _boxes = boxes();
    assert_eq!(
        objects_written(&format!(
            "var Total := 0;\nWriteLn(Apply(function(X: Integer): Integer begin Total := Total + X; Result := Total end, 4));\n\
             WriteLn(ApplyText(function(const S: string): string begin Result := S + S end, 'ab'));\n\
             try\n  Apply(function(X: Integer): Integer begin raise EConvertError.Create('mine') end, 1);\n\
             except\n  on E: EConvertError do WriteLn(E.Message);\nend;\n\
             WriteLn(Caught({ID}, 9));\n\
             WriteLn(Caught(function(X: Integer): Integer begin raise EConvertError.Create('x') end, 1));\n\
             WriteLn(Ask(function(X: Integer): TBox begin Result := TBox.Create(X * 2) end));\n\
             WriteLn(Ask(function(X: Integer): TBox begin Result := nil end));"
        )),
        "4\nab>abab\nmine\n0 2 9\n3 12 1\n14\n-1\n"
    );
}

// The failures before the call and the misuse of `call`: the number of arguments raises, a new
// object or an unknown reference as an argument ends the isolate, whatever the function returns.
#[test]
fn wrong_calls() {
    assert_eq!(
        objects_written(&format!(
            "try\n  WrongCount({ID});\nexcept\n  on E: EArgumentException do WriteLn(E.Message);\nend;"
        )),
        "the callback takes 1 arguments, 0 given\n"
    );
    assert_eq!(
        objects_fatal(&format!("BadArgument({ID})")),
        "the extension gave a new object where there can be none (in `Demo.Objects.BadArgument`)"
    );
    assert_eq!(
        objects_fatal(&format!("BadReference({ID})")),
        "the extension gave a reference it does not have (in `Demo.Objects.BadReference`)"
    );
}

// The nesting of callbacks ends with PUY_RAISE at 64, as in a static extension.
#[test]
fn callbacks_nest_64_deep() {
    // Each level takes the stack of Rust, which the runtime gives its threads more of
    let run = || {
        let r = run_objects(
            "var Depth: Integer;\nfunction Down(X: Integer): Integer;\nbegin\n  Inc(Depth);\n  \
         Result := Apply(Down, X);\nend;\nbegin\n  try\n    Down(1);\n  except\n    \
         on E: EStackOverflow do WriteLn(E.Message);\n  end;\n  WriteLn(Depth);\nend.",
        );
        assert_eq!(r.end.map(|st| st.code), Ok(0));
        assert_eq!(
            r.out,
            "callbacks from extensions nested more than 64 deep\n65\n"
        );
    };
    let thread = std::thread::Builder::new().stack_size(16 << 20).spawn(run);
    thread.expect("a thread").join().expect("the test passes");
}

// After a callback ran `Halt`, no Pascal runs before the function returned, and the program ends.
#[test]
fn halt_in_a_callback() {
    let r = run_objects(
        "begin\n  try\n    TwiceAfterHalt(function(X: Integer): Integer begin WriteLn('halts'); Halt(3); end);\n    \
         WriteLn('after');\n  finally\n    WriteLn('finally');\n  end;\nend.",
    );
    assert_eq!(r.end.map(|st| st.code), Ok(3));
    assert_eq!(r.out, "halts\nfinally\n");
}

// `poll` may not call back (PUY_REFUSED = 6), though it may keep the callable value.
#[test]
fn a_poll_cannot_call_back() {
    assert_eq!(objects_written(&format!("WriteLn(Later({ID}));")), "6\n");
}

// A fatal error inside a callback ends the isolate with its own text.
#[test]
fn fatal_error_in_a_callback() {
    assert_eq!(
        objects_fatal(
            "Apply(function(X: Integer): Integer begin NoteAndFail(2); Result := 1 end, 1)"
        ),
        "failed (in `Demo.Objects.NoteAndFail`)"
    );
}

// The end of the isolate releases what leaked, then lets go of what the library kept for it, which
// is no leak; the pointers of the leaked instances are released before `isolate_end` (3.3).
#[test]
fn the_end_of_an_isolate_releases_what_is_left() {
    let _boxes = boxes();
    // Kept by the library alone: not a leak
    assert_eq!(objects_written("TBox.Create(1).Kept;"), "");
    // Its pointer is released before `isolate_end` lets go of the reference
    let (log, _) = logged("begin\n  TBox.Create(1000).Kept;\nend.", 0);
    assert_eq!(log, "INFO  demo.objects: released n=1000\n");
    // A cycle through the callable value the instance keeps: it leaks, and its pointer is released
    let r = run_program(
        objects(),
        objects(),
        "var A: TBox;\nprocedure Cycle;\nbegin\n  var B := TBox.Create(1001);\n  \
         B.Keep(function(X: Integer): Integer begin Result := B.Value end);\nend;\n\
         begin\n  Cycle;\n  NoteAtEnd;\n  WriteLn(Released);\nend.",
    );
    let before: i32 = r.out.trim().parse().expect("a count");
    assert_eq!(
        r.log,
        format!(
            "INFO  demo.objects: released n=1001\nINFO  demo.objects: end n={}\n",
            before + 1
        )
    );
    assert!(
        r.leaks
            .iter()
            .any(|(name, n)| name == "Demo.Objects.TBox" && *n == 1),
        "{:?}",
        r.leaks
    );
}

// What the library lets go of in `isolate_end` lets go of what it holds in turn, that of an instance
// of a static extension too: none of it is a leak.
#[test]
fn the_end_of_an_isolate_releases_in_turn() {
    let r = run_objects(&format!(
        "procedure Keep;\nbegin\n  var H := THolder.Create({ID});\n  \
         KeepToTheEnd(function(X: Integer): Integer begin Result := H.Call(X) end);\nend;\n\
         begin\n  Keep;\n  WriteLn('kept');\nend."
    ));
    assert_eq!(r.end.map(|st| st.code), Ok(0));
    assert_eq!(r.out, "kept\n");
}

// The small extension the header is shown with (`puy-ext-abi/tests/c/example.c`) runs with its
// declarations in a file of their own, whose fingerprint its registration table has.
#[test]
fn the_example_of_the_header_runs() {
    let source = include_str!("../../puy-ext-abi/tests/c/example.pas");
    let units = load("example", "../../../puy-ext-abi/tests/c/example", &[]);
    let unit = units.unwrap_or_else(|e| panic!("{e}"))[0];
    assert_eq!(unit.fingerprint, fingerprint(source));
    let declared = Box::leak(Box::new(Extension { source, ..*unit }));
    let r = run_program(
        declared,
        unit,
        "var A: TArray<TPoint>;\nbegin\n  WriteLn(Utf8Length('aあ'), ' ', Length(Repeated(1, 9)));\n  \
         SetLength(A, 1);\n  A[0].X := 1.5;\n  A[0].Y := 2;\n  WriteLn(Mirror(A)[0].X:0:1);\n  \
         var C := TCounter.Create(5);\n  WriteLn(C.Next);\n  \
         C.Connect(function(X: Integer): Integer begin Result := X * 10 end);\n  WriteLn(C.Next);\n  \
         WriteLn(CountDown(2), ' ', Home <> '');\nend.",
    );
    assert_eq!(r.end.map(|st| st.code), Ok(0));
    assert_eq!(r.out, "4 9\n-1.5\n5\n600\ndone TRUE\n");
    assert_eq!((r.log.as_str(), r.leaks.len()), ("", 0));
}

// ---- The log (8.3) ----

/// The log of a program that ends as `code` says, with what it wrote.
fn logged(body: &str, code: u8) -> (String, String) {
    let r = run_objects(body);
    assert_eq!(r.end.map(|st| st.code), Ok(code), "{}", r.out);
    (r.log, r.out)
}

// Without a handler the records go to the writer of the log with their fields, the levels of the
// settings applied; an unknown level is Error, an unknown kind null, bad UTF-8 U+FFFD.
#[test]
fn records_are_written_by_the_settings() {
    let (log, _) = logged("begin\n  Note('hello');\nend.", 0);
    assert_eq!(
        log,
        "INFO  demo.objects: hello n=1\nWARN  demo.objects: hello n=2\n"
    );
    let (log, _) = logged("begin\n  NoteAll;\nend.", 0);
    assert_eq!(
        log,
        "ERROR demo.objects: all\u{FFFD} null=null yes=true int=-5 uint=18446744073709551615 \
         real=1.5 text=\"a b\\\"c\" group.method=GET odd=null\n"
    );
}

// A pointer to a text that is NULL is not read.
#[test]
fn texts_that_are_null() {
    assert_eq!(
        objects_written(
            "try\n  NullTexts;\nexcept\n  on E: EArgumentException do WriteLn(E.Message);\nend;"
        ),
        "an environment variable has a text that is NULL\n"
    );
}

/// A handler that writes each record to the output, waiting in it if `Waits`.
const HANDLER: &str = "var Waits: Integer;\ntype\n  THandler = class(TInterfacedObject, ILogHandler)\n  public\n    \
     function Enabled(Level: TLogLevel; const Logger: string): Boolean;\n    \
     procedure Handle(const Rec: TLogRecord);\n  end;\n\
     function THandler.Enabled(Level: TLogLevel; const Logger: string): Boolean;\nbegin\n  Result := True;\nend;\n\
     procedure THandler.Handle(const Rec: TLogRecord);\nbegin\n  if Waits > 0 then Sleep(Waits);\n  \
     Write('[', Rec.Message);\n  for var F in Rec.Fields do Write(' ', F.Key, '=', F.Value.ToString);\n  WriteLn(']');\nend;\n";

// With a handler the records go to it, in the order they were written, with the fields of the
// scope, before the result of the function gets to Pascal: its value, its exception, `Halt`.
#[test]
fn records_go_to_the_handler_first() {
    let body = format!(
        "{HANDLER}begin\n  TLog.SetHandler(THandler.Create);\n  \
         TLog.WithFields(['req', 7], procedure begin Note('hello'); end);\n  WriteLn('returned');\n  \
         try\n    NoteAndFail(0);\n  except\n    on E: EArgumentException do WriteLn(E.Message);\n  end;\n  \
         Waits := 1;\n  Note('waited');\n  WriteLn(NoteLater(2));\n  \
         try\n    NoteAndFail(1);\n  finally\n    WriteLn('finally');\n  end;\nend."
    );
    let (log, out) = logged(&body, 0);
    assert_eq!(log, "");
    assert_eq!(
        out,
        "[hello n=1 req=7]\n[hello n=2 req=7]\nreturned\n[before the end n=0]\nfailed\n\
         [waited n=1]\n[waited n=2]\n[start n=2]\n[poll n=2]\n[poll n=1]\n[poll n=0]\n[drop n=0]\n42\n\
         [before the end n=1]\nfinally\n"
    );
}

// A record written before a callback comes before what the callback does, one after it before the
// result; the handler cannot wait there, and what it does not write goes to the writer (W0035).
#[test]
fn records_come_before_a_callback() {
    let call = "WriteLn(NoteAndCall(function(X: Integer): Integer begin WriteLn('called'); Result := X end));";
    let (log, out) = logged(
        &format!("{HANDLER}begin\n  TLog.SetHandler(THandler.Create);\n  {call}\nend."),
        0,
    );
    assert_eq!(log, "");
    assert_eq!(
        out,
        "[before the call n=1]\ncalled\n[after the call n=2]\n1\n"
    );
    let (log, out) = logged(
        &format!(
            "{HANDLER}begin\n  Waits := 1;\n  TLog.SetHandler(THandler.Create);\n  {call}\nend."
        ),
        0,
    );
    let first: Vec<&str> = log.lines().take(2).collect();
    assert_eq!(first[0], "INFO  demo.objects: before the call n=1");
    assert!(
        first[1].starts_with(
            "WARN  puy.runtime: log handler `THandler` failed: EInvalidOperation: cannot wait inside"
        ),
        "{log}"
    );
    assert_eq!(out, "called\n[after the call n=2]\n1\n");
}

// A fatal error is not held for the handler: no Pascal runs any more, and the record goes to the
// writer of the log. So does one written while the isolate ends.
#[test]
fn records_after_the_end_of_pascal() {
    let _boxes = boxes();
    let r = run_program(
        objects(),
        objects(),
        &format!("{HANDLER}begin\n  TLog.SetHandler(THandler.Create);\n  NoteAndFail(2);\nend."),
    );
    assert_eq!(
        r.end.expect_err("fatal"),
        "failed (in `Demo.Objects.NoteAndFail`)"
    );
    assert_eq!(
        (r.out.as_str(), r.log.as_str()),
        ("", "INFO  demo.objects: before the end n=2\n")
    );
    let (log, out) = logged(
        &format!("{HANDLER}begin\n  TLog.SetHandler(THandler.Create);\n  NoteAtEnd;\nend."),
        0,
    );
    assert_eq!(out, "");
    assert!(log.starts_with("INFO  demo.objects: end n="), "{log}");
    // The isolate is dropped without its finishing stage
    let r = run_program(
        objects(),
        objects(),
        "begin\n  NoteAtEnd;\n  NoteAndFail(2);\nend.",
    );
    r.end.expect_err("fatal");
    let last = r.log.lines().last().unwrap_or_default();
    assert!(last.starts_with("INFO  demo.objects: end n="), "{}", r.log);
}

// A record written in the release of an instance is written once the VM has control again.
#[test]
fn records_of_a_release() {
    let _boxes = boxes();
    let (log, out) = logged(
        &format!(
            "{HANDLER}begin\n  TLog.SetHandler(THandler.Create);\n  var A := TBox.Create(1000);\n  A := nil;\n  \
             for var I := 1 to 2 do Released;\n  WriteLn('after');\nend."
        ),
        0,
    );
    assert_eq!(
        (log.as_str(), out.as_str()),
        ("", "[released n=1000]\nafter\n")
    );
}

// Inside a destructor, whose instance's release is under way, a record of a release is written
// before the next call of the library too.
#[test]
fn records_of_a_release_in_a_destructor() {
    let _boxes = boxes();
    let (log, out) = logged(
        &format!(
            "{HANDLER}type\n  TOwner = class(TRefObject)\n  public\n    destructor Destroy; override;\n  end;\n\
             destructor TOwner.Destroy;\nbegin\n  var A := TBox.Create(1000);\n  A := nil;\n  Released;\n  \
             WriteLn('destroyed');\n  inherited;\nend;\nbegin\n  TLog.SetHandler(THandler.Create);\n  \
             var O := TOwner.Create;\n  O := nil;\n  WriteLn('after');\nend."
        ),
        0,
    );
    assert_eq!(
        (log.as_str(), out.as_str()),
        ("", "[released n=1000]\ndestroyed\nafter\n")
    );
}

// A wake that comes while the handler of a record the call wrote waits is not lost, also when the
// handler was set after the call began to wait.
#[test]
fn a_wake_while_the_handler_waits() {
    for set_first in [true, false] {
        let set = "TLog.SetHandler(THandler.Create);";
        let start = std::time::Instant::now();
        let (before, after) = if set_first { (set, "") } else { ("", set) };
        let (_, out) = logged(
            &format!(
                "{HANDLER}begin\n  Waits := 90;\n  {before}\n  \
                 var F := TTask.Future<Integer>(function: Integer begin Result := NoteOnThread(30) end);\n  \
                 TTask.Yield;\n  {after}\n  WriteLn(F.Value);\nend."
            ),
            0,
        );
        assert!(out.ends_with("[slow n=1]\n7\n"), "{set_first}: {out}");
        // Not by the look at the calls that wait for 10 seconds (W0029)
        assert!(start.elapsed().as_secs() < 5, "{set_first}");
    }
}

// The handler waits for a call of the library itself: its wake is not taken for one of the call the
// record is of.
#[test]
fn a_handler_waits_for_a_call_of_its_own() {
    let handler = HANDLER.replace(
        "if Waits > 0 then Sleep(Waits);",
        "if Rec.Message = 'start' then WriteLn(NoteOnThread(20));",
    );
    let start = std::time::Instant::now();
    let (_, out) = logged(
        &format!(
            "{handler}begin\n  TLog.SetHandler(THandler.Create);\n  \
             var F := TTask.Future<Integer>(function: Integer begin Result := NoteLater(1) end);\n  \
             while not F.IsDone do TTask.Yield;\n  WriteLn(F.Value);\nend."
        ),
        0,
    );
    assert_eq!(
        out,
        "7\n[start n=1]\n[poll n=1]\n[poll n=0]\n[drop n=0]\n42\n"
    );
    assert!(start.elapsed().as_secs() < 5);
}

// A record of a release inside a handler goes to the writer of the log, as every record written
// there: not to the handler, which would write another for each.
#[test]
fn a_release_in_the_handler() {
    let _boxes = boxes();
    let handler = HANDLER.replace(
        "if Waits > 0 then Sleep(Waits);",
        "begin var A := TBox.Create(1000); A := nil; Released; end;",
    );
    let (log, out) = logged(
        &format!("{handler}begin\n  TLog.SetHandler(THandler.Create);\n  Note('x');\nend."),
        0,
    );
    assert_eq!(out, "[x n=1]\n[x n=2]\n");
    let line = "INFO  demo.objects: released n=1000\n";
    assert_eq!(log, line.repeat(2));
}

// A record that no call writes for its result has the fields of the scope of the task it names,
// whichever task runs when it is written.
#[test]
fn a_record_keeps_its_scope() {
    let handler = HANDLER.replace(
        "Write('[', Rec.Message);",
        "if Rec.Task = 0 then Exit;\n  Inc(Seen);\n  Write('[', Rec.Message, ' ', Rec.Task);",
    );
    // The call is polled to its end after the program task gave it up, while the others run by turns
    let (_, out) = logged(
        &format!(
            "var Seen: Integer;\n{handler}\
             function Spin(Me: Integer): ITask;\nbegin\n  Result := TTask.Future(procedure\n    begin\n      \
             TLog.WithFields(['req', Me], procedure begin while Seen < 2 do TTask.Yield end);\n    end);\nend;\n\
             begin\n  TLog.SetHandler(THandler.Create);\n  var A := Spin(1);\n  var B := Spin(2);\n  \
             try\n    TTask.WithTimeout(10, procedure begin NoteToTheEnd(100) end, [TTimeoutOption.AbandonBlocking]);\n  \
             except\n    on E: ETimeoutError do WriteLn('timeout');\n  end;\n  A.Wait;\n  B.Wait;\nend."
        ),
        0,
    );
    let lines: Vec<&str> = out.lines().collect();
    let of = |line: &str, n: u32| (1..=2).any(|t| line == format!("[slow {t} n={n} req={t}]"));
    assert_eq!((lines.len(), lines[0]), (3, "timeout"), "{out}");
    assert!(of(lines[1], 0) && of(lines[2], 1), "{out}");
}

// The handler is canceled while it waits: the record it did not write goes to the writer of the
// log with the fields of its scope, and the task ends at its next wait.
#[test]
fn a_canceled_handler() {
    let (log, out) = logged(
        &format!(
            "{HANDLER}begin\n  TLog.SetHandler(THandler.Create);\n  Waits := 100000;\n  \
             var F := TTask.Future(procedure begin\n    \
             TLog.WithFields(['req', 7], procedure begin NoteSame(nil) end);\n    \
             WriteLn('returned');\n    Sleep(1);\n    WriteLn('not here');\n  end);\n  \
             Sleep(5);\n  F.Cancel;\n  try F.Wait except on E: ECanceledError do WriteLn('canceled') end;\nend."
        ),
        0,
    );
    assert_eq!(out, "returned\ncanceled\n");
    assert_eq!(log, "INFO  demo.objects: same n=0 req=7 task=1\n");
}

// The handler ends the program with `Halt`: the call it was in front of does not go on, what it held
// is no leak, and the records of the `finally` blocks go to the handler all the same.
#[test]
fn halt_in_the_handler() {
    let _boxes = boxes();
    let handler = HANDLER.replace(
        "if Waits > 0 then Sleep(Waits);",
        "if (Rec.Message = 'before the end') or (Rec.Message = 'same') then Halt(4);",
    );
    let (log, out) = logged(
        &format!(
            "{handler}begin\n  TLog.SetHandler(THandler.Create);\n  var A := TBox.Create(1000);\n  try\n    \
             Apply(function(X: Integer): Integer begin Result := X end, 1);\n    NoteAndFail(0);\n    \
             WriteLn('not here');\n  finally\n    A := nil;\n    Released;\n    WriteLn('finally');\n  end;\nend."
        ),
        4,
    );
    assert_eq!(
        (log.as_str(), out.as_str()),
        ("", "[released n=1000]\nfinally\n")
    );
    // The result is an instance
    let (_, out) = logged(
        &format!(
            "{handler}begin\n  TLog.SetHandler(THandler.Create);\n  NoteSame(TBox.Create(1)).Same;\n  \
             WriteLn('not here');\nend."
        ),
        4,
    );
    assert_eq!(out, "");
}

// A deadline that comes while the handler waits does not drop the result of the function: it raises
// at the next wait.
#[test]
fn a_deadline_in_the_handler_raises_later() {
    let (log, out) = logged(
        &format!(
            "{HANDLER}begin\n  TLog.SetHandler(THandler.Create);\n  Waits := 100000;\n  try\n    \
             TTask.WithTimeout(20, procedure begin\n      Note('slow');\n      WriteLn('returned');\n      \
             Sleep(1);\n      WriteLn('not here');\n    end);\n  except\n    \
             on E: ETimeoutError do WriteLn('timeout');\n  end;\nend."
        ),
        0,
    );
    assert_eq!(out, "returned\ntimeout\n");
    // The handler that did not write them failed, as with a record of Pascal
    let first: Vec<&str> = log.lines().take(2).collect();
    assert_eq!(first[0], "INFO  demo.objects: slow n=1");
    assert!(
        first[1].starts_with("WARN  puy.runtime: log handler `THandler` failed: ETimeoutError: "),
        "{log}"
    );
}

// ---- Tasks and other threads (8.5) ----

/// The unit `Demo.Tasks` of `tests/c/tasks.c`.
fn tasks() -> &'static Extension {
    static TASKS: OnceLock<&Extension> = OnceLock::new();
    TASKS.get_or_init(|| {
        let units = load("tasks", "tasks", &[]).unwrap_or_else(|e| panic!("{e}"));
        units[0]
    })
}

/// The jobs of `tests/c/tasks.c` are counted for the whole process: the tests that read the counts
/// run one at a time, and so do those that hand out jobs.
fn jobs() -> std::sync::MutexGuard<'static, ()> {
    static JOBS: Mutex<()> = Mutex::new(());
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

/// What `statements` write with `Demo.Tasks`, in a program that ends with code 0 and leaks nothing.
fn tasks_written(statements: &str) -> String {
    let (out, end) = run_with(tasks(), tasks(), &format!("begin\n{statements}\nend."));
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    out
}

/// The numbers of `Report`: the jobs run and dropped, and the data of threads freed.
fn report() -> [i32; 3] {
    let line = tasks_written("WriteLn(Report);");
    let n = line.split(|c: char| !c.is_ascii_digit());
    let n: Vec<i32> = n.filter_map(|n| n.parse().ok()).collect();
    n.try_into().expect("three numbers")
}

/// Waits until `Report` is `want`: a thread may be at its last step when the program ended.
fn reports(want: [i32; 3]) {
    let mut got = report();
    for _ in 0..200 {
        if got == want {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        got = report();
    }
    assert_eq!(got, want);
}

const NEXT: &str = "function(X: Integer): Integer begin Sleep(5); Result := X + 1 end";

// A function returns the wait of the task it started as its own, or starts one task after another
// from its `poll`. The exception of a task comes out of the call, and so does the failure to start.
#[test]
fn tasks_of_an_extension() {
    assert_eq!(
        tasks_written(&format!(
            "WriteLn(Start({NEXT}, 4), ' ', Chain({NEXT}, 0, 3));\n\
             try\n  Chain(function(X: Integer): Integer begin\n    \
             if X = 2 then raise EArgumentException.Create('two');\n    Result := X + 1 end, 0, 9);\n\
             except\n  on E: EArgumentException do WriteLn(E.Message);\nend;\n\
             try\n  Bad({NEXT}, 3);\nexcept\n  \
             on E: EArgumentException do WriteLn(E.Message);\nend;\n\
             StartDetached(function(X: Integer): Integer begin\n    \
             Sleep(5); WriteLn('detached ', X); Result := 0 end, 6);\nSleep(50);"
        )),
        "5 3\ntwo\nthe callback takes 1 arguments, 2 given\ndetached 6\n"
    );
}

// A task started from `poll` counts as one of the call: a wait of it for the task that waits for it
// is a cycle (docs/spec/tasks.md 9.2), which without that would never end.
#[test]
fn a_task_from_poll_is_waited_for() {
    let body = "var Caller: ITask;\nbegin\n  Caller := TTask.Future(procedure begin\n    \
         WriteLn(Chain(function(X: Integer): Integer begin\n      Sleep(1);\n      \
         if X = 1 then\n        try Caller.Wait except on E: EDeadlockError do WriteLn('cycle') end;\n      \
         Result := X + 1 end, 0, 2));\n  end);\n  Caller.Wait;\nend.";
    let (out, end) = run_with(tasks(), tasks(), body);
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    assert_eq!(out, "cycle\n2\n");
}

// What an extension does wrong with a task: a wait polled after it ended raises, wrong arguments
// and flags are fatal whatever the function does with the wait, in a function and in `poll`.
#[test]
fn wrong_use_of_tasks() {
    assert_eq!(
        tasks_written(&format!(
            "try\n  Again({NEXT});\nexcept\n  \
             on E: EInvalidOperation do WriteLn(E.Message);\nend;"
        )),
        "the wait was polled after it ended\n"
    );
    let fatal = |call: String| {
        let (out, end) = run_with_leaks(&format!("begin\n  {call};\nend."));
        assert_eq!(out, "", "{call}");
        end.expect_err(&call)
    };
    assert_eq!(
        fatal(format!("Bad({NEXT}, 0)")),
        "the extension gave `spawn` the unknown flags 0x2 (in `Demo.Tasks.Bad`)"
    );
    let kind = "the extension gave a value of the unknown kind 77";
    assert_eq!(
        fatal(format!("Bad({NEXT}, 1)")),
        format!("{kind} (in `Demo.Tasks.Bad`)")
    );
    assert_eq!(
        fatal(format!("BadLater({NEXT})")),
        format!("{kind} (in `Demo.Tasks.BadLater`)")
    );
    assert_eq!(
        fatal(format!("Bad({NEXT}, 2)")),
        "internal error: extension function `a callback` gave Float(1.5) for a value of kind `int`"
    );
}

// Starting tasks leaves the arguments of the function where they are, in the heap of the VM (4.2).
#[test]
fn arguments_stay_while_tasks_start() {
    let text = "StringOfChar('x', 40)";
    assert_eq!(
        tasks_written(&format!("WriteLn(Untouched({NEXT}, {text}));")),
        "TRUE\n"
    );
}

/// Runs the program `body` with `Demo.Tasks`, which may leak.
fn run_with_leaks(body: &str) -> (String, End) {
    let r = run_program(tasks(), tasks(), body);
    (r.out, r.end)
}

// `drop` can start no task, no job and no lane: each says so, and does nothing (9).
#[test]
fn drop_starts_nothing() {
    let _jobs = jobs();
    let before = report();
    assert_eq!(
        tasks_written(&format!(
            "WriteLn(Refused({NEXT}));\nWriteLn(RefusedSoFar);"
        )),
        "5\n3\n"
    );
    assert_eq!(report(), before);
}

// A job runs on another thread while other tasks run, and its data is dropped once: also when a
// deadline drops the wait, which does not stop it.
#[test]
fn jobs_run_on_another_thread() {
    let _jobs = jobs();
    let [ran, dropped, freed] = report();
    assert_eq!(
        tasks_written(
            "WriteLn(Offloaded(0));\n\
             var F := TTask.Future<Integer>(function: Integer begin Result := Slow(50, 'x') end);\n\
             Sleep(1);\nWriteLn('others run');\nWriteLn(F.Value);"
        ),
        "0\nothers run\n50\n"
    );
    reports([ran + 2, dropped + 2, freed]);
    let timeout = "var F := TTask.Future(procedure begin Sleep(1000) end);\n\
         try\n  TTask.WithTimeout(5, procedure begin Offloaded(100) end);\n\
         except\n  on E: ETimeoutError do WriteLn('timeout');\nend;\nF.Cancel;";
    assert_eq!(tasks_written(timeout), "timeout\n");
    reports([ran + 3, dropped + 3, freed]);
}

// The jobs of a lane run in the order they were put on it, also those left when it is let go of. One
// kept until the isolate ended is let go of then.
#[test]
fn jobs_of_a_lane_run_in_order() {
    let _jobs = jobs();
    let [ran, dropped, freed] = report();
    assert_eq!(tasks_written("WriteLn(OnLane(4));"), "1234\n");
    reports([ran + 5, dropped + 5, freed]);
    assert_eq!(tasks_written("KeepLane;"), "");
}

// The helper of the header for a thread of the extension's own: `finish` gives the value or the
// exception, also when the thread is done before the first `poll`, and the data is freed once, by the
// thread when the wait was dropped before.
#[test]
fn a_thread_of_the_extension_completes_a_wait() {
    let _jobs = jobs();
    let [ran, dropped, freed] = report();
    assert_eq!(
        tasks_written(
            "WriteLn(Threaded(20, 0), ' ', Threaded(1, 2));\n\
             try\n  Threaded(1, 1);\nexcept\n  \
             on E: EArgumentException do WriteLn(E.Message);\nend;\n\
             try\n  TTask.WithTimeout(5, procedure begin Threaded(100, 0) end);\n\
             except\n  on E: ETimeoutError do WriteLn('timeout');\nend;"
        ),
        "40 2\nfrom the thread\ntimeout\n"
    );
    reports([ran, dropped, freed + 4]);
}

// ---- Files (8.6) ----

/// The unit `Demo.Files` of `tests/c/files.c`.
fn files() -> &'static Extension {
    static FILES: OnceLock<&Extension> = OnceLock::new();
    FILES.get_or_init(|| {
        let units = load("files", "files", &[]).unwrap_or_else(|e| panic!("{e}"));
        units[0]
    })
}

/// Runs `statements` with `Demo.Files` in a program whose files are in memory.
fn run_with_files(statements: &str) -> (String, End) {
    let r = run_program(
        files(),
        files(),
        &format!(
            "begin\nTFileSystem.Install(TMemoryFileSystem.Create);\n\
             {statements}\nTFileSystem.Uninstall;\nend."
        ),
    );
    if r.end.is_ok() {
        assert_eq!(r.leaks, Vec::<(String, u64)>::new());
    }
    (r.out, r.end)
}

// The operations go to the file system the program installed, also one after another from the
// `poll` of the extension, with a file it keeps; their values are laid out as the header says, and
// a failure tells its kind.
#[test]
fn files_of_the_installed_file_system() {
    let (out, end) = run_with_files(
        "WriteLn(Steps('one'));\nWriteLn(Length(Load('one')), ' ', FileExists('one'));\n\
         CreateDir('dir');\nWriteLn(Sum('one', False), ' ', Sum('.', True));\n\
         WriteLn(KindOf('one'), ' ', KindOf('none'), ' ', KindOf('dir'));\n\
         try\n  Load('none');\nexcept\n  \
         on E: EInOutError do WriteLn(E.ErrorKind);\nend;",
    );
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    // A file of 6 bytes with three times; the names `one` and `dir`, one of a directory
    assert_eq!(out, "2cde6\n6 TRUE\n600111 1006\n0 1 3\nekNotFound\n");
}

// What an extension gives wrongly is fatal, whatever it does with the wait, and `drop` starts no
// operation (9).
#[test]
fn wrong_use_of_files() {
    let (out, end) = run_with_files("Refused('one');\nWriteLn(RefusedSoFar);");
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    assert_eq!(out, "1\n");
    for (kind, message) in [
        (0, "the unknown mode 4"),
        (1, "a path that is not valid UTF-8"),
        (2, "a path that is NULL"),
        (3, "the unknown time 3"),
        (4, "the unknown flag 2"),
        (5, "the unknown flag 2"),
        (6, "the unknown flag 2"),
    ] {
        let (_, end) = run_with_files(&format!("Wrong({kind});"));
        assert_eq!(
            end.expect_err(message),
            format!("the extension gave a file operation {message} (in `Demo.Files.Wrong`)")
        );
    }
}

// A reference that is not to a file: an instance is told so by an exception, and what no operation
// can be given is fatal.
#[test]
fn a_reference_to_no_file() {
    let (out, end) = run_with_files(
        "try\n  SizeOfObject(TMemoryFileSystem.Create);\nexcept\n  \
         on E: EInvalidCast do WriteLn('not a file');\nend;",
    );
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    assert_eq!(out, "not a file\n");
    let (_, end) = run_with_files("SeekWrongly(TMemoryFileSystem.Create);");
    assert_eq!(
        end.expect_err("a fatal error"),
        "the extension gave a file operation the unknown origin 3 (in `Demo.Files.SeekWrongly`)"
    );
    let (_, end) = run_with_files("SizeOfCallable(procedure begin end);");
    assert_eq!(
        end.expect_err("a fatal error"),
        "internal error: extension function `FileOf` gave a value that is not of its declared type"
    );
}

// A unit whose declarations do not name the unit that does the operations is told so.
#[test]
fn files_without_the_unit_are_fatal() {
    let units = load("files-unsaid", "files", &["-DUNSAID"]).unwrap_or_else(|e| panic!("{e}"));
    let r = run_program(units[0], units[0], "begin\nLoad('one');\nend.");
    let message = r.end.expect_err("a fatal error");
    assert!(
        message.contains("`uses System.FileSystem.Internal` in its declarations"),
        "{message}"
    );
}

// ---- Isolates (3.3) ----

// Each isolate has its own data, made by `isolate_start` at its first call and freed by
// `isolate_end` when it ended: the count of the ends goes up by one for each.
#[test]
fn isolates_have_their_own_data() {
    // The other tests of the process end isolates too
    let status = Command::new(std::env::current_exe().expect("the path of the test"))
        .args(["--exact", "isolates_of_one_process", "--ignored"])
        .output()
        .expect("the test runs");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stdout)
    );
}

#[test]
#[ignore = "run by `isolates_have_their_own_data` in a process of its own"]
fn isolates_of_one_process() {
    let body = "function Twice: Integer;\nbegin\n  Calls;\n  Result := Calls;\nend;\n\
         begin\n  Calls;\n  Calls;\n  WriteLn(TIsolate.Run<Integer>(Twice).Value);\n  \
         WriteLn(TIsolate.Run<Integer>(Twice).Value);\n  WriteLn(Calls);\nend.";
    let (out, end) = run(body);
    assert_eq!(end.map(|st| st.code), Ok(0), "{out}");
    assert_eq!(out, "2\n2\n3\n");
    // This program's isolate has ended, and the two it started end on their threads after their
    // results are read. Asking makes an isolate that ends after it asked
    for asked in 0..200 {
        let ends: usize = written("WriteLn(Ends);").trim().parse().expect("a count");
        if ends == 3 + asked {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the isolates did not end");
}

// ---- Loading (3.1, 3.2) ----

// A good table is loaded once however often it is asked for. Its entries may be longer than the
// runtime knows, and a unit may have no source: the declarations then come from elsewhere.
#[test]
fn a_library_is_registered_once() {
    let library = build("table", "broken", &[]);
    let units = load_extensions(&library).unwrap_or_else(|e| panic!("{e}"));
    let again = load_extensions(&library).unwrap_or_else(|e| panic!("{e}"));
    std::fs::remove_file(&library).expect("the library was built");
    assert!(std::ptr::eq(units[0], again[0]));
    let unit = units[0];
    assert_eq!(
        (unit.unit, unit.source, unit.fingerprint),
        ("Demo.Table", "", 5)
    );
    assert_eq!(unit.capabilities, ["fs"]);
    let names: Vec<&str> = unit.functions.iter().map(|f| f.name).collect();
    assert_eq!(names, ["One", "Two"]);

    let declared: &Extension = Box::leak(Box::new(Extension {
        source: "unit Demo.Table;\ninterface\nprocedure One; native;\nimplementation\nend.\n",
        functions: &[],
        ..*unit
    }));
    let (out, end) = run_with(declared, unit, "begin\n  One;\n  WriteLn('called');\nend.");
    assert_eq!((out.as_str(), end.map(|st| st.code)), ("called\n", Ok(0)));
}

// The fingerprint of the library is compared with the one the program was compiled with (F0007).
#[test]
fn another_fingerprint_is_refused() {
    let changed: &Extension = Box::leak(Box::new(Extension {
        fingerprint: 1,
        ..*demo()
    }));
    let (_, end) = run_with(changed, demo(), "begin\n  Touch;\nend.");
    assert_eq!(
        end.expect_err("refused"),
        "extension unit `Demo.C` differs from the one the program was compiled with"
    );
}

// Each way a library cannot be loaded says which one it is.
#[test]
fn failures_to_load_are_told_apart() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let failure = |path: &Path| load_extensions(path).expect_err("not loaded").failure;

    let missing = dir.join("c_abi_missing.so");
    let e = load_extensions(&missing).expect_err("not loaded");
    assert_eq!(e.failure, LoadFailure::File("file not found".into()));
    assert_eq!(
        e.to_string(),
        format!(
            "cannot load the extension `{}`: file not found",
            missing.display()
        )
    );
    assert_eq!(failure(dir), LoadFailure::File("is a directory".into()));

    let text = dir.join(format!("c_abi_text-{}.so", std::process::id()));
    std::fs::write(
        &text,
        "not a library, but a text that is long enough to have a header",
    )
    .unwrap();
    let e = failure(&text);
    std::fs::remove_file(&text).unwrap();
    // The words after it are those of the system
    assert!(
        matches!(&e, LoadFailure::NotLibrary(why) if !why.contains(".so")),
        "{e:?}"
    );

    // A user that may read every file cannot see this one
    let closed = dir.join(format!("c_abi_closed-{}.so", std::process::id()));
    std::fs::write(&closed, "").unwrap();
    std::fs::set_permissions(&closed, std::os::unix::fs::PermissionsExt::from_mode(0o0)).unwrap();
    if std::fs::File::open(&closed).is_err() {
        assert_eq!(
            failure(&closed),
            LoadFailure::File("permission denied".into())
        );
    }
    std::fs::remove_file(&closed).unwrap();
    assert_eq!(
        failure(Path::new("/dev/null")),
        LoadFailure::File("not a regular file".into())
    );

    let table = |what: &str| LoadFailure::Table(what.into());
    let version = |what: &str| LoadFailure::Version(what.into());
    let cases = [
        (1, LoadFailure::NoEntry),
        (2, table("the entry point returned NULL")),
        (
            3,
            version("the function table `other`, which this runtime does not have"),
        ),
        (
            4,
            version("revision 4 of the function table `core`, and this runtime has revision 3"),
        ),
        // Built before there were `mem_try_alloc` and `mem_try_realloc`
        (
            26,
            version("revision 2 of the function table `core`, and this runtime has revision 3"),
        ),
        (5, table("a reserved field is not 0")),
        (6, table("a function of the unit `Demo.Table` has no name")),
        (
            7,
            table(
                "a function of the unit `Demo.Table` has a name with text that is not valid UTF-8",
            ),
        ),
        (8, table("the function `Demo.Table.One` has no body")),
        (9, table("the function `Demo.Table.One` has unknown flags")),
        (
            11,
            table("the function `Demo.Table.One` has an unknown cancel mode"),
        ),
        (
            12,
            table("the function `Demo.Table.One` has a cancel mode but does not suspend"),
        ),
        (
            13,
            table("the function `Demo.Table.ONE` is registered twice"),
        ),
        (14, table("the class `Demo.Table.TThing` has unknown flags")),
        (
            15,
            table("the fingerprint of the unit `Demo.Table` is not that of its source"),
        ),
        (
            17,
            table("a reserved field of the unit `Demo.Table` is not 0"),
        ),
        (18, table("its size 8")),
        (19, table("its size 40")),
        (
            20,
            table("the function table `core` is not among those it uses"),
        ),
        (21, table("the pointer to its units")),
        (22, table("it has no units")),
        (23, table("the unit `demo.table` is registered twice")),
        (24, table("the size 8 of the entries of its functions")),
        (25, table("the size 44 of the entries of its functions")),
    ];
    for (n, expected) in cases {
        let define = format!("-DBROKEN={n}");
        let e = load(&format!("broken{n}"), "broken", &[&define]).expect_err("not loaded");
        assert_eq!(e.failure, expected, "{n}");
    }
}

// `fatal` ends the process with F0001 and exit code 101 (8.4).
#[test]
fn fatal_ends_the_process() {
    let output = Command::new(std::env::current_exe().expect("the path of the test"))
        .args([
            "--exact",
            "fatal_in_the_entry_point",
            "--ignored",
            "--nocapture",
        ])
        .output()
        .expect("the test runs");
    assert_eq!(output.status.code(), Some(101));
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("fatal[F0001]: the extension gave up\n"),
        "{err}"
    );
}

#[test]
#[ignore = "run by `fatal_ends_the_process`, whose process it ends"]
fn fatal_in_the_entry_point() {
    let _ = load("fatal", "calls", &["-DFATAL_AT_START"]);
    unreachable!("the entry point ends the process");
}
