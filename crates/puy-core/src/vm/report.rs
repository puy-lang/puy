//! Reporting uncaught exceptions and leaks (`docs/spec/diagnostics.md` chapter 8).

use crate::diagnostics::json::JsonWriter;
use crate::log::{LogField, LogLevel, LogRecord, LogTimestamp, LogValue, RUNTIME_LOGGER};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackFrame {
    pub function: String,
    pub file: String,
    pub line: u32,
    /// The line between the frames of a task and those of the place that waited for it
    /// (`"task"`; `docs/spec/tasks.md` 4): not a frame, and not counted by the 32 frames rule.
    pub boundary: Option<&'static str>,
    /// Its arguments and local variables, in the report of an uncaught exception only
    /// (`docs/spec/exceptions.md` 7.3).
    pub vars: Option<FrameVars>,
}

/// The arguments and local variables of a frame, as shown (`docs/spec/exceptions.md` 7.3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameVars {
    /// The names and values, in declaration order.
    pub vars: Vec<(String, String)>,
    /// The number of variables left out after them.
    pub omitted: usize,
}

impl FrameVars {
    /// Bytes counted toward usage.
    pub(super) fn size(&self) -> usize {
        std::mem::size_of::<Option<FrameVars>>()
            + self
                .vars
                .iter()
                .map(|(n, v)| n.len() + v.len() + std::mem::size_of::<(String, String)>())
                .sum::<usize>()
    }
}

impl StackFrame {
    /// The boundary line of `kind` (`"task"`).
    pub fn boundary(kind: &'static str) -> StackFrame {
        StackFrame {
            function: String::new(),
            file: String::new(),
            line: 0,
            boundary: Some(kind),
            vars: None,
        }
    }
}

/// A property of an exception class shown in the JSON report (`docs/spec/exceptions.md` 2, 7.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropValue {
    Str(String),
    Int(i64),
    /// `EAssertionFailed.Values`: the subexpressions and their values as shown
    /// (`docs/spec/semantics.md` 5.4).
    Values(Vec<(String, String)>),
}

/// An uncaught exception, or one attached to it (`Suppressed`, `InnerException`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionReport {
    pub class: String,
    /// The type indices of the class and of its ancestors, the class first, up to `Exception`
    /// (`docs/spec/bytecode.md` 3.2): `puy test` tells an `EAssertionFailed` from another
    /// exception by them (`docs/spec/test.md` 4).
    pub class_types: Vec<u32>,
    pub message: String,
    /// Innermost first. At most 32 (16 innermost + 16 outermost).
    pub stack: Vec<StackFrame>,
    /// Number of omitted frames (between the 16 innermost and the 16 outermost).
    pub omitted: usize,
    /// The class's properties (`EConvertError.Value`, `EInOutError.ErrorCode`).
    pub properties: Vec<(String, PropValue)>,
    /// The exceptions in `Suppressed`, in order.
    pub suppressed: Vec<ExceptionReport>,
    /// `InnerException`.
    pub inner: Option<Box<ExceptionReport>>,
    /// Attached exceptions deeper than the limit were left out (`docs/spec/exceptions.md` 7.1).
    pub more_nested: bool,
}

/// The number of levels of attached exceptions a report shows (`docs/spec/exceptions.md` 7.1).
pub const MAX_NESTING: usize = 8;

impl ExceptionReport {
    /// Text (including the trailing newline).
    pub fn render(&self) -> String {
        let mut out = String::new();
        push_message_line(&mut out, "", "error: uncaught exception ", self);
        self.render_body(&mut out, "");
        out
    }

    /// Text of an exception that left a `finally` block while `Halt` was unwinding (including the
    /// trailing newline; `docs/spec/exceptions.md` 7.1).
    pub fn render_halt(&self) -> String {
        let mut out = String::new();
        push_message_line(&mut out, "", "warning: exception during Halt: ", self);
        self.render_body(&mut out, "");
        out
    }

    /// The values of a failed `Assert`, the stack trace and the attached exceptions, each line
    /// starting with `indent` and two spaces (a value four).
    pub(super) fn render_body(&self, out: &mut String, indent: &str) {
        for (_, v) in &self.properties {
            if let PropValue::Values(values) = v {
                for (expr, value) in values {
                    out.push_str(&format!("{indent}    {expr} = {value}\n"));
                }
            }
        }
        for line in report_lines(&self.stack, self.omitted) {
            out.push_str(indent);
            out.push_str(&line);
            out.push('\n');
        }
        let deeper = format!("{indent}  ");
        for s in &self.suppressed {
            push_message_line(out, &deeper, "suppressed: ", s);
            s.render_body(out, &deeper);
        }
        if let Some(i) = &self.inner {
            push_message_line(out, &deeper, "caused by: ", i);
            i.render_body(out, &deeper);
        }
        if self.more_nested {
            out.push_str(&deeper);
            out.push_str("... (more nested exceptions omitted)\n");
        }
    }

    /// JSON (`puy.exception/1`; one line, no trailing newline).
    pub fn to_json(&self) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();
        w.field_string("schema", "puy.exception/1");
        self.json_fields(&mut w);
        w.end_object();
        w.finish()
    }

    /// The JSON object of `puy.exception/1` without `schema` (one line): the value of a field of
    /// a record of the log (`docs/design/logging.md` 5.2).
    pub(super) fn to_json_object(&self) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();
        self.json_fields(&mut w);
        w.end_object();
        w.finish()
    }

    /// JSON of an exception that left a `finally` block during `Halt`: `puy.exception/1` with
    /// `"halt": true` (one line, no trailing newline).
    pub fn to_halt_json(&self) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();
        w.field_string("schema", "puy.exception/1");
        w.field_bool("halt", true);
        self.json_fields(&mut w);
        w.end_object();
        w.finish()
    }

    fn json_fields(&self, w: &mut JsonWriter) {
        w.field_string("class", &self.class);
        w.field_string("message", &self.message);
        stack_json(w, &self.stack);
        w.field_number("omitted", self.omitted);
        w.field_object("properties");
        for (k, v) in &self.properties {
            match v {
                PropValue::Str(s) => w.field_string(k, s),
                PropValue::Int(n) => w.field_number(k, n),
                PropValue::Values(values) => {
                    w.field_array(k);
                    for (expr, value) in values {
                        w.begin_object();
                        w.field_string("expr", expr);
                        w.field_string("value", value);
                        w.end_object();
                    }
                    w.end_array().end_field()
                }
            };
        }
        w.end_object().end_field();
        w.field_array("suppressed");
        for s in &self.suppressed {
            w.begin_object();
            s.json_fields(w);
            w.end_object();
        }
        w.end_array().end_field();
        match &self.inner {
            Some(i) => {
                w.field_object("inner");
                i.json_fields(w);
                w.end_object().end_field();
            }
            None => {
                w.field_null("inner");
            }
        }
    }
}

/// The `  at …` lines of a stack trace, with the `  ... N more frames` line between the 16
/// innermost and the 16 outermost when frames were omitted (`docs/spec/diagnostics.md` 8).
pub fn trace_lines(stack: &[StackFrame], omitted: usize) -> Vec<String> {
    lines_of(stack, omitted, false)
}

/// [`trace_lines`], the variables of a frame below its line (`docs/spec/exceptions.md` 7.3).
fn report_lines(stack: &[StackFrame], omitted: usize) -> Vec<String> {
    lines_of(stack, omitted, true)
}

fn lines_of(stack: &[StackFrame], omitted: usize, with_vars: bool) -> Vec<String> {
    let mut lines = Vec::with_capacity(stack.len() + 1);
    // The frames before the omitted ones (a boundary line is not a frame)
    let mut inner = if omitted > 0 { 16 } else { usize::MAX };
    for f in stack {
        if let Some(kind) = f.boundary {
            lines.push(format!("  --- {kind} boundary ---"));
            continue;
        }
        if inner == 0 {
            lines.push(format!(
                "  ... {omitted} more frame{}",
                if omitted == 1 { "" } else { "s" }
            ));
        }
        inner = inner.wrapping_sub(1);
        lines.push(format!("  at {} ({}:{})", f.function, f.file, f.line));
        if let Some(v) = f.vars.as_ref().filter(|_| with_vars) {
            for (name, value) in &v.vars {
                lines.push(format!("      {name} = {value}"));
            }
            match v.omitted {
                0 => {}
                1 => lines.push("      ... 1 more variable".into()),
                n => lines.push(format!("      ... {n} more variables")),
            }
        }
    }
    lines
}

/// `indent` + `head` + `Class: Message`, with the lines after the first of a multi-line message
/// indented like the line (`docs/spec/exceptions.md` 7.1).
fn push_message_line(out: &mut String, indent: &str, head: &str, e: &ExceptionReport) {
    out.push_str(indent);
    out.push_str(head);
    out.push_str(&e.class);
    out.push_str(": ");
    let mut lines = e.message.split('\n');
    out.push_str(lines.next().unwrap_or(""));
    for l in lines {
        out.push('\n');
        out.push_str(indent);
        out.push_str(l);
    }
    out.push('\n');
}

/// Total number of leaked blocks.
fn leaked_blocks(leaks: &[(String, u64)]) -> u64 {
    leaks.iter().map(|(_, n)| n).sum()
}

/// The leak report text (`docs/spec/diagnostics.md` 8.1; including the trailing newline). Empty when nothing leaked.
/// `leaks` is `ExitStatus::leaks`: (type name, count) in byte order of the name.
pub fn render_leaks(leaks: &[(String, u64)]) -> String {
    let total = leaked_blocks(leaks);
    if total == 0 {
        return String::new();
    }
    let mut out = if total == 1 {
        "warning: 1 heap block was not freed\n".to_string()
    } else {
        format!("warning: {total} heap blocks were not freed\n")
    };
    for (name, n) in leaks {
        out.push_str(&format!("  {name}: {n}\n"));
    }
    out
}

/// One report of the end of a run, which the runtime writes to standard error.
#[derive(Debug, Clone, Copy)]
pub enum EndReport<'a> {
    /// An uncaught exception (of `<main>`, `<init>` or `<fini>`; `docs/spec/diagnostics.md` 8).
    Exception(&'a ExceptionReport),
    /// An exception that left a `finally` block while `Halt` was unwinding
    /// (`docs/spec/exceptions.md` 7.1).
    HaltException(&'a ExceptionReport),
    /// The tasks that did not finish within the grace period (`docs/spec/tasks.md` 8.3).
    Unfinished(&'a ShutdownReport),
    /// The heap blocks left at the end (`docs/spec/diagnostics.md` 8.1).
    Leaks(&'a [(String, u64)]),
    /// The failure to flush the standard output at the end (`docs/spec/semantics.md` 7.2).
    StdoutError(&'a puy_host::HostError),
}

impl EndReport<'_> {
    /// The text form (with its trailing newline).
    pub fn render(&self) -> String {
        match self {
            EndReport::Exception(r) => r.render(),
            EndReport::HaltException(r) => r.render_halt(),
            EndReport::Unfinished(r) => r.render(),
            EndReport::Leaks(leaks) => render_leaks(leaks),
            EndReport::StdoutError(e) => format!(
                "{}\n",
                crate::diagnostics::render::render_diagnostic(
                    &stdout_error_diagnostic(e),
                    &crate::source::SourceMap::new()
                )
            ),
        }
    }

    /// The JSON form (`--format json`; one line, without the trailing newline).
    pub fn to_json(&self) -> String {
        match self {
            EndReport::Exception(r) => r.to_json(),
            EndReport::HaltException(r) => r.to_halt_json(),
            EndReport::Unfinished(r) => r.to_json(),
            EndReport::Leaks(leaks) => leaks_json(leaks),
            EndReport::StdoutError(e) => crate::diagnostics::json::diagnostics_json(
                &[stdout_error_diagnostic(e)],
                &crate::source::SourceMap::new(),
            ),
        }
    }
}

/// The reports of the end of a run, in the order the runtime writes them (`docs/spec/units.md`
/// 5.4): the program's uncaught exception, the exceptions dropped during `Halt`, the tasks left
/// unfinished, those of `<fini>`, the leak report, then the flush failure. `program` is the
/// first `Finished` (how the program ended), `last` the one after the finishing stage. Shared by
/// every runtime, so that they write the same reports in the same order.
pub fn end_reports<'a>(
    program: &'a super::ExitStatus,
    last: &'a super::ExitStatus,
) -> Vec<EndReport<'a>> {
    let mut out = Vec::new();
    if let super::ExitKind::UncaughtException(report) = &program.kind {
        out.push(EndReport::Exception(report));
    }
    out.extend(program.halt_exceptions.iter().map(EndReport::HaltException));
    if let Some(report) = &program.unfinished {
        out.push(EndReport::Unfinished(report));
    }
    out.extend(last.fini_exceptions.iter().map(EndReport::Exception));
    out.extend(last.halt_exceptions.iter().map(EndReport::HaltException));
    if !last.leaks.is_empty() {
        out.push(EndReport::Leaks(&last.leaks));
    }
    if let Some(e) = program.stdout_error.as_ref().or(last.stdout_error.as_ref()) {
        out.push(EndReport::StdoutError(e));
    }
    out
}

/// The diagnostic of a failure to flush the standard output at the end.
fn stdout_error_diagnostic(e: &puy_host::HostError) -> crate::diagnostics::Diagnostic {
    crate::diagnostics::Diagnostic {
        code: None,
        severity: crate::diagnostics::Severity::Error,
        message: format!("failed to write to stdout: {}", e.message),
        primary: None,
        secondary: Vec::new(),
        notes: Vec::new(),
        fixes: Vec::new(),
        stage: crate::diagnostics::Stage::Driver,
    }
}

/// The leak report JSON (`puy.leaks/1`; one line, no trailing newline).
pub fn leaks_json(leaks: &[(String, u64)]) -> String {
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.leaks/1");
    w.field_number("blocks", leaked_blocks(leaks));
    w.field_array("types");
    for (name, n) in leaks {
        w.begin_object();
        w.field_string("type", name);
        w.field_number("count", *n);
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_text_and_json() {
        let r = ExceptionReport {
            class: "ERangeError".into(),
            class_types: vec![3, 1, 0],
            message: "string index 5 is out of range 1..3".into(),
            stack: vec![
                StackFrame {
                    function: "Hello.Second".into(),
                    file: "src/Hello.pas".into(),
                    line: 9,
                    boundary: None,
                    vars: None,
                },
                StackFrame {
                    function: "Hello.<main>".into(),
                    file: "src/Hello.pas".into(),
                    line: 14,
                    boundary: None,
                    vars: None,
                },
            ],
            omitted: 0,
            properties: Vec::new(),
            suppressed: Vec::new(),
            inner: None,
            more_nested: false,
        };
        assert_eq!(
            r.render(),
            "error: uncaught exception ERangeError: string index 5 is out of range 1..3\n  at Hello.Second (src/Hello.pas:9)\n  at Hello.<main> (src/Hello.pas:14)\n"
        );
        assert_eq!(
            r.to_json(),
            "{\"schema\":\"puy.exception/1\",\"class\":\"ERangeError\",\"message\":\"string index 5 is out of range 1..3\",\"stack\":[{\"function\":\"Hello.Second\",\"file\":\"src/Hello.pas\",\"line\":9},{\"function\":\"Hello.<main>\",\"file\":\"src/Hello.pas\",\"line\":14}],\"omitted\":0,\"properties\":{},\"suppressed\":[],\"inner\":null}"
        );
    }

    // A task boundary is a line of its own in the text and an element `{"boundary": "task"}` in
    // the JSON, and the 32 frames rule does not count it (docs/spec/tasks.md 4).
    #[test]
    fn task_boundary_in_text_and_json() {
        let r = report(
            "EConvertError",
            "bad",
            vec![
                frame("Hello.Parse", 9),
                StackFrame::boundary("task"),
                frame("Hello.<main>", 18),
            ],
        );
        assert_eq!(
            r.render(),
            "error: uncaught exception EConvertError: bad\n  at Hello.Parse (app.pas:9)\n  --- task boundary ---\n  at Hello.<main> (app.pas:18)\n"
        );
        assert!(
            r.to_json().contains(
                "\"stack\":[{\"function\":\"Hello.Parse\",\"file\":\"app.pas\",\"line\":9},{\"boundary\":\"task\"},{\"function\":\"Hello.<main>\""
            ),
            "{}",
            r.to_json()
        );
        // 16 frames before the gap, the boundary among them not counted
        let mut stack: Vec<StackFrame> = (0..5).map(|i| frame("T", i)).collect();
        stack.push(StackFrame::boundary("task"));
        stack.extend((5..32).map(|i| frame("W", i)));
        let lines = trace_lines(&stack, 7);
        assert_eq!(lines[5], "  --- task boundary ---");
        assert_eq!(lines[17], "  ... 7 more frames");
        assert_eq!(lines[18], "  at W (app.pas:16)");
    }

    fn frame(function: &str, line: u32) -> StackFrame {
        StackFrame {
            function: function.into(),
            file: "app.pas".into(),
            line,
            boundary: None,
            vars: None,
        }
    }

    fn report(class: &str, message: &str, stack: Vec<StackFrame>) -> ExceptionReport {
        ExceptionReport {
            class: class.into(),
            class_types: Vec::new(),
            message: message.into(),
            stack,
            omitted: 0,
            properties: Vec::new(),
            suppressed: Vec::new(),
            inner: None,
            more_nested: false,
        }
    }

    #[test]
    // Attached exceptions are listed under the trace, two columns deeper per level, suppressed ones
    // before the cause; a message's later lines take the line's indentation
    // (docs/spec/exceptions.md 7.1). Pascal cannot attach exceptions before `try` (M2-16).
    fn render_attached_exceptions() {
        let mut parse = report("EParseError", "bad input", vec![frame("App.Parse", 9)]);
        parse.more_nested = true;
        let mut top = report("EIOError", "connection reset", vec![frame("App.Close", 20)]);
        top.suppressed.push(parse);
        top.inner = Some(Box::new(report(
            "EConvertError",
            "line one\nline two",
            vec![frame("App.ReadPort", 4)],
        )));
        top.properties.push(("ErrorCode".into(), PropValue::Int(2)));
        assert_eq!(
            top.render(),
            "error: uncaught exception EIOError: connection reset
  at App.Close (app.pas:20)
  suppressed: EParseError: bad input
    at App.Parse (app.pas:9)
    ... (more nested exceptions omitted)
  caused by: EConvertError: line one
  line two
    at App.ReadPort (app.pas:4)
"
        );
        assert_eq!(
            top.to_json(),
            "{\"schema\":\"puy.exception/1\",\"class\":\"EIOError\",\"message\":\"connection reset\",\"stack\":[{\"function\":\"App.Close\",\"file\":\"app.pas\",\"line\":20}],\"omitted\":0,\"properties\":{\"ErrorCode\":2},\"suppressed\":[{\"class\":\"EParseError\",\"message\":\"bad input\",\"stack\":[{\"function\":\"App.Parse\",\"file\":\"app.pas\",\"line\":9}],\"omitted\":0,\"properties\":{},\"suppressed\":[],\"inner\":null}],\"inner\":{\"class\":\"EConvertError\",\"message\":\"line one\\nline two\",\"stack\":[{\"function\":\"App.ReadPort\",\"file\":\"app.pas\",\"line\":4}],\"omitted\":0,\"properties\":{},\"suppressed\":[],\"inner\":null}}"
        );
    }
}

/// A warning the VM gives while the program runs (`docs/spec/tasks.md` chapter 10): a record of
/// the log of the logger `puy.runtime` at the level `Warn` ([`RuntimeWarning::to_record`]),
/// written as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeWarning {
    /// `W0029`.
    pub code: &'static str,
    /// `long-host-operation`.
    pub name: &'static str,
    pub message: String,
    /// The fields the warning adds after `code` and `name`. `task` and `isolate` are not fields
    /// of the record: they are the task and the isolate the record is of.
    pub fields: Vec<(&'static str, WarningField)>,
    /// Innermost first, as an exception's.
    pub stack: Vec<StackFrame>,
    pub omitted: usize,
    /// The exception the warning is about (W0030): shown in place of `stack` and `omitted`.
    pub exception: Option<Box<ExceptionReport>>,
    /// Where the task or the isolate the warning is about was started (W0030, W0031, W0032),
    /// innermost first: shown after the exception, or in place of the stack. A frame without a
    /// file (`file` empty) is a function alone (a release build).
    pub started: Vec<StackFrame>,
    /// What [`RuntimeWarning::started`] is the start of (`task`, `isolate`); `None`: the
    /// warning shows its stack instead (W0029), or its exception alone (W0035).
    pub started_by: Option<&'static str>,
}

/// The value of a field of a [`RuntimeWarning`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarningField {
    Str(Option<String>),
    Int(u64),
}

impl RuntimeWarning {
    /// The record of the warning (`docs/spec/tasks.md` 10): its message, the fields `code`,
    /// `name` and its own, then (JSON only) `exception` and `started`, `exception` alone, or
    /// `stack` and `omitted`;
    /// the text shows those in the trailing lines. The record is of the task and the isolate the
    /// warning names in its fields `task` and `isolate`; without them, of `task` and `isolate`
    /// (where it is written). A warning about an isolate is of that isolate's program task (0),
    /// not of the task that happens to run where it is written.
    pub fn to_record(&self, time: Option<LogTimestamp>, task: u64, isolate: u64) -> LogRecord {
        let mut record = LogRecord {
            time,
            level: LogLevel::Warn,
            logger: RUNTIME_LOGGER.to_string(),
            message: self.message.clone(),
            task,
            isolate,
            fields: vec![
                LogField::new("code", LogValue::Str(self.code.to_string())),
                LogField::new("name", LogValue::Str(self.name.to_string())),
            ],
            trailer: self.trailer(),
        };
        if self.fields.iter().any(|(k, _)| *k == "isolate") {
            record.task = 0;
        }
        for (k, v) in &self.fields {
            match (*k, v) {
                ("task", WarningField::Int(n)) => record.task = *n,
                ("isolate", WarningField::Int(n)) => record.isolate = *n,
                (k, WarningField::Str(Some(s))) => record
                    .fields
                    .push(LogField::new(k, LogValue::Str(s.clone()))),
                (k, WarningField::Str(None)) => {
                    record.fields.push(LogField::new(k, LogValue::Null))
                }
                (k, WarningField::Int(n)) => {
                    record.fields.push(LogField::new(k, LogValue::UInt(*n)))
                }
            }
        }
        if let Some(e) = &self.exception {
            record.fields.push(LogField::new(
                "exception",
                LogValue::Json(e.to_json_object()),
            ));
        }
        if self.started_by.is_some() {
            let mut w = JsonWriter::new();
            started_array(&mut w, &self.started);
            record
                .fields
                .push(LogField::new("started", LogValue::Json(w.finish())));
        } else if self.exception.is_none() {
            let mut w = JsonWriter::new();
            stack_array(&mut w, &self.stack);
            record
                .fields
                .push(LogField::new("stack", LogValue::Json(w.finish())));
            // A part of the stack: in the text, the line of the frames left out
            record.fields.push(LogField::new(
                "omitted",
                LogValue::Json(self.omitted.to_string()),
            ));
        }
        record
    }

    /// The lines after the first in the text: the exception's stack trace and the exceptions
    /// attached to it, then where the task or isolate was started; or the stack trace (each line
    /// ending with a newline).
    fn trailer(&self) -> String {
        let mut out = String::new();
        if let Some(e) = &self.exception {
            e.render_body(&mut out, "");
        }
        let Some(by) = self.started_by else {
            for line in trace_lines(&self.stack, self.omitted) {
                out.push_str(&line);
                out.push('\n');
            }
            return out;
        };
        out.push_str(&format!("  {by} started at:\n"));
        for f in &self.started {
            if f.file.is_empty() {
                out.push_str(&format!("  at {}\n", f.function));
            } else {
                out.push_str(&format!("  at {} ({}:{})\n", f.function, f.file, f.line));
            }
        }
        out
    }
}

/// The tasks that did not finish within the grace period after the program ended
/// (`docs/spec/tasks.md` 8.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownReport {
    /// The grace period in milliseconds.
    pub grace_ms: u64,
    pub tasks: Vec<TaskReport>,
    /// The isolates that had not ended (`docs/spec/isolates.md` 13.6), in the order of their
    /// numbers.
    pub isolates: Vec<IsolateReport>,
}

/// An isolate that did not end within the grace period (`docs/spec/isolates.md` 13.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolateReport {
    /// Its number (`docs/spec/isolates.md` 12.7).
    pub isolate: u64,
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Where it was started, innermost first (a frame without a file: a release build).
    pub started: Vec<StackFrame>,
    /// Its tasks as it last wrote them after it was canceled (`None`: it never did).
    pub tasks: Option<Vec<TaskReport>>,
}

/// `isolate 2`, or `` isolate 2 (`worker`) `` with a name (`docs/spec/isolates.md` 12.7).
pub(super) fn isolate_text(number: u64, name: Option<&str>) -> String {
    match name {
        Some(n) => format!("isolate {number} (`{n}`)"),
        None => format!("isolate {number}"),
    }
}

/// `n things` / `1 thing`.
fn count_text(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// The `started` field of a report: each frame, a frame of a release build without its file
/// and line.
fn started_json(w: &mut JsonWriter, started: &[StackFrame]) {
    w.key("started");
    started_array(w, started);
    w.end_field();
}

/// The frames of where a task or isolate was started, as an array.
fn started_array(w: &mut JsonWriter, started: &[StackFrame]) {
    w.begin_array();
    for f in started {
        w.begin_object();
        w.field_string("function", &f.function);
        if f.file.is_empty() {
            w.field_null("file");
            w.field_null("line");
        } else {
            w.field_string("file", &f.file);
            w.field_number("line", f.line);
        }
        w.end_object();
    }
    w.end_array();
}

/// One task of a report (`puy.shutdown/1`).
fn task_json(w: &mut JsonWriter, t: &TaskReport) {
    w.begin_object();
    w.field_number("task", t.task);
    w.field_string("state", t.state);
    match &t.operation {
        Some(op) => w.field_string("operation", op),
        None => w.field_null("operation"),
    };
    stack_json(w, &t.stack);
    w.field_number("omitted", t.omitted);
    w.end_object();
}

/// A task and what it does (`docs/spec/tasks.md` 9.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskReport {
    /// The task's number (in the order the tasks started; the program task is 0).
    pub task: u64,
    /// `running`, or what it waits for (`Sleep`, `Future`, `Group`, `Host`, …).
    pub state: &'static str,
    /// The host's operation it waits for (`Host`).
    pub operation: Option<String>,
    /// Innermost first, as an exception's.
    pub stack: Vec<StackFrame>,
    pub omitted: usize,
}

impl TaskReport {
    /// `task 3 waiting in Sleep` and the stack trace, each line after `indent` (including the
    /// trailing newline).
    pub fn render(&self, indent: &str) -> String {
        let mut out = format!("{indent}task {}", self.task);
        match (self.state, &self.operation) {
            ("running", _) => out.push_str(" running"),
            (s, Some(op)) => out.push_str(&format!(" waiting in {s} `{op}`")),
            (s, None) => out.push_str(&format!(" waiting in {s}")),
        }
        out.push('\n');
        for line in trace_lines(&self.stack, self.omitted) {
            out.push_str(indent);
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}

/// A period as the reports write it: whole seconds, or milliseconds below a second.
pub(super) fn period_text(ms: u64) -> String {
    if ms >= 1000 {
        format!("{} s", ms / 1000)
    } else {
        format!("{ms} ms")
    }
}

impl ShutdownReport {
    /// Text (including the trailing newline).
    pub fn render(&self) -> String {
        let (n, m) = (self.tasks.len(), self.isolates.len());
        let what = match (n, m) {
            (_, 0) => count_text(n, "task"),
            (0, _) => count_text(m, "isolate"),
            _ => format!("{} and {}", count_text(n, "task"), count_text(m, "isolate")),
        };
        let mut out = format!(
            "error: {what} did not finish within the {} grace period\n",
            period_text(self.grace_ms)
        );
        for t in &self.tasks {
            out.push_str(&t.render("  "));
        }
        for i in &self.isolates {
            out.push_str("  ");
            out.push_str(&isolate_text(i.isolate, i.name.as_deref()));
            match i.started.first() {
                Some(f) if f.file.is_empty() => {
                    out.push_str(&format!(" started at {}", f.function))
                }
                Some(f) => out.push_str(&format!(
                    " started at {} ({}:{})",
                    f.function, f.file, f.line
                )),
                None => {}
            }
            out.push('\n');
            match &i.tasks {
                Some(tasks) => {
                    for t in tasks {
                        out.push_str(&t.render("    "));
                    }
                }
                None => out.push_str("    (no state reported)\n"),
            }
        }
        out
    }

    /// JSON (`puy.shutdown/1`; one line, no trailing newline).
    pub fn to_json(&self) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();
        w.field_string("schema", "puy.shutdown/1");
        w.field_number("grace_ms", self.grace_ms);
        w.field_array("tasks");
        for t in &self.tasks {
            task_json(&mut w, t);
        }
        w.end_array().end_field();
        w.field_array("isolates");
        for i in &self.isolates {
            w.begin_object();
            w.field_number("isolate", i.isolate);
            match &i.name {
                Some(n) => w.field_string("name", n),
                None => w.field_null("name"),
            };
            started_json(&mut w, &i.started);
            match &i.tasks {
                Some(tasks) => {
                    w.field_array("tasks");
                    for t in tasks {
                        task_json(&mut w, t);
                    }
                    w.end_array().end_field();
                }
                None => {
                    w.field_null("tasks");
                }
            }
            w.end_object();
        }
        w.end_array().end_field();
        w.end_object();
        w.finish()
    }
}

/// The `stack` field of a report: its frames, a boundary as `{"boundary": kind}`.
fn stack_json(w: &mut JsonWriter, stack: &[StackFrame]) {
    w.key("stack");
    stack_array(w, stack);
    w.end_field();
}

/// The frames of a stack trace, as an array.
fn stack_array(w: &mut JsonWriter, stack: &[StackFrame]) {
    w.begin_array();
    for f in stack {
        w.begin_object();
        if let Some(kind) = f.boundary {
            w.field_string("boundary", kind);
            w.end_object();
            continue;
        }
        w.field_string("function", &f.function);
        w.field_string("file", &f.file);
        w.field_number("line", f.line);
        if let Some(v) = &f.vars {
            w.field_array("variables");
            for (name, value) in &v.vars {
                w.begin_object();
                w.field_string("name", name);
                w.field_string("value", value);
                w.end_object();
            }
            w.end_array().end_field();
            w.field_number("omitted_variables", v.omitted);
        }
        w.end_object();
    }
    w.end_array();
}
