//! The execution trace (`docs/spec/trace.md`): what a probe that traces writes as the program runs,
//! one record at a time, in text or as `puy.trace/1`. `probe.rs` finds the calls; the VM tells of
//! the tasks, the units and the isolates; the standard library writes records of its own
//! (`CallCtx::trace`; `docs/design/instrumentation.md` 3.7). No I/O: the records go to a
//! [`TraceSink`].

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use puy_ext::{TraceKind, TraceRecord};

use super::refs::{MAX_WATCHED, RefChange};
use crate::bytecode::{self, Function, Module, TypeEntry};
use crate::diagnostics::json::JsonWriter;
use crate::log::{json_field, push_message, text_field};

/// Where the records go.
pub trait TraceSink: Send + Sync + std::fmt::Debug {
    /// The time since the program began.
    fn elapsed(&self) -> Duration;
    /// Writes a record, a line with its end. Called for one record at a time, in the order of
    /// their times, from the threads of the isolates.
    fn write(&self, record: &[u8]);
}

/// The kinds of the records written (`--trace-events`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceEvents {
    /// The calls of the functions and their ends.
    pub calls: bool,
    /// The starts, the ends and the waits of the tasks, and the starts and the ends of isolates.
    pub tasks: bool,
    /// The `initialization` and the `finalization` of the units.
    pub init: bool,
    /// The records of `Puy.Templates`.
    pub template: bool,
}

/// What [`TraceEvents::parse`] takes.
pub const TRACE_EVENTS_EXPECTED: &str =
    "expected `calls`, `tasks`, `init` or `template`, separated by commas";

impl Default for TraceEvents {
    fn default() -> TraceEvents {
        TraceEvents {
            calls: true,
            tasks: true,
            init: true,
            template: true,
        }
    }
}

impl TraceEvents {
    /// None of them (`--trace-refs` alone).
    pub const NONE: TraceEvents = TraceEvents {
        calls: false,
        tasks: false,
        init: false,
        template: false,
    };

    /// The kinds named in `text`, separated by commas.
    pub fn parse(text: &str) -> Option<TraceEvents> {
        let mut events = TraceEvents::NONE;
        for name in text.split(',') {
            match name.trim() {
                "calls" => events.calls = true,
                "tasks" => events.tasks = true,
                "init" => events.init = true,
                "template" => events.template = true,
                _ => return None,
            }
        }
        Some(events)
    }

    fn has(&self, kind: TraceKind) -> bool {
        match kind {
            TraceKind::Template => self.template,
        }
    }
}

impl std::fmt::Display for TraceEvents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = [
            (self.calls, "calls"),
            (self.tasks, "tasks"),
            (self.init, "init"),
            (self.template, "template"),
        ];
        let named: Vec<&str> = names.iter().filter(|n| n.0).map(|n| n.1).collect();
        f.write_str(&named.join(","))
    }
}

/// What is traced, and how it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceOptions {
    /// The units and the functions whose calls are written ([`split_trace_names`]). Empty: those
    /// of the program's own package.
    pub names: Vec<String>,
    pub events: TraceEvents,
    /// The records written before the trace stops. 0: no limit.
    pub limit: u64,
    /// `puy.trace/1` instead of text.
    pub json: bool,
    /// The arguments and the results of the calls are written too, when the module was compiled for
    /// it (`CompileOptions::variable_dump`). Off by default: the values may be secrets.
    pub values: bool,
    /// The classes whose instances have their reference counts written as they change, those of
    /// their descendants too ([`split_trace_names`]).
    pub refs: Vec<String>,
}

impl TraceOptions {
    /// Whether some record has values, which the module has to be compiled for.
    pub fn needs_variables(&self) -> bool {
        self.values && self.events.calls
    }
}

/// The records written without `--trace-limit`.
pub const DEFAULT_TRACE_LIMIT: u64 = 100_000;

impl Default for TraceOptions {
    fn default() -> TraceOptions {
        TraceOptions {
            names: Vec::new(),
            events: TraceEvents::default(),
            limit: DEFAULT_TRACE_LIMIT,
            json: false,
            values: false,
            refs: Vec::new(),
        }
    }
}

/// The names in `text`, separated by the commas outside `<…>`. `None`: one is empty.
pub fn split_trace_names(text: &str) -> Option<Vec<String>> {
    let mut depth = 0usize;
    let mut names = vec![String::new()];
    for c in text.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ => {}
        }
        match names.last_mut() {
            Some(name) if c != ',' || depth > 0 => name.push(c),
            _ => names.push(String::new()),
        }
    }
    let names: Vec<String> = names.iter().map(|n| n.trim().to_string()).collect();
    names.iter().all(|n| !n.is_empty()).then_some(names)
}

/// Whether `name` is as `pattern` says, in which each `*` stands for any text. Both in lower case.
fn matches(pattern: &str, name: &str) -> bool {
    let Some((first, rest)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut name) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or_default();
    for part in parts {
        match name.find(part) {
            Some(at) => name = &name[at + part.len()..],
            None => return false,
        }
    }
    name.ends_with(last)
}

/// The name of the unit `f` belongs to: the one of its file, or, in an included file, the longest
/// name of a unit its own starts with.
fn unit_of<'a>(module: &'a Module, f: &Function) -> &'a str {
    if let Some(unit) = module.units.get(f.file as usize) {
        return &unit.name;
    }
    let units = module.units.iter().map(|u| u.name.as_str());
    units
        .filter(|u| {
            f.name
                .strip_prefix(*u)
                .is_some_and(|rest| rest.starts_with('.'))
        })
        .max_by_key(|u| u.len())
        .unwrap_or_default()
}

/// The test an isolate runs (`puy test`).
#[derive(Debug, Clone)]
struct TracedTest {
    name: String,
    /// The number of the worker that runs it, when more than one do.
    worker: Option<usize>,
}

/// The trace of one run of the program or of one test: what its isolates share.
#[derive(Debug, Clone)]
pub(super) struct TraceRun {
    trace: Arc<Trace>,
    test: Option<Arc<TracedTest>>,
}

#[derive(Debug)]
struct Trace {
    module: Arc<Module>,
    options: TraceOptions,
    /// Whether the calls of each function are written, by its index.
    traced: Box<[bool]>,
    /// The names of the options no function is of.
    unmatched: Vec<String>,
    /// The classes of `TraceOptions::refs`, by type index. `None`: none was asked for.
    watched: Option<Arc<[bool]>>,
    /// The names of `TraceOptions::refs` no class is of.
    unmatched_classes: Vec<String>,
    sink: Arc<dyn TraceSink>,
    /// The records written. Held while one is, so that they come in the order of their times.
    written: Mutex<u64>,
    /// The limit was reached.
    stopped: AtomicBool,
}

/// The types of `module` by type index, with whether each is the VM's built-in type.
fn types_of(module: &Module) -> impl Iterator<Item = (bool, &TypeEntry)> {
    let builtin = bytecode::builtin_types().iter().map(|t| (true, t));
    builtin.chain(module.types.iter().map(|t| (false, t)))
}

/// The full name of a type of [`types_of`] (`docs/spec/rtti.md` 2.4).
fn full_name((builtin, t): (bool, &TypeEntry)) -> String {
    if builtin {
        format!("System.{}", t.name)
    } else {
        t.name.clone()
    }
}

/// The classes of `module` that `names` are of and their descendants, by type index (the VM's
/// built-in types first), and the names no class is of.
fn watched_classes(module: &Module, names: &[String]) -> (Option<Arc<[bool]>>, Vec<String>) {
    if names.is_empty() {
        return (None, Vec::new());
    }
    let types: Vec<_> = types_of(module).map(|(_, t)| t).collect();
    let classes: Vec<(usize, String)> = types_of(module)
        .enumerate()
        .filter(|(_, (_, t))| t.kind == bytecode::TYPE_CLASS)
        .map(|(k, t)| (k, full_name(t).to_lowercase()))
        .collect();
    let mut watched = vec![false; types.len()];
    let mut unmatched = Vec::new();
    for name in names {
        let pattern = name.to_lowercase();
        let mut found = false;
        for (k, class) in &classes {
            if matches(&pattern, class) {
                found = true;
                watched[*k] = true;
            }
        }
        if !found {
            unmatched.push(name.clone());
        }
    }
    let with_descendants = (0..types.len()).map(|i| {
        let mut ancestors =
            std::iter::successors(Some(i), |&k| types[k].parent.map(|p| p as usize));
        ancestors.any(|k| watched[k])
    });
    (Some(with_descendants.collect()), unmatched)
}

impl TraceRun {
    pub(super) fn new(
        module: &Arc<Module>,
        options: TraceOptions,
        sink: Arc<dyn TraceSink>,
    ) -> TraceRun {
        let patterns: Vec<String> = options.names.iter().map(|n| n.to_lowercase()).collect();
        let mut found = vec![false; patterns.len()];
        let traced = module.funcs.iter().map(|f| {
            if !options.events.calls {
                return false;
            }
            if patterns.is_empty() {
                // Not the routines the compiler makes to run the tests, whose names the records have
                let generated = f.name.contains(".<test:") || f.name.contains(".<bench:");
                return !generated && module.package_of(f) == 0;
            }
            let (name, unit) = (f.name.to_lowercase(), unit_of(module, f).to_lowercase());
            let mut traced = false;
            for (pattern, found) in patterns.iter().zip(&mut found) {
                if matches(pattern, &name) || matches(pattern, &unit) {
                    *found = true;
                    traced = true;
                }
            }
            traced
        });
        let traced = traced.collect();
        let names = options.names.iter().zip(&found);
        let unmatched = names.filter(|(_, found)| !**found).map(|(n, _)| n.clone());
        let (watched, unmatched_classes) = watched_classes(module, &options.refs);
        TraceRun {
            trace: Arc::new(Trace {
                module: Arc::clone(module),
                traced,
                unmatched: unmatched.collect(),
                watched,
                unmatched_classes,
                options,
                sink,
                written: Mutex::new(0),
                stopped: AtomicBool::new(false),
            }),
            test: None,
        }
    }

    pub(super) fn for_test(&self, name: &str, worker: Option<usize>) -> TraceRun {
        TraceRun {
            trace: Arc::clone(&self.trace),
            test: Some(Arc::new(TracedTest {
                name: name.to_string(),
                worker,
            })),
        }
    }

    pub(super) fn unmatched(&self) -> &[String] {
        // The names are of functions: nothing is looked for without their calls
        if self.trace.options.events.calls {
            &self.trace.unmatched
        } else {
            &[]
        }
    }

    pub(super) fn unmatched_classes(&self) -> &[String] {
        &self.trace.unmatched_classes
    }

    pub(super) fn lacks_values(&self) -> bool {
        self.trace.options.needs_variables() && self.trace.module.vars.is_none()
    }
}

/// The function `func` at the line `line`.
type Place = (u32, u32);

/// What a record tells.
enum Event<'a> {
    Enter {
        func: u32,
        /// The names and the values of the arguments, when the values are written.
        args: Option<&'a [(String, String)]>,
    },
    Leave {
        func: u32,
        took: Duration,
        raised: Option<&'a str>,
        /// The value of `Result`, when the values are written.
        result: Option<&'a str>,
    },
    /// Started at the place, if a routine did.
    TaskStart(Option<Place>),
    TaskEnd(Duration),
    Wait(Option<Place>),
    Resume(Duration),
    IsolateStart(Option<&'a str>),
    IsolateEnd(Duration),
    Unit {
        /// `init` or `fini`.
        event: &'static str,
        unit: &'a str,
        took: Duration,
        raised: Option<&'a str>,
    },
    Refs(&'a RefChange<'a>),
    /// So many instances were not watched.
    RefsSkipped(u64),
    Other(&'a TraceRecord),
    Limit(u64),
}

impl Event<'_> {
    fn name(&self) -> &'static str {
        match self {
            Event::Enter { .. } => "enter",
            Event::Leave { .. } => "leave",
            Event::TaskStart(_) => "task_start",
            Event::TaskEnd(_) => "task_end",
            Event::Wait(_) => "wait",
            Event::Resume(_) => "resume",
            Event::IsolateStart(_) => "isolate_start",
            Event::IsolateEnd(_) => "isolate_end",
            Event::Unit { event, .. } => event,
            Event::Refs(_) => "refs",
            Event::RefsSkipped(_) => "refs_skipped",
            Event::Other(r) => r.kind.name(),
            Event::Limit(_) => "limit",
        }
    }
}

/// The depth the text is indented to. Below it the line has the depth as a number: a deep recursion
/// would otherwise write as much as the square of its depth.
const MAX_INDENT: usize = 32;

/// Milliseconds with three digits after the point.
fn ms(d: Duration) -> String {
    let us = d.as_micros();
    format!("{}.{:03}", us / 1000, us % 1000)
}

/// Who writes a record: the task, how many traced calls it is in, and its isolate.
#[derive(Clone, Copy)]
struct Writer {
    isolate: u64,
    task: u64,
    depth: usize,
}

impl TraceRun {
    /// Whether nothing is written any more.
    fn is_stopped(&self) -> bool {
        self.trace.stopped.load(Ordering::Relaxed)
    }

    /// Writes the record `event` makes of the time it is written at, and gives back that time.
    fn write<'a>(&self, writer: Writer, event: impl FnOnce(Duration) -> Event<'a>) -> Duration {
        let trace = &self.trace;
        let mut written = trace.written.lock().unwrap_or_else(|e| e.into_inner());
        let now = trace.sink.elapsed();
        if self.is_stopped() {
            return now;
        }
        let limit = trace.options.limit;
        let event = if limit > 0 && *written == limit {
            trace.stopped.store(true, Ordering::Relaxed);
            Event::Limit(limit)
        } else {
            *written += 1;
            event(now)
        };
        let mut record = if trace.options.json {
            self.json(writer, now, &event)
        } else {
            self.text(writer, now, &event)
        };
        record.push('\n');
        trace.sink.write(record.as_bytes());
        now
    }

    /// The name, the file and the line of `place`.
    fn shown(&self, (func, line): Place) -> (&str, &str, u32) {
        let f = &self.trace.module.funcs[func as usize];
        let file = self.trace.module.file_path(f.file).unwrap_or_default();
        (&f.name, file, line)
    }

    /// Where the code of `func` begins: at the call, if it begins with an inlined one.
    fn start_of(&self, func: u32) -> Place {
        let f = &self.trace.module.funcs[func as usize];
        let inlined = f.inline_chain(0).last().map(|&k| f.inlines[k].line);
        (func, inlined.unwrap_or_else(|| f.line_at(0)))
    }

    fn text(&self, w: Writer, now: Duration, event: &Event<'_>) -> String {
        let mut out = String::new();
        self.write_text(&mut out, w, now, event)
            .expect("writing to a String does not fail");
        out
    }

    fn write_text(
        &self,
        out: &mut String,
        w: Writer,
        now: Duration,
        event: &Event<'_>,
    ) -> std::fmt::Result {
        write!(out, "+{}ms  ", ms(now))?;
        if let Event::Limit(n) = event {
            let s = if *n == 1 { "" } else { "s" };
            return write!(out, "the trace stops after {n} record{s} (`--trace-limit`)");
        }
        let mut who = Vec::new();
        if let Some(test) = &self.test {
            who.extend(test.worker.map(|n| format!("#{n}")));
            who.push(test.name.clone());
        }
        if w.isolate != 0 {
            who.push(format!("isolate {}", w.isolate));
        }
        if w.task != 0 {
            who.push(format!("task {}", w.task));
        }
        if who.is_empty() {
            who.push("main".into());
        }
        write!(out, "{}  ", who.join(" "))?;
        for _ in 0..w.depth.min(MAX_INDENT) {
            out.push_str("  ");
        }
        if w.depth > MAX_INDENT {
            write!(out, "[{}] ", w.depth)?;
        }
        let raised_text = |raised: &Option<&str>| match raised {
            Some(class) => format!(" (raised {class})"),
            None => String::new(),
        };
        match event {
            Event::Enter { func, args } => {
                let (name, file, line) = self.shown(self.start_of(*func));
                write!(out, "enter {name} ({file}:{line})")?;
                for (i, (name, value)) in args.unwrap_or_default().iter().enumerate() {
                    let sep = if i == 0 { "" } else { "," };
                    write!(out, "{sep} {name} = {value}")?;
                }
                Ok(())
            }
            Event::Leave {
                func,
                took,
                raised,
                result,
            } => {
                let name = &self.trace.module.funcs[*func as usize].name;
                write!(out, "leave {name} {}ms{}", ms(*took), raised_text(raised))?;
                match result {
                    Some(value) => write!(out, " Result = {value}"),
                    None => Ok(()),
                }
            }
            Event::TaskStart(place) | Event::Wait(place) => {
                let (what, by) = match event {
                    Event::Wait(_) => ("wait", ""),
                    _ => ("start", " by"),
                };
                out.push_str(what);
                match place.map(|p| self.shown(p)) {
                    Some((name, file, line)) => write!(out, "{by} {name} ({file}:{line})"),
                    None => Ok(()),
                }
            }
            Event::TaskEnd(took) | Event::IsolateEnd(took) => write!(out, "end {}ms", ms(*took)),
            Event::Resume(took) => write!(out, "resume {}ms", ms(*took)),
            Event::IsolateStart(name) => {
                out.push_str("start");
                if let Some(name) = name {
                    out.push(' ');
                    push_message(out, name);
                }
                Ok(())
            }
            Event::Unit {
                event,
                unit,
                took,
                raised,
            } => write!(out, "{event} {unit} {}ms{}", ms(*took), raised_text(raised)),
            Event::Refs(r) => {
                write!(out, "refs {}", r.object)?;
                if let Some(from) = r.from {
                    write!(out, " {from} ->")?;
                }
                if let Some(to) = r.to {
                    write!(out, " {to}")?;
                }
                if let Some(state) = r.state {
                    write!(out, " {}", state.name())?;
                }
                match r.place.map(|p| self.shown(p)) {
                    Some((name, file, line)) => write!(out, " at {name} ({file}:{line})"),
                    None if r.ending => write!(out, " at the end"),
                    None => Ok(()),
                }
            }
            Event::RefsSkipped(n) => {
                let s = if *n == 1 { " was" } else { "s were" };
                write!(
                    out,
                    "refs {n} more instance{s} not watched ({MAX_WATCHED} at a time)"
                )
            }
            Event::Other(r) => {
                write!(out, "{}: ", r.kind.name())?;
                push_message(out, &r.message);
                for f in super::ext_log::fields_of(r.fields.clone()) {
                    text_field(out, "", &f);
                }
                if !r.file.is_empty() {
                    write!(out, " ({}", r.file)?;
                    for n in [r.line, r.column].into_iter().take_while(|&n| n > 0) {
                        write!(out, ":{n}")?;
                    }
                    out.push(')');
                }
                Ok(())
            }
            Event::Limit(_) => Ok(()),
        }
    }

    fn json(&self, who: Writer, now: Duration, event: &Event<'_>) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();
        w.field_string("schema", "puy.trace/1");
        w.field_number("time_ms", ms(now));
        w.field_string("event", event.name());
        if let Event::Limit(n) = event {
            w.field_number("limit", n);
            w.end_object();
            return w.finish();
        }
        if let Some(test) = &self.test {
            w.field_string("test", &test.name);
            if let Some(n) = test.worker {
                w.field_number("worker", n);
            }
        }
        w.field_number("isolate", who.isolate);
        w.field_number("task", who.task);
        let place = |w: &mut JsonWriter, place: Place| {
            let (name, file, line) = self.shown(place);
            w.field_string("function", name);
            w.field_string("file", file);
            w.field_number("line", line);
        };
        let ended = |w: &mut JsonWriter, took: &Duration, raised: &Option<&str>| {
            w.field_number("ms", ms(*took));
            if let Some(class) = raised {
                w.field_string("raised", class);
            }
        };
        match event {
            Event::Enter { func, args } => {
                w.field_number("depth", who.depth);
                place(&mut w, self.start_of(*func));
                if let Some(args) = args {
                    w.field_array("args");
                    for (name, value) in *args {
                        w.begin_object();
                        w.field_string("name", name);
                        w.field_string("value", value);
                        w.end_object();
                    }
                    w.end_array().end_field();
                }
            }
            Event::Leave {
                func,
                took,
                raised,
                result,
            } => {
                w.field_number("depth", who.depth);
                w.field_string("function", &self.trace.module.funcs[*func as usize].name);
                ended(&mut w, took, raised);
                if let Some(value) = result {
                    w.field_string("result", value);
                }
            }
            Event::TaskStart(at) | Event::Wait(at) => {
                if let Some(at) = at {
                    place(&mut w, *at);
                }
            }
            Event::TaskEnd(took) | Event::IsolateEnd(took) | Event::Resume(took) => {
                ended(&mut w, took, &None);
            }
            Event::IsolateStart(name) => {
                if let Some(name) = name {
                    w.field_string("name", name);
                }
            }
            Event::Unit {
                unit, took, raised, ..
            } => {
                w.field_string("unit", unit);
                ended(&mut w, took, raised);
            }
            Event::Refs(r) => {
                w.field_string("object", r.object);
                let class = types_of(&self.trace.module).nth(r.class as usize);
                w.field_string("class", &class.map(full_name).unwrap_or_default());
                for (key, n) in [("from", r.from), ("to", r.to)] {
                    if let Some(n) = n {
                        w.field_number(key, n);
                    }
                }
                if let Some(state) = r.state {
                    w.field_string("state", state.name());
                }
                if let Some(at) = r.place {
                    place(&mut w, at);
                }
            }
            Event::RefsSkipped(n) => {
                w.field_number("count", n);
            }
            Event::Other(r) => {
                w.field_string("msg", &r.message);
                if !r.file.is_empty() {
                    w.field_string("file", &r.file);
                    for (key, n) in [("line", r.line), ("column", r.column)] {
                        if n > 0 {
                            w.field_number(key, n);
                        }
                    }
                }
                w.field_object("fields");
                for f in super::ext_log::fields_of(r.fields.clone()) {
                    json_field(&mut w, &f.key, &f.value);
                }
                w.end_object().end_field();
            }
            Event::Limit(_) => {}
        }
        w.end_object();
        w.finish()
    }
}

/// A traced call that has not ended.
struct Open {
    /// The number of frames below the one it runs in.
    frame: usize,
    /// The entry of the inline table it is, or `None` for the function of the frame.
    inline: Option<u32>,
    func: u32,
    since: Duration,
    /// The value it is about to return, when the values are written.
    result: Option<String>,
}

/// The trace of one isolate.
pub(super) struct Tracing {
    run: TraceRun,
    isolate: u64,
    /// When the isolate started, for one the program started.
    started: Option<Duration>,
    /// The serial number of the running task.
    task: u64,
    /// The traced calls the running task is in, outermost first.
    open: Vec<Open>,
    /// `open` of the tasks that do not run.
    parked: HashMap<u64, Vec<Open>>,
    /// When the tasks started, by their serial numbers.
    tasks: HashMap<u64, Duration>,
    /// When the tasks that wait started to.
    waits: HashMap<u64, Duration>,
    /// When the `<init>` or `<fini>` that runs started.
    unit: Option<Duration>,
}

impl Tracing {
    pub(super) fn new(run: &TraceRun) -> Tracing {
        Tracing {
            run: run.clone(),
            isolate: 0,
            started: None,
            task: 0,
            open: Vec::new(),
            parked: HashMap::new(),
            tasks: HashMap::new(),
            waits: HashMap::new(),
            unit: None,
        }
    }

    /// Whether the probe has to look at the code that runs.
    pub(super) fn watches_code(&self) -> bool {
        let trace = &self.run.trace;
        (trace.options.events.calls || trace.watched.is_some()) && !self.run.is_stopped()
    }

    /// The classes whose reference counts are followed, by type index, if any were asked for.
    pub(super) fn watched_classes(&self) -> Option<Arc<[bool]>> {
        self.run.trace.watched.clone()
    }

    /// Whether the values are written: only of the calls that are not inlined, as they are in a
    /// module compiled for it.
    pub(super) fn shows_values(&self) -> bool {
        let trace = &self.run.trace;
        trace.options.needs_variables() && trace.module.vars.is_some()
    }

    pub(super) fn watches_tasks(&self) -> bool {
        self.run.trace.options.events.tasks && !self.run.is_stopped()
    }

    pub(super) fn enabled(&self, kind: TraceKind) -> bool {
        self.run.trace.options.events.has(kind) && !self.run.is_stopped()
    }

    /// The running task, in the calls it is in.
    fn writer(&self) -> Writer {
        Writer {
            isolate: self.isolate,
            task: self.task,
            depth: self.open.len(),
        }
    }

    pub(super) fn write(&self, record: &TraceRecord) {
        if self.enabled(record.kind) {
            self.run.write(self.writer(), |_| Event::Other(record));
        }
    }

    // ---- The reference counts ----

    pub(super) fn refs(&self, change: &RefChange<'_>) {
        self.run.write(self.writer(), |_| Event::Refs(change));
    }

    pub(super) fn refs_skipped(&self, count: u64) {
        self.run.write(self.writer(), |_| Event::RefsSkipped(count));
    }

    // ---- The calls ----

    /// A call of `func` begins, in the frame above `frame` others, with the arguments `args` gives
    /// (`None`: the values are not written).
    pub(super) fn enter(
        &mut self,
        frame: usize,
        inline: Option<u32>,
        func: u32,
        args: impl FnOnce() -> Option<Vec<(String, String)>>,
    ) {
        if self.run.trace.traced[func as usize] {
            let args = args();
            let args = args.as_deref();
            let enter = |_| Event::Enter { func, args };
            let since = self.run.write(self.writer(), enter);
            self.open.push(Open {
                frame,
                inline,
                func,
                since,
                result: None,
            });
        }
    }

    /// The function of the frame above `frame` others is about to return what `result` gives.
    pub(super) fn returning(&mut self, frame: usize, result: impl FnOnce() -> Option<String>) {
        if let Some(call) = self.open.last_mut().filter(|c| c.frame == frame) {
            call.result = result();
        }
    }

    /// The last call ended, by an exception of the class `raised` if any.
    fn leave(&mut self, raised: Option<&str>) {
        if let Some(call) = self.open.pop() {
            self.run.write(self.writer(), |now| Event::Leave {
                func: call.func,
                took: now.saturating_sub(call.since),
                raised,
                result: call.result.as_deref().filter(|_| raised.is_none()),
            });
        }
    }

    /// Only the `frames` outermost frames are left.
    pub(super) fn left_frames(&mut self, frames: usize, raised: Option<&str>) {
        while self.open.last().is_some_and(|c| c.frame >= frames) {
            self.leave(raised);
        }
    }

    /// The code above `frame` others is out of the inlined calls that are not `around` it.
    pub(super) fn left_inlined(&mut self, frame: usize, around: &[usize], raised: Option<&str>) {
        while self.open.last().is_some_and(|c| {
            c.frame == frame && c.inline.is_some_and(|k| !around.contains(&(k as usize)))
        }) {
            self.leave(raised);
        }
    }

    /// The task numbered `serial` runs. `ended`: the one that ran is over.
    pub(super) fn switch(&mut self, serial: u64, ended: bool) {
        let next = self.parked.remove(&serial).unwrap_or_default();
        let prev = std::mem::replace(&mut self.open, next);
        if !ended {
            self.parked.insert(self.task, prev);
        }
        self.task = serial;
    }

    // ---- The tasks and the isolates ----

    /// The running task started the one numbered `serial` at `place`.
    pub(super) fn task_started(&mut self, serial: u64, place: Option<Place>) {
        let writer = Writer {
            isolate: self.isolate,
            task: serial,
            depth: 0,
        };
        let now = self.run.write(writer, |_| Event::TaskStart(place));
        self.tasks.insert(serial, now);
    }

    /// The running task is over.
    pub(super) fn task_ended(&mut self) {
        if let Some(since) = self.tasks.remove(&self.task) {
            let took = |now: Duration| Event::TaskEnd(now.saturating_sub(since));
            self.run.write(self.writer(), took);
        }
    }

    /// The running task waits from now on, at `place`.
    pub(super) fn wait_began(&mut self, place: Option<Place>) {
        let now = self.run.write(self.writer(), |_| Event::Wait(place));
        self.waits.insert(self.task, now);
    }

    /// The running task goes on: the wait it was in, if any, is over.
    pub(super) fn wait_over(&mut self) {
        if let Some(since) = self.waits.remove(&self.task) {
            let took = |now: Duration| Event::Resume(now.saturating_sub(since));
            self.run.write(self.writer(), took);
        }
    }

    /// The isolate is one the program started, numbered `number`.
    pub(super) fn isolate_started(&mut self, number: u64, name: Option<&str>) {
        self.isolate = number;
        if self.watches_tasks() {
            let now = self.run.write(self.writer(), |_| Event::IsolateStart(name));
            self.started = Some(now);
        }
    }

    pub(super) fn isolate_ended(&mut self) {
        if let Some(since) = self.started.take() {
            let writer = Writer {
                isolate: self.isolate,
                task: 0,
                depth: 0,
            };
            let took = |now: Duration| Event::IsolateEnd(now.saturating_sub(since));
            self.run.write(writer, took);
        }
    }

    // ---- The units ----

    /// The `<init>` or the `<fini>` of a unit runs from now on.
    pub(super) fn unit_began(&mut self) {
        if self.run.trace.options.events.init {
            self.unit = Some(self.run.trace.sink.elapsed());
        }
    }

    /// The `<init>` or the `<fini>` (`event`) of the unit with the index `unit` is over.
    pub(super) fn unit_ended(&mut self, event: &'static str, unit: usize, raised: Option<&str>) {
        if let Some(since) = self.unit.take() {
            let unit = &self.run.trace.module.units[unit].name;
            self.run.write(self.writer(), |now| Event::Unit {
                event,
                unit,
                took: now.saturating_sub(since),
                raised,
            });
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{compiled, run_module};
    use super::super::{HashSeed, Isolate, IsolateConfig, ProbeTotals, RunOutcome, VerifiedModule};
    use super::*;
    use crate::driver::{CompileOptions, test_options};
    use puy_host::HostSet;
    use puy_stdlib::{File, Text};

    /// Keeps the records. Each look at its clock takes a millisecond.
    #[derive(Debug, Default)]
    pub(in crate::vm) struct Kept(Mutex<(u64, String)>);

    impl TraceSink for Kept {
        fn elapsed(&self) -> Duration {
            let mut kept = self.0.lock().unwrap();
            kept.0 += 1;
            Duration::from_millis(kept.0)
        }

        fn write(&self, record: &[u8]) {
            let text = std::str::from_utf8(record).expect("UTF-8");
            self.0.lock().unwrap().1.push_str(text);
        }
    }

    /// The options that write the records of `events`.
    pub(in crate::vm) fn only(events: &str) -> TraceOptions {
        TraceOptions {
            events: TraceEvents::parse(events).expect("kinds"),
            ..TraceOptions::default()
        }
    }

    /// The trace of the program `src`, compiled with `compile`.
    fn trace_with(src: &str, options: TraceOptions, compile: &CompileOptions) -> String {
        let module = VerifiedModule::new(compiled(src, compile, &[])).expect("verified");
        let kept = Arc::new(Kept::default());
        let totals = ProbeTotals::trace(&module, options, kept.clone());
        let config = IsolateConfig {
            hash_seed: HashSeed::Fixed(0),
            extensions: compile.extensions.clone(),
            probe: Some(totals),
            ..Default::default()
        };
        run_module(Arc::clone(&module.0), "", &[], config);
        let kept = kept.0.lock().unwrap();
        kept.1.clone()
    }

    /// The trace of the program `src`, the same with the calls inlined or not.
    fn trace(src: &str, options: TraceOptions) -> String {
        let [inlined, whole] = [false, true].map(|variable_dump| {
            let compile = CompileOptions {
                variable_dump,
                ..test_options()
            };
            trace_with(src, options.clone(), &compile)
        });
        assert_eq!(inlined, whole, "inlined, and not");
        inlined
    }

    /// The trace of the program `src`, which may use the extension `ext`, with its finishing stage;
    /// the same with the calls inlined or not.
    pub(in crate::vm) fn finished_trace(
        src: &str,
        options: TraceOptions,
        ext: &'static puy_ext::Extension,
    ) -> String {
        let [inlined, whole] = [false, true].map(|variable_dump| {
            let compile = CompileOptions {
                variable_dump,
                extensions: test_options().extensions.with(ext),
                ..test_options()
            };
            let module = VerifiedModule::new(compiled(src, &compile, &[])).expect("verified");
            let kept = Arc::new(Kept::default());
            let config = IsolateConfig {
                hash_seed: HashSeed::Fixed(0),
                extensions: compile.extensions,
                probe: Some(ProbeTotals::trace(&module, options.clone(), kept.clone())),
                ..Default::default()
            };
            let mut iso = Isolate::from_verified(&module, HostSet::empty(), config).expect("made");
            iso.start_main(vec!["t.pas".into()]).expect("started");
            for _ in 0..2 {
                assert!(matches!(iso.run(100_000), RunOutcome::Finished(_)));
                iso.finish();
            }
            let kept = kept.0.lock().unwrap();
            kept.1.clone()
        });
        assert_eq!(inlined, whole, "inlined, and not");
        inlined
    }

    // The calls are written as they nest, with the time each took. An exception ends those it
    // leaves, up to its handler, in the frame of its handler too (`Check` is inlined).
    #[test]
    fn calls_nest_and_tell_what_raised() {
        let src = "program T;
uses System.SysUtils;
var N: Integer;
procedure Check(X: Integer);
begin
  N := 100 div X;
end;
procedure Outer(X: Integer);
begin
  Check(X);
  Check(X - 1);
end;
begin
  Outer(2);
  try
    Outer(1);
  except
    Inc(N);
  end;
  try
    Check(0);
  except
    Inc(N);
  end;
end.";
        let expected = "\
+1.000ms  main  enter T.<main> (t.pas:14)
+2.000ms  main    enter T.Outer (t.pas:10)
+3.000ms  main      enter T.Check (t.pas:6)
+4.000ms  main      leave T.Check 1.000ms
+5.000ms  main      enter T.Check (t.pas:6)
+6.000ms  main      leave T.Check 1.000ms
+7.000ms  main    leave T.Outer 5.000ms
+8.000ms  main    enter T.Outer (t.pas:10)
+9.000ms  main      enter T.Check (t.pas:6)
+10.000ms  main      leave T.Check 1.000ms
+11.000ms  main      enter T.Check (t.pas:6)
+12.000ms  main      leave T.Check 1.000ms (raised EDivByZero)
+13.000ms  main    leave T.Outer 5.000ms (raised EDivByZero)
+14.000ms  main    enter T.Check (t.pas:6)
+15.000ms  main    leave T.Check 1.000ms (raised EDivByZero)
+16.000ms  main  leave T.<main> 15.000ms
";
        assert_eq!(trace(src, only("calls")), expected);
    }

    // A destructor that runs while an exception leaves a routine is a call of its own, and the
    // routines around it still tell of the exception; `finally` runs before the call ends.
    #[test]
    fn destructors_run_while_unwinding() {
        let src = "program T;
uses System.SysUtils;
type
  TNode = class(TRefObject)
    destructor Destroy; override;
  end;
var N: Integer;
destructor TNode.Destroy;
begin
  Inc(N);
end;
procedure Note;
begin
  WriteLn(N);
end;
procedure Inner;
begin
  var X := TNode.Create;
  raise EConvertError.Create('');
end;
procedure Outer;
begin
  try
    Inner;
  finally
    Note;
  end;
end;
begin
  try
    Outer;
  except
  end;
end.";
        let expected = "\
+1.000ms  main  enter T.<main> (t.pas:31)
+2.000ms  main    enter T.Outer (t.pas:24)
+3.000ms  main      enter T.Inner (t.pas:18)
+4.000ms  main      leave T.Inner 1.000ms (raised EConvertError)
+5.000ms  main      enter T.TNode.Destroy (t.pas:8)
+6.000ms  main      leave T.TNode.Destroy 1.000ms
+7.000ms  main      enter T.Note (t.pas:14)
+8.000ms  main      leave T.Note 1.000ms
+9.000ms  main    leave T.Outer 7.000ms (raised EConvertError)
+10.000ms  main  leave T.<main> 9.000ms
";
        assert_eq!(trace(src, only("calls")), expected);
    }

    // Tasks that take turns are each in their own calls, and the waits tell where and how long.
    #[test]
    fn tasks_and_their_waits() {
        let src = "program T;
uses Puy.Tasks;
procedure Work;
begin
  TTask.Yield;
end;
begin
  var F := TTask.Detached(Work);
  F.Wait;
end.";
        let expected = "\
+1.000ms  main  enter T.<main> (t.pas:8)
+2.000ms  task 1  start by T.<main> (t.pas:8)
+3.000ms  main    wait T.<main> (t.pas:9)
+4.000ms  task 1  enter T.Work (t.pas:5)
+5.000ms  task 1    wait T.Work (t.pas:5)
+6.000ms  task 1    resume 1.000ms
+7.000ms  task 1  leave T.Work 3.000ms
+8.000ms  task 1  end 6.000ms
+9.000ms  main    resume 6.000ms
+10.000ms  main  leave T.<main> 9.000ms
";
        assert_eq!(trace(src, only("calls,tasks")), expected);
        // Without the calls the program runs in the plain loop: the same but for them
        let tasks = "\
+1.000ms  task 1  start by T.<main> (t.pas:8)
+2.000ms  main  wait T.<main> (t.pas:9)
+3.000ms  task 1  wait T.Work (t.pas:5)
+4.000ms  task 1  resume 1.000ms
+5.000ms  task 1  end 4.000ms
+6.000ms  main  resume 4.000ms
";
        assert_eq!(trace(src, only("tasks")), tasks);
    }

    // A name is of a unit or of a function, in any case, with `*` for any text; the calls of the
    // standard library are traced when they are named. Those no function is of are told.
    #[test]
    fn names_choose_the_functions() {
        let src = "program T;
uses System.SysUtils;
procedure A;
begin
  Sleep(0);
end;
procedure Ab;
begin
  A;
end;
begin
  Ab;
end.";
        let entered = |names: &str| {
            let options = TraceOptions {
                names: split_trace_names(names).expect("names"),
                ..only("calls")
            };
            let entered = trace(src, options);
            let names = entered.lines().filter_map(|l| {
                let name = l.split("enter ").nth(1)?;
                name.split(' ').next().map(str::to_string)
            });
            names.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(entered("t"), "T.<main> T.Ab T.A");
        assert_eq!(entered("T.a"), "T.A");
        assert_eq!(entered("T.A*"), "T.Ab T.A");
        assert_eq!(
            entered("T.Ab,System.SysUtils.Slee*"),
            "T.Ab System.SysUtils.Sleep"
        );
        assert_eq!(entered("*.Sleep"), "System.SysUtils.Sleep");
        let module = compiled(src, &test_options(), &[]);
        let module = VerifiedModule::new(module).expect("verified");
        let unmatched = |events: &str| {
            let options = TraceOptions {
                names: split_trace_names("T.A,T.B*,Nope").expect("names"),
                ..only(events)
            };
            let totals = ProbeTotals::trace(&module, options, Arc::new(Kept::default()));
            totals.unmatched_trace_names().to_vec()
        };
        assert_eq!(unmatched("calls"), ["T.B*", "Nope"]);
        assert_eq!(unmatched("tasks"), [""; 0]);
    }

    #[test]
    fn names_are_split_outside_type_arguments() {
        let split = |text| split_trace_names(text).map(|n| n.join("|"));
        assert_eq!(split("A, B.C").as_deref(), Some("A|B.C"));
        let generic = "TMap<Integer,string>.Add,X";
        assert_eq!(
            split(generic).as_deref(),
            Some("TMap<Integer,string>.Add|X")
        );
        for text in ["", "A,", ",A", "A,,B"] {
            assert_eq!(split(text), None, "{text}");
        }
    }

    // The trace ends with a line of its own at the limit, and the program goes on.
    #[test]
    fn limit_stops_the_trace() {
        let src = "program T;
var N: Integer;
procedure Work;
begin
  Inc(N);
  if N < 1000 then Work;
end;
begin
  Work;
  if N <> 1000 then Halt(1);
end.";
        let limited = |limit| {
            trace(
                src,
                TraceOptions {
                    limit,
                    ..only("calls")
                },
            )
        };
        let expected = "\
+1.000ms  main  enter T.<main> (t.pas:9)
+2.000ms  main    enter T.Work (t.pas:5)
+3.000ms  the trace stops after 2 records (`--trace-limit`)
";
        assert_eq!(limited(2), expected);
        // As many as the program has, and no limit
        assert_eq!(limited(2002).lines().count(), 2002);
        assert_eq!(limited(0).lines().count(), 2002);
    }

    // A deep recursion is indented to some depth only, and has it as a number from there on.
    #[test]
    fn deep_calls_have_their_depth_as_a_number() {
        let src = "program T;
function Down(N: Integer): Integer;
begin
  if N = 0 then Result := 0 else Result := Down(N - 1) + 1;
end;
begin
  if Down(40000) <> 40000 then Halt(1);
end.";
        let trace = trace(src, only("calls"));
        let entered: Vec<&str> = trace
            .lines()
            .take(40_002)
            .filter_map(|l| l.split_once("  main  ").map(|(_, text)| text))
            .collect();
        assert_eq!(entered.len(), 40_002);
        let at_32 = format!("{}enter T.Down (t.pas:4)", "  ".repeat(32));
        assert_eq!(entered[32], at_32);
        let at_33 = format!("{}[33] enter T.Down (t.pas:4)", "  ".repeat(32));
        assert_eq!(entered[33], at_33);
        assert!(entered[40_001].ends_with("  [40001] enter T.Down (t.pas:4)"));
    }

    // The limit can be reached in a callback, whose loop is the plain one from then on, while the
    // loop that runs its caller still shows the probe every instruction.
    #[test]
    fn limit_in_a_callback() {
        let src = "program T;
uses Again;
var N: Integer;
procedure Small;
begin
  Inc(N);
end;
procedure Work;
begin
  Small;
end;
begin
  Twice(Work);
  for var I := 1 to 100 do
  begin
    Small;
    N := N * 3 mod 1000;
    N := N * 5 mod 1000;
    N := N * 7 mod 1000;
    Small;
  end;
  if N < 0 then Halt(1);
end.";
        let compile = CompileOptions {
            extensions: test_options()
                .extensions
                .with(&super::super::probe::tests::AGAIN),
            ..test_options()
        };
        for limit in 1..8 {
            let options = TraceOptions {
                limit,
                ..only("calls")
            };
            let lines = trace_with(src, options, &compile).lines().count();
            assert_eq!(lines as u64, limit + 1, "{limit}");
        }
    }

    // The units tell how long their `initialization` and `finalization` took, whatever the names
    // are, and what raised.
    #[test]
    fn units_tell_their_time() {
        const fn unit(name: &'static str, files: &'static [File]) -> puy_stdlib::Unit {
            puy_stdlib::Unit {
                name,
                files,
                pieces: &[],
                parts: &[],
            }
        }
        const UNITS: [puy_stdlib::Unit; 2] = [
            unit(
                "U",
                &[File {
                    path: "U.pas",
                    text: Text::Plain(
                        "unit U;
interface
var N: Integer;
implementation
initialization
  Inc(N);
finalization
  Inc(N);
end.",
                    ),
                }],
            ),
            unit(
                "Bad",
                &[File {
                    path: "Bad.pas",
                    text: Text::Plain(
                        "unit Bad;
interface
implementation
uses System.SysUtils, U;
initialization
  raise EConvertError.Create('');
end.",
                    ),
                }],
            ),
        ];
        let run = |src: &str| {
            let module = compiled(src, &test_options(), &UNITS);
            let module = VerifiedModule::new(module).expect("verified");
            let kept = Arc::new(Kept::default());
            let options = TraceOptions {
                names: vec!["Nope".into()],
                ..only("init")
            };
            let config = IsolateConfig {
                hash_seed: HashSeed::Fixed(0),
                extensions: test_options().extensions,
                probe: Some(ProbeTotals::trace(&module, options, kept.clone())),
                ..Default::default()
            };
            let mut iso = Isolate::from_verified(&module, HostSet::empty(), config).expect("made");
            iso.start_main(vec!["t.pas".into()]).expect("started");
            assert!(matches!(iso.run(100_000), RunOutcome::Finished(_)));
            iso.finish();
            assert!(matches!(iso.run(100_000), RunOutcome::Finished(_)));
            let kept = kept.0.lock().unwrap();
            let own = kept.1.lines().filter_map(|l| l.split("ms  main  ").nth(1));
            let own = own.filter(|l| !l.contains("System."));
            own.map(|l| format!("{l}\n")).collect::<String>()
        };
        let good = "program T; uses U; begin end.";
        assert_eq!(run(good), "init U 1.000ms\nfini U 1.000ms\n");
        let fails = "program T; uses Bad; begin end.";
        assert_eq!(
            run(fails),
            "init U 1.000ms\ninit Bad 1.000ms (raised EConvertError)\nfini U 1.000ms\n"
        );
    }

    // `puy.trace/1`: a line of JSON for each record.
    #[test]
    fn json_records() {
        let src = "program T;
uses System.SysUtils, Puy.Tasks;
procedure Work;
begin
  TTask.Yield;
  raise EConvertError.Create('');
end;
begin
  try
    Work;
  except
  end;
end.";
        let options = TraceOptions {
            json: true,
            limit: 5,
            names: vec!["T.Work".into()],
            ..only("calls,tasks")
        };
        let expected = r#"{"schema":"puy.trace/1","time_ms":1.000,"event":"enter","isolate":0,"task":0,"depth":0,"function":"T.Work","file":"t.pas","line":5}
{"schema":"puy.trace/1","time_ms":2.000,"event":"wait","isolate":0,"task":0,"function":"T.Work","file":"t.pas","line":5}
{"schema":"puy.trace/1","time_ms":3.000,"event":"resume","isolate":0,"task":0,"ms":1.000}
{"schema":"puy.trace/1","time_ms":4.000,"event":"leave","isolate":0,"task":0,"depth":0,"function":"T.Work","ms":3.000,"raised":"EConvertError"}
"#;
        assert_eq!(trace(src, options), expected);
    }

    // The unit of the standard library that writes records: only of the kinds asked for, in the
    // calls of its task.
    #[test]
    fn standard_library_writes_records() {
        let src = "program T;
uses Puy.Trace.Native;
begin
  if TraceEnabled('template') then
    WriteTrace('template', 'undefined name', 'a.html', 3, 5, ['name', 'in'], ['x', 'a b']);
  WriteTrace('template', 'no place', '', 0, 0, nil, nil);
end.";
        // Only the units of the standard library can use the unit: here it is an extension like
        // any other
        let mut extensions = crate::ext::ExtensionSet::new();
        for ext in test_options().extensions.iter() {
            if ext.unit == "Puy.Trace.Native" {
                extensions.add(ext);
            } else {
                extensions.add_internal(ext);
            }
        }
        let compile = CompileOptions {
            extensions,
            ..test_options()
        };
        let expected = "\
+1.000ms  main  template: undefined name name=x in=\"a b\" (a.html:3:5)
+2.000ms  main  template: no place
";
        assert_eq!(trace_with(src, only("template"), &compile), expected);
        assert_eq!(trace_with(src, only("tasks"), &compile), "");
        let json = TraceOptions {
            json: true,
            limit: 1,
            ..only("template")
        };
        let expected = r#"{"schema":"puy.trace/1","time_ms":1.000,"event":"template","isolate":0,"task":0,"msg":"undefined name","file":"a.html","line":3,"column":5,"fields":{"name":"x","in":"a b"}}
{"schema":"puy.trace/1","time_ms":2.000,"event":"limit","limit":1}
"#;
        assert_eq!(trace_with(src, json, &compile), expected);
    }

    #[test]
    fn stars_stand_for_any_text() {
        for (pattern, name, expected) in [
            ("a.b", "a.b", true),
            ("a.b", "a.bc", false),
            ("a.*", "a.b.c", true),
            ("*.c", "a.b.c", true),
            ("a*b*c", "a.b.b.c", true),
            ("a*bc*c", "a.bc", false),
            ("*", "", true),
        ] {
            assert_eq!(matches(pattern, name), expected, "{pattern} {name}");
        }
    }

    // With the values: the arguments as the function is entered (what a `var` one refers to, one a
    // closure captures, which the function then moves to a cell), and what it returns, which an
    // exception and a procedure do not.
    #[test]
    fn values_of_arguments_and_results() {
        let src = "program T;
uses System.SysUtils;
type
  TPoint = record
    X, Y: Integer;
  end;
  TNode = class(TRefObject)
    function Named(const Name: string): string;
  end;
function TNode.Named(const Name: string): string;
begin
  Result := Name + '!';
end;
procedure Move(var P: TPoint; By: Integer);
begin
  P.X := P.X + By;
  By := 0;
end;
function Adder(N: Integer; S: string): TFunc<Integer, Integer>;
begin
  Inc(N);
  Result := function(K: Integer): Integer
    begin
      Result := K + N + Length(S);
    end;
end;
function Late(P: TPoint): TPoint;
begin
  Exit(P);
end;
function Fail(N: Integer): Integer;
begin
  Result := N;
  raise EConvertError.Create('');
end;
begin
  var P := Default(TPoint);
  Move(P, 3);
  P := Late(P);
  var F := Adder(4, 'ab');
  F(1);
  var N := TNode.Create;
  N.Named('it''s');
  try
    Fail(7);
  except
  end;
end.";
        let expected = "\
+1.000ms  main  enter T.<main> (t.pas:37)
+2.000ms  main    enter T.Move (t.pas:16) P = (X: 0; Y: 0), By = 3
+3.000ms  main    leave T.Move 1.000ms
+4.000ms  main    enter T.Late (t.pas:29) P = (X: 3; Y: 0)
+5.000ms  main    leave T.Late 1.000ms Result = (X: 3; Y: 0)
+6.000ms  main    enter T.Adder (t.pas:19) N = 4, S = 'ab'
+7.000ms  main    leave T.Adder 1.000ms Result = <procedure>
+8.000ms  main    enter T.Adder.<anon1> (t.pas:22) K = 1
+9.000ms  main    leave T.Adder.<anon1> 1.000ms Result = 8
+10.000ms  main    enter T.TNode.Named (t.pas:12) Self = TNode@6, Name = 'it''s'
+11.000ms  main    leave T.TNode.Named 1.000ms Result = 'it''s!'
+12.000ms  main    enter T.Fail (t.pas:33) N = 7
+13.000ms  main    leave T.Fail 1.000ms (raised EConvertError)
+14.000ms  main  leave T.<main> 13.000ms
";
        assert_eq!(trace_values(src, only("calls")), expected);
    }

    /// The trace of the calls of `src` with the values, compiled for them.
    fn trace_values(src: &str, options: TraceOptions) -> String {
        let options = TraceOptions {
            values: true,
            ..options
        };
        let compile = CompileOptions {
            variable_dump: true,
            ..test_options()
        };
        trace_with(src, options, &compile)
    }

    // As JSON the arguments are a list, empty for a function without any, and the result is there
    // for a function only.
    #[test]
    fn values_in_json() {
        let src = "program T;
function Twice(N: Integer; const S: string): Integer;
begin
  Result := N * 2 + Length(S);
end;
procedure None;
begin
  WriteLn(Twice(4, 'a'));
end;
begin
  None;
end.";
        let options = TraceOptions {
            json: true,
            names: vec!["T.Twice".into(), "T.None".into()],
            ..only("calls")
        };
        let expected = r#"{"schema":"puy.trace/1","time_ms":1.000,"event":"enter","isolate":0,"task":0,"depth":0,"function":"T.None","file":"t.pas","line":8,"args":[]}
{"schema":"puy.trace/1","time_ms":2.000,"event":"enter","isolate":0,"task":0,"depth":1,"function":"T.Twice","file":"t.pas","line":4,"args":[{"name":"N","value":"4"},{"name":"S","value":"'a'"}]}
{"schema":"puy.trace/1","time_ms":3.000,"event":"leave","isolate":0,"task":0,"depth":1,"function":"T.Twice","ms":1.000,"result":"9"}
{"schema":"puy.trace/1","time_ms":4.000,"event":"leave","isolate":0,"task":0,"depth":0,"function":"T.None","ms":3.000}
"#;
        assert_eq!(trace_values(src, options), expected);
    }

    // What a reference points to is shown wherever it is: a variable, a field, an element, the
    // record a method is of. A constructor and a destructor have the instance, and no result.
    #[test]
    fn values_by_reference_and_of_instances() {
        let src = "program T;
uses System.SysUtils;
type
  TPoint = record
    X, Y: Integer;
    function Sum: Integer;
  end;
  TNode = class(TRefObject)
    constructor Create(N: Integer);
    destructor Destroy; override;
  end;
var Total: Integer;
function TPoint.Sum: Integer;
begin
  Result := X + Y;
end;
constructor TNode.Create(N: Integer);
begin
  Total := N;
end;
destructor TNode.Destroy;
begin
  Inc(Total);
end;
procedure Bump(var N: Integer);
begin
  Inc(N);
end;
procedure Clear(out N: Integer);
begin
  N := 0;
end;
function Later(const S: string): TFunc<Integer>;
begin
  Result := function: Integer
    begin
      Result := Length(S);
    end;
end;
procedure Run;
begin
  var P := Default(TPoint);
  P.Y := 5;
  Bump(P.Y);
  var A: TArray<Integer> := [7, 8];
  Bump(A[1]);
  Bump(Total);
  Clear(P.X);
  P.Sum;
  Later('abc')();
  TNode.Create(2);
end;
begin
  Run;
end.";
        let expected = "\
+1.000ms  main  enter T.<main> (t.pas:54)
+2.000ms  main    enter T.Run (t.pas:42)
+3.000ms  main      enter T.Bump (t.pas:27) N = 5
+4.000ms  main      leave T.Bump 1.000ms
+5.000ms  main      enter T.Bump (t.pas:27) N = 8
+6.000ms  main      leave T.Bump 1.000ms
+7.000ms  main      enter T.Bump (t.pas:27) N = 0
+8.000ms  main      leave T.Bump 1.000ms
+9.000ms  main      enter T.Clear (t.pas:31) N = 0
+10.000ms  main      leave T.Clear 1.000ms
+11.000ms  main      enter T.TPoint.Sum (t.pas:15) Self = (X: 0; Y: 6)
+12.000ms  main      leave T.TPoint.Sum 1.000ms Result = 6
+13.000ms  main      enter T.Later (t.pas:33) S = 'abc'
+14.000ms  main      leave T.Later 1.000ms Result = <procedure>
+15.000ms  main      enter T.Later.<anon1> (t.pas:35)
+16.000ms  main      leave T.Later.<anon1> 1.000ms Result = 3
+17.000ms  main      enter T.TNode.Create (t.pas:19) Self = TNode@6, N = 2
+18.000ms  main      leave T.TNode.Create 1.000ms
+19.000ms  main    leave T.Run 17.000ms
+20.000ms  main    enter T.TNode.Destroy (t.pas:21) Self = TNode@6
+21.000ms  main    leave T.TNode.Destroy 1.000ms
+22.000ms  main  leave T.<main> 21.000ms
";
        assert_eq!(trace_values(src, only("calls")), expected);
    }

    // The values of a module compiled without the information of its variables cannot be shown:
    // that is told, if the calls are traced at all, and the trace is the one without them.
    #[test]
    fn values_need_a_module_compiled_for_them() {
        let src = "program T;
function Twice(N: Integer): Integer;
begin
  Result := N * 2;
end;
begin
  WriteLn(Twice(4));
end.";
        let with_values = |events: &str| TraceOptions {
            values: true,
            ..only(events)
        };
        let lacks = |variable_dump, options: TraceOptions| {
            let compile = CompileOptions {
                variable_dump,
                ..test_options()
            };
            let module = VerifiedModule::new(compiled(src, &compile, &[])).expect("verified");
            ProbeTotals::trace(&module, options, Arc::new(Kept::default())).trace_lacks_values()
        };
        assert!(lacks(false, with_values("calls")));
        assert!(!lacks(false, with_values("tasks")), "no calls");
        assert!(!lacks(false, only("calls")), "not asked for");
        assert!(!lacks(true, with_values("calls")), "compiled for it");
        let plain = trace_with(src, only("calls"), &test_options());
        assert_eq!(
            trace_with(src, with_values("calls"), &test_options()),
            plain
        );
    }
}
