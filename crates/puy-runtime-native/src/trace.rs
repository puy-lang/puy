//! The execution trace (`docs/spec/trace.md`): where its records go, and its clock.

use std::fs::File;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use puy_core::diagnostics::json::JsonWriter;
use puy_core::vm::{ProbeTotals, TraceOptions, TraceSink, VerifiedModule};

use crate::launch::Reporter;
use crate::profile::{cannot_write, empty};

/// The environment variable that asks for the trace: `1`, or the names to trace.
pub const TRACE_VAR: &str = "PUY_TRACE";
/// The environment variable of the kinds of the records.
pub const TRACE_EVENTS_VAR: &str = "PUY_TRACE_EVENTS";
/// The environment variable of the form of the records.
pub const TRACE_FORMAT_VAR: &str = "PUY_TRACE_FORMAT";
/// The environment variable of the number of records the trace stops after.
pub const TRACE_LIMIT_VAR: &str = "PUY_TRACE_LIMIT";
/// The environment variable that asks for the values of the arguments and the results.
pub const TRACE_VALUES_VAR: &str = "PUY_TRACE_VALUES";
/// The environment variable of the classes whose reference counts are written.
pub const TRACE_REFS_VAR: &str = "PUY_TRACE_REFS";
/// The environment variable of the file the records are written to.
pub const TRACE_OUT_VAR: &str = "PUY_TRACE_OUT";

/// The line that tells that the values asked for are not there.
const NO_VALUES: &str = "trace: the values are not available: the program was not compiled with \
     them (`puy build --debug --variable-dump`, `puy bench --debug`)\n";

/// The trace was asked for: what is traced, and where it is written.
#[derive(Debug, Default)]
pub struct TraceOutput {
    pub(crate) options: TraceOptions,
    /// The file (`--trace-out`), with its path as it was given. `None`: standard error.
    pub(crate) file: Option<Arc<(String, File)>>,
}

/// The trace of a run, from when it is started to [`Tracer::finish`].
pub struct Tracer {
    totals: Arc<ProbeTotals>,
    output: Arc<Output>,
}

#[derive(Debug)]
struct Output {
    started: Instant,
    file: Option<Arc<(String, File)>>,
    /// Why the file could not be written, the first time.
    failed: Mutex<Option<std::io::Error>>,
}

impl Output {
    fn fail(&self, e: std::io::Error) {
        let mut failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        failed.get_or_insert(e);
    }
}

impl TraceSink for Output {
    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    // Written at once: the trace is there up to where a process that is killed got
    fn write(&self, record: &[u8]) {
        match &self.file {
            Some(file) => {
                let mut file = &file.1;
                if let Err(e) = file.write_all(record) {
                    self.fail(e);
                }
            }
            None => {
                let _ = crate::log::write_stderr_beside_records(record);
            }
        }
    }
}

impl Tracer {
    /// Starts the trace of the runs of `module`, and tells of the names no function or class is of,
    /// and of the values asked for that it does not have.
    pub fn start(module: &VerifiedModule, output: &TraceOutput, reporter: &Reporter) -> Tracer {
        let options = output.options.clone();
        let json = options.json;
        let output = Arc::new(Output {
            started: Instant::now(),
            file: output.file.clone(),
            failed: Mutex::default(),
        });
        if let Some(file) = &output.file
            && let Err(e) = empty(&file.1)
        {
            output.fail(e);
        }
        let sink: Arc<dyn TraceSink> = output.clone();
        let totals = ProbeTotals::trace(module, options, sink);
        let write_json = |event: &str, fields: &[(&str, &str)]| {
            let mut w = JsonWriter::new();
            w.begin_object();
            w.field_string("schema", "puy.trace/1");
            w.field_string("event", event);
            for (key, value) in fields {
                w.field_string(key, value);
            }
            w.end_object();
            let line = format!("{}\n", w.finish());
            let _ = crate::log::write_stderr_beside_records(line.as_bytes());
        };
        for name in totals.unmatched_trace_names() {
            if json {
                write_json("no_match", &[("name", name)]);
            } else {
                reporter.write_text(format!("trace: no function matches `{name}`\n"));
            }
        }
        for name in totals.unmatched_trace_classes() {
            if json {
                write_json("no_match", &[("name", name), ("kind", "class")]);
            } else {
                reporter.write_text(format!("trace: no class matches `{name}`\n"));
            }
        }
        if totals.trace_lacks_values() {
            if json {
                write_json("no_values", &[]);
            } else {
                reporter.write_text(NO_VALUES.into());
            }
        }
        Tracer { totals, output }
    }

    /// What the isolates to trace take as `IsolateConfig::probe`.
    pub fn probe(&self) -> Arc<ProbeTotals> {
        Arc::clone(&self.totals)
    }

    /// The program ended. A file that could not be written is reported, and does not change how
    /// the program ends.
    pub fn finish(self, reporter: &Reporter) {
        let failed = &self.output.failed;
        let failed = failed.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let (Some(file), Some(e)) = (&self.output.file, failed) {
            cannot_write(&file.0, &e, reporter);
        }
    }
}
