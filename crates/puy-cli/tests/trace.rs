//! `--trace` and the options that go with it (`docs/spec/trace.md`). What is written of the calls,
//! the tasks and the units is tested in `crates/puy-core/src/vm/trace.rs`; here, where it goes and
//! what each command does.

#![cfg(not(target_os = "wasi"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROGRAM: &str = "program App;
uses System.SysUtils, Puy.Isolates;
procedure Work;
begin
  WriteLn('work');
end;
begin
  Work;
  if ParamStr(1) = 'halt' then Halt(3);
  if ParamStr(1) = 'raise' then raise Exception.Create('boom');
  if ParamStr(1) = 'isolate' then
  begin
    var Options := Default(TIsolateOptions);
    Options.Name := 'worker';
    var F := TIsolate.Detached(Work, Options);
    F.Wait;
  end;
end.
";

const TESTS: &str = "unit Work_test;
interface
uses Puy.Testing;
[Test]
procedure First;
[Test]
procedure Second;
[Benchmark]
procedure Bench(B: TBenchmark);
implementation
var N: Integer;
procedure Shared;
begin
  Inc(N);
end;
procedure First;
begin
  Shared;
end;
procedure Second;
begin
  Shared;
end;
procedure Bench(B: TBenchmark);
begin
  for var I := 1 to B.N do begin end;
  Shared;
end;
end.
";

/// A directory of its own for the test `name`, with the program and the tests.
fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the test directory");
    std::fs::write(dir.join("app.pas"), PROGRAM).expect("write the program");
    std::fs::write(dir.join("Work_test.pas"), TESTS).expect("write the tests");
    dir
}

fn puy(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_puy"));
    command
        .args(args)
        .current_dir(dir)
        .env("PUY_HOME", dir.join("puy-home"));
    for name in [
        "", "_EVENTS", "_FORMAT", "_LIMIT", "_OUT", "_VALUES", "_REFS",
    ] {
        command.env_remove(format!("PUY_TRACE{name}"));
    }
    command.env_remove("PUY_PROFILE");
    command.envs(env.iter().copied());
    command.output().expect("run puy")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// The trace in `text`, with the times as `T`.
fn without_times(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_inclusive([' ', '\n']) {
        let end = word.len() - word.trim_end_matches([' ', '\n']).len();
        let (word, end) = word.split_at(word.len() - end);
        let time = word.trim_start_matches('+').strip_suffix("ms");
        match time.is_some_and(|t| t.parse::<f64>().is_ok()) {
            true => out.push('T'),
            false => out.push_str(word),
        }
        out.push_str(end);
    }
    out
}

// However the program ends, the trace is on standard error up to its end, the output and the exit
// code are the program's, and the reports are there too.
#[test]
fn trace_is_beside_the_program() {
    let dir = dir("trace-end");
    let calls = "T  main  enter App.<main> (app.pas:8)
T  main    enter App.Work (app.pas:5)
T  main    leave App.Work T
";
    for (arg, code, end) in [
        ("", 0, "T  main  leave App.<main> T\n"),
        ("halt", 3, "T  main  leave App.<main> T\n"),
        (
            "raise",
            1,
            "T  main  leave App.<main> T (raised Exception)\n\
             error: uncaught exception Exception: boom\n  at App.<main> (app.pas:10)\n",
        ),
    ] {
        let args = ["run", "--trace", "--trace-events=calls", "app.pas", arg];
        let out = puy(&dir, &args, &[]);
        assert_eq!(out.status.code(), Some(code), "{arg}");
        assert_eq!(text(&out.stdout), "work\n", "{arg}");
        let trace = without_times(&text(&out.stderr));
        assert_eq!(trace, format!("{calls}{end}"), "{arg}");
    }
}

// The isolates the program starts are traced with their numbers and names.
#[test]
fn isolates_have_their_numbers() {
    let dir = dir("trace-isolate");
    let out = puy(&dir, &["run", "--trace", "app.pas", "isolate"], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let trace = without_times(&text(&out.stderr));
    let of_isolate: Vec<&str> = trace
        .lines()
        .filter_map(|l| l.strip_prefix("T  isolate 1  "))
        .filter(|l| !l.contains("System.") && !l.contains("Puy."))
        .collect();
    let expected = [
        "start worker",
        "enter App.Work (app.pas:5)",
        "leave App.Work T",
        "end T",
    ];
    assert_eq!(of_isolate, expected, "{trace}");
}

// The file has the trace alone, in place of what it had, and the form is chosen apart from that
// of the reports.
#[test]
fn trace_goes_to_a_file() {
    let dir = dir("trace-out");
    let file = dir.join("trace.txt");
    std::fs::write(&file, "old".repeat(1000)).expect("write the file");
    let base = ["run", "--trace=App.Work", "--trace-events", "calls"];
    let run = |more: &[&str]| {
        let args = [&base[..], more, &["--trace-out=trace.txt", "app.pas"]].concat();
        let out = puy(&dir, &args, &[]);
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(text(&out.stderr), "");
        std::fs::read_to_string(&file).expect("the file")
    };
    let as_text = "T  main  enter App.Work (app.pas:5)\nT  main  leave App.Work T\n";
    assert_eq!(without_times(&run(&[])), as_text);
    let both = ["--format", "json", "--trace-format=text"];
    assert_eq!(without_times(&run(&both)), as_text);
    for json in [&["--format", "json"][..], &["--trace-format", "json"]] {
        let trace = run(json);
        assert_eq!(trace.lines().count(), 2, "{trace}");
        for line in trace.lines() {
            assert!(line.starts_with("{\"schema\":\"puy.trace/1\",\"time_ms\":"));
            assert!(line.contains(",\"function\":\"App.Work\","), "{line}");
        }
    }
}

// A file that cannot be written is told of at the end, and does not change the exit code.
#[cfg(target_os = "linux")]
#[test]
fn unwritable_file_keeps_the_exit_code() {
    let dir = dir("trace-full");
    let args = ["run", "--trace", "--trace-out=/dev/full", "app.pas", "halt"];
    let out = puy(&dir, &args, &[]);
    assert_eq!(out.status.code(), Some(3));
    let stderr = text(&out.stderr);
    assert!(
        stderr.starts_with("error[F0002]: cannot write `/dev/full`: "),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
}

// A name no function is of is told, and the program runs.
#[test]
fn unmatched_names_are_told() {
    let dir = dir("trace-names");
    let args = ["run", "--trace=App.Wrok,App.Work", "app.pas"];
    let out = puy(&dir, &args, &[]);
    assert_eq!(out.status.code(), Some(0));
    let stderr = text(&out.stderr);
    let first = "trace: no function matches `App.Wrok`\n";
    assert!(stderr.starts_with(first), "{stderr}");
    let args = ["run", "--format", "json", args[1], args[2]];
    let out = puy(&dir, &args, &[]);
    let stderr = text(&out.stderr);
    let first = "{\"schema\":\"puy.trace/1\",\"event\":\"no_match\",\"name\":\"App.Wrok\"}\n";
    assert!(stderr.starts_with(first), "{stderr}");
}

// `puy run` reads the environment variables, below the arguments; `puy test` does not.
#[test]
fn environment_is_for_programs() {
    let dir = dir("trace-env");
    let env = [
        ("PUY_TRACE", "App.Work"),
        ("PUY_TRACE_EVENTS", "calls"),
        ("PUY_TRACE_LIMIT", "1"),
    ];
    let out = puy(&dir, &["run", "app.pas"], &env);
    let trace = without_times(&text(&out.stderr));
    let expected = "T  main  enter App.Work (app.pas:5)
T  the trace stops after 1 record (`--trace-limit`)
";
    assert_eq!(trace, expected);
    let args = ["run", "--trace=App.<main>", "--trace-limit=0", "app.pas"];
    let out = puy(&dir, &args, &env);
    let trace = without_times(&text(&out.stderr));
    let expected = "T  main  enter App.<main> (app.pas:8)\nT  main  leave App.<main> T\n";
    assert_eq!(trace, expected);
    let out = puy(&dir, &["test", "Work_test.pas"], &env);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");
}

// Each record of a test has its name, and the number of the worker when more than one run.
#[test]
fn records_name_their_test() {
    let dir = dir("trace-test");
    let run = |more: &[&str]| {
        let base = ["test", "--trace", "--trace-events=calls"];
        let out = puy(&dir, &[&base[..], more, &["Work_test.pas"]].concat(), &[]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        text(&out.stderr)
    };
    let of = |test: &str| {
        format!(
            "T  Work_test.{test}  enter Work_test.{test} (Work_test.pas:{})
T  Work_test.{test}    enter Work_test.Shared (Work_test.pas:14)
T  Work_test.{test}    leave Work_test.Shared T
T  Work_test.{test}  leave Work_test.{test} T
",
            if test == "First" { 18 } else { 22 }
        )
    };
    let one = without_times(&run(&["-j", "1"]));
    assert_eq!(one, format!("{}{}", of("First"), of("Second")));
    // Which worker runs a test, and the order of the two, differ from run to run
    let two = without_times(&run(&["-j", "2"]));
    for test in ["First", "Second"] {
        let named = format!(" Work_test.{test}  ");
        let lines = two.lines().filter(|l| l.contains(&named));
        let lines: Vec<&str> = lines.collect();
        assert_eq!(lines.len(), 4, "{two}");
        let numbered = |n: u32| lines.iter().all(|l| l.starts_with(&format!("T  #{n} ")));
        assert!(numbered(1) || numbered(2), "{two}");
    }
    let json = run(&["-j", "2", "--trace-format=json"]);
    for line in json.lines() {
        assert!(line.contains(",\"test\":\"Work_test."), "{line}");
        assert!(line.contains(",\"worker\":"), "{line}");
    }
}

// The benchmarks are traced, those of the measurements that look for `N` among them.
#[test]
fn benchmarks_are_traced() {
    let dir = dir("trace-bench");
    let args = [
        "bench",
        "--trace=Work_test.Shared",
        "--trace-events=calls",
        "--trace-limit=2",
        "Work_test.pas",
    ];
    let out = puy(&dir, &args, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let expected = "T  main  enter Work_test.Shared (Work_test.pas:14)
T  main  leave Work_test.Shared T
T  the trace stops after 2 records (`--trace-limit`)
";
    assert_eq!(without_times(&text(&out.stderr)), expected);
}

const VALUES: &str = "program Sum;
function Add(A, B: Integer): Integer;
begin
  Result := A + B;
end;
begin
  if Add(1, 2) = 3 then raise Exception.Create('boom');
end.
";

// `--trace-values` and `PUY_TRACE_VALUES` add the arguments and the results, also to a program that
// was compiled and kept without them; the report of the exception shows no variables for it.
#[test]
fn values_are_written_when_asked_for() {
    let dir = dir("trace-values");
    let program = VALUES.replacen(";", ";\nuses System.SysUtils;", 1);
    std::fs::write(dir.join("sum.pas"), program).expect("write the program");
    let plain = "T  main  enter Sum.Add (sum.pas:5)\nT  main  leave Sum.Add T\n";
    let values = "T  main  enter Sum.Add (sum.pas:5) A = 1, B = 2
T  main  leave Sum.Add T Result = 3
";
    let report = "error: uncaught exception Exception: boom\n  at Sum.<main> (sum.pas:8)\n";
    let base = ["run", "--trace=Sum.Add", "--trace-events=calls"];
    for (option, env, trace) in [
        (&[][..], &[][..], plain),
        (&["--trace-values"][..], &[][..], values),
        (&[][..], &[("PUY_TRACE_VALUES", "1")][..], values),
        (&[][..], &[("PUY_TRACE_VALUES", "0")][..], plain),
    ] {
        let out = puy(&dir, &[&base[..], option, &["sum.pas"]].concat(), env);
        assert_eq!(out.status.code(), Some(1), "{option:?} {env:?}");
        let stderr = without_times(&text(&out.stderr));
        assert_eq!(stderr, format!("{trace}{report}"), "{option:?} {env:?}");
    }
}

// `puy test` compiles for the values too, and `puy bench` only with `--debug`: a release build says
// that it has none.
#[test]
fn values_of_tests_and_benchmarks() {
    let dir = dir("trace-values-test");
    let run = |args: &[&str]| {
        let base = ["--trace-values", "--trace-events=calls", "--trace-limit=1"];
        let out = puy(&dir, &[args, &base[..], &["Work_test.pas"]].concat(), &[]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        without_times(&text(&out.stderr))
    };
    let stops = "T  the trace stops after 1 record (`--trace-limit`)\n";
    let sum = "unit Sum_test;
interface
uses Puy.Testing;
[Test]
procedure Adds;
implementation
function Add(A, B: Integer): Integer;
begin
  Result := A + B;
end;
procedure Adds;
begin
  Add(1, 2);
end;
end.
";
    std::fs::write(dir.join("Sum_test.pas"), sum).expect("write the test");
    let args = [
        "test",
        "--trace=Sum_test.Add",
        "--trace-values",
        "Sum_test.pas",
    ];
    let out = puy(
        &dir,
        &[&args[..], &["--trace-events=calls", "-j", "1"]].concat(),
        &[],
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let expected = "T  Sum_test.Adds  enter Sum_test.Add (Sum_test.pas:9) A = 1, B = 2
T  Sum_test.Adds  leave Sum_test.Add T Result = 3
";
    assert_eq!(without_times(&text(&out.stderr)), expected);
    // The benchmarks run briefly: their numbers are not looked at
    let trace = run(&[
        "bench",
        "--bench-time",
        "0.01",
        "--debug",
        "--trace=Work_test.Bench",
    ]);
    let enter = "T  main  enter Work_test.Bench (Work_test.pas:26)";
    assert!(
        trace.starts_with(&format!("{enter} B = TBenchmark@")),
        "{trace}"
    );
    let trace = run(&["bench", "--bench-time", "0.01", "--trace=Work_test.Bench"]);
    let note = "trace: the values are not available: the program was not compiled with them \
                (`puy build --debug --variable-dump`, `puy bench --debug`)\n";
    assert_eq!(trace, format!("{note}{enter}\n{stops}"));
    let trace = run(&[
        "bench",
        "--bench-time",
        "0.01",
        "--trace=Work_test.Bench",
        "--trace-format=json",
    ]);
    let note = "{\"schema\":\"puy.trace/1\",\"event\":\"no_values\"}\n";
    assert!(trace.starts_with(note), "{trace}");
}

const BOXES: &str = "program Boxes;
type
  TBox = class(TRefObject)
    Next: TBox;
  end;
var Kept: TBox;
procedure Fill;
begin
  Kept := TBox.Create;
  var Other := TBox.Create;
  Other.Next := Other;
end;
begin
  Fill;
end.
";

const BOXES_REFS: &str = "T  main  refs TBox@1 0 -> 1 created at Boxes.Fill (boxes.pas:9)
T  main  refs TBox@1 1 -> 2 at Boxes.Fill (boxes.pas:9)
T  main  refs TBox@1 2 -> 1 at Boxes.Fill (boxes.pas:9)
T  main  refs TBox@2 0 -> 1 created at Boxes.Fill (boxes.pas:10)
T  main  refs TBox@2 1 -> 2 at Boxes.Fill (boxes.pas:11)
T  main  refs TBox@2 2 -> 1 at Boxes.Fill (boxes.pas:12)
T  main  refs TBox@1 1 -> 0 freed at the end
T  main  refs TBox@2 1 left at the end
";

/// What `puy run` writes to standard error for the program `source` in the directory `name`.
fn trace_boxes(name: &str, source: &str, args: &[&str], env: &[(&str, &str)]) -> String {
    let dir = dir(name);
    std::fs::write(dir.join("boxes.pas"), source).expect("write the program");
    let out = puy(&dir, &[&["run"], args, &["boxes.pas"]].concat(), env);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    without_times(&text(&out.stderr))
}

// `--trace-refs` alone writes the reference counts alone, to the end of the program, and `--trace`
// adds what it asks for.
#[test]
fn reference_counts_are_followed() {
    let refs = "--trace-refs=Boxes.TBox";
    let alone = trace_boxes("trace-refs", BOXES, &[refs], &[]);
    assert_eq!(alone, BOXES_REFS);
    let args = ["--trace=Boxes.Fill", "--trace-events=calls", refs];
    let both = trace_boxes("trace-refs-calls", BOXES, &args, &[]);
    assert!(
        both.starts_with("T  main  enter Boxes.Fill (boxes.pas:9)\nT  main    refs TBox@1 0"),
        "{both}"
    );
    let lines = BOXES_REFS.lines().count() + 2;
    assert_eq!(both.lines().count(), lines, "{both}");
}

// `puy run` reads `PUY_TRACE_REFS`; `puy test` does not.
#[test]
fn reference_counts_from_the_environment() {
    let env = [("PUY_TRACE_REFS", "*.tbox")];
    let trace = trace_boxes("trace-refs-env", BOXES, &[], &env);
    assert_eq!(trace, BOXES_REFS);
    let out = puy(
        &dir("trace-refs-test"),
        &["test", "Work_test.pas"],
        &[("PUY_TRACE_REFS", "*")],
    );
    assert_eq!(text(&out.stderr), "");
}

// A name no class is of is told, and the others are followed.
#[test]
fn unmatched_classes_are_told() {
    let args = ["--trace-refs", "Boxes.TBix,Boxes.TBox"];
    let trace = trace_boxes("trace-refs-names", BOXES, &args, &[]);
    let note = "trace: no class matches `Boxes.TBix`\n";
    assert_eq!(trace, format!("{note}{BOXES_REFS}"));
    let args = [
        "--trace-refs=Nope",
        "--trace-format=json",
        "--trace-limit=1",
        "--trace-out=refs.txt",
    ];
    let note = "{\"schema\":\"puy.trace/1\",\"event\":\"no_match\",\"name\":\"Nope\",\"kind\":\"class\"}\n";
    assert_eq!(trace_boxes("trace-refs-json", BOXES, &args, &[]), note);
}

// An isolate has its own table, up to its own end.
#[test]
fn reference_counts_of_an_isolate() {
    let source = BOXES
        .replacen(";", ";\nuses Puy.Isolates;", 1)
        .replace("\n  Fill;", "\n  TIsolate.Detached(Fill).Wait;");
    let args = ["--trace-refs=Boxes.TBox"];
    let trace = trace_boxes("trace-refs-isolate", &source, &args, &[]);
    let first = "T  isolate 1  refs TBox@2 0 -> 1 created at Boxes.Fill (boxes.pas:10)\n";
    assert!(trace.starts_with(first), "{trace}");
    let end = "T  isolate 1  refs TBox@2 1 -> 0 freed at the end
T  isolate 1  refs TBox@3 1 left at the end
";
    assert!(trace.ends_with(end), "{trace}");
}

const TEMPLATES: &str = "program Mail;
uses Puy.Templates, System.JSON, System.Rtti;
type
  TCustomer = class(TRefObject)
  public
    Name: string;
  end;
  TOrder = record
    Id: Integer;
    Customer: TCustomer;
  end;
begin
  var Loader := TTemplateMemoryLoader.Create;
  Loader.Add('base.txt', '{% block a %}{{ block.super }}{{ block.supr }}{% endblock %}');
  Loader.Add(
    'mail.txt',
    '{% extends \"base.txt\" %}{% block a %}{{ block.super }}' + #10 +
        '{{ order.Id }}{{ order.idd }} {{ order.customer.name.first }}' + #10 +
        '{% if usr %}{% elif order.customer == None %}{% endif %}' + #10 +
        '{% for i in list %}{{ forloop.count }}{{ i|add:step }}{{ forloop.parentloop }}' +
        '{% endfor %}' + #10 +
        '{{ a|default:b }}{{ c.d|default_if_none:\"-\" }}{{ e|upper|default:\"-\" }}' + #10 +
        '{% include \"part.txt\" with g=f only %}{% endblock %}'
  );
  Loader.Add('part.txt', '{{ g }}{{ order }}');
  var Engine := TTemplateEngine.Create([Loader]);
  var Order := Default(TOrder);
  WriteLn(Engine.Render('mail.txt', ['order', TValue.From<TOrder>(Order), 'list', 'xyz']).Length);
  var T := TTemplate.Parse('{{ x }}{{ x }}');
  Write(T.Render, T.Render);
  T := TTemplate.Parse('{% for v in l %}{{ v.a.b }}{% endfor %}');
  Write(T.Render(['l', TJSONObject.ParseJSONValue('[{}, {\"a\": null}, {}, {\"a\": null}]')]));
end.
";

// The references of `Puy.Templates` to what is not there are written with their places: a name
// that is missing apart from a value that is nil, once in a rendering for each place, and not
// where a `default` takes the value.
#[test]
fn missing_references_of_templates_are_written() {
    let dir = dir("trace-templates");
    std::fs::write(dir.join("mail.pas"), TEMPLATES).expect("write the program");
    let events = ["run", "--trace", "--trace-events=template"];
    let run = |more: &[&str]| {
        let out = puy(&dir, &[&events[..], more, &["mail.pas"]].concat(), &[]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        (text(&out.stdout), text(&out.stderr))
    };
    let (stdout, trace) = run(&[]);
    let expected = "\
T  main  template: not found name=block.supr at=block.supr (base.txt:1:34)
T  main  template: not found name=order.idd at=order.idd (mail.txt:2:18)
T  main  template: no value name=order.customer.name.first at=order.customer (mail.txt:2:34)
T  main  template: not found name=usr at=usr (mail.txt:3:7)
T  main  template: not found name=forloop.count at=forloop.count (mail.txt:4:23)
T  main  template: not found name=step at=step (mail.txt:4:48)
T  main  template: not found name=b at=b (mail.txt:5:14)
T  main  template: not found name=e at=e (mail.txt:5:50)
T  main  template: not found name=f at=f (mail.txt:6:30)
T  main  template: not found name=order at=order (part.txt:1:11)
T  main  template: not found name=x at=x (<template>:1:4)
T  main  template: not found name=x at=x (<template>:1:11)
T  main  template: not found name=x at=x (<template>:1:4)
T  main  template: not found name=x at=x (<template>:1:11)
T  main  template: not found name=v.a.b at=v.a (<template>:1:20)
T  main  template: no value name=v.a.b at=v.a (<template>:1:20)
";
    assert_eq!(without_times(&trace), expected);

    let (_, trace) = run(&["--trace-format=json"]);
    let third = trace.lines().nth(2).expect("a third record");
    let (_, third) = third.split_once("\"event\":").expect("an event");
    let expected = r#""template","isolate":0,"task":0,"msg":"no value","file":"mail.txt","line":2,"column":34,"fields":{"name":"order.customer.name.first","at":"order.customer"}}"#;
    assert_eq!(third, expected);

    let out = puy(&dir, &["run", "mail.pas"], &[]);
    assert_eq!((text(&out.stdout), text(&out.stderr)), (stdout, "".into()));
}
