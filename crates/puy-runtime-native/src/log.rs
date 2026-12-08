//! The writer of the log (`docs/design/logging.md` 4.2, 4.3): one for the process, which every
//! isolate writes its records to one at a time, so that two records never mix. Where it writes
//! is `PUY_LOG_OUTPUT` (`--log-output`), set when the runtime starts
//! (`StartupSettings::install`): standard error (the default), standard output, or a file opened
//! to append.

use std::io::Write;
use std::sync::Mutex;

use puy_host::{HostError, LogSink, OutStream};

/// Where the records go.
#[derive(Debug)]
pub enum LogOutput {
    Stderr,
    Stdout,
    File(std::fs::File),
}

impl LogOutput {
    /// Reads `PUY_LOG_OUTPUT` / `--log-output`: `stderr`, `stdout`, or the path of a file, opened
    /// to append (created if missing). `Err`: the file cannot be opened (the reason).
    pub fn open(value: &str) -> Result<LogOutput, String> {
        match value {
            "stderr" => Ok(LogOutput::Stderr),
            "stdout" => Ok(LogOutput::Stdout),
            path => std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(path)
                .map(LogOutput::File)
                .map_err(|e| format!("cannot open `{path}`: {e}")),
        }
    }

    /// Writes one record whole.
    fn write(&mut self, bytes: &[u8]) -> Result<(), HostError> {
        match self {
            // After what the console's thread of the stream was handed before (its order)
            #[cfg(not(target_family = "wasm"))]
            LogOutput::Stderr => {
                crate::STDERR_THREAD.now(|| crate::write_stream(OutStream::Stderr, bytes))
            }
            #[cfg(not(target_family = "wasm"))]
            LogOutput::Stdout => {
                crate::STDOUT_THREAD.now(|| crate::write_stream(OutStream::Stdout, bytes))
            }
            #[cfg(target_family = "wasm")]
            LogOutput::Stderr => crate::write_stream(OutStream::Stderr, bytes),
            #[cfg(target_family = "wasm")]
            LogOutput::Stdout => crate::write_stream(OutStream::Stdout, bytes),
            LogOutput::File(f) => f
                .write_all(bytes)
                .and_then(|_| f.flush())
                .map_err(|e| HostError::from_io(&e)),
        }
    }
}

/// A writer that takes one record at a time.
pub struct LogWriter {
    output: Mutex<LogOutput>,
}

impl LogWriter {
    pub const fn new(output: LogOutput) -> LogWriter {
        LogWriter {
            output: Mutex::new(output),
        }
    }

    /// Writes one record whole, after the records the other isolates started writing before.
    pub fn write_record(&self, bytes: &[u8]) -> Result<(), HostError> {
        self.output
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .write(bytes)
    }

    /// Writes `bytes` whole to standard error, not to the output of the records, while holding
    /// the writer: a record written to standard error comes before or after them, never inside.
    pub fn write_stderr_beside(&self, bytes: &[u8]) -> Result<(), HostError> {
        let _records = self.output.lock().unwrap_or_else(|e| e.into_inner());
        LogOutput::Stderr.write(bytes)
    }

    /// Writes from now on to `output`.
    pub fn set_output(&self, output: LogOutput) {
        *self.output.lock().unwrap_or_else(|e| e.into_inner()) = output;
    }
}

/// The writer of the process.
static PROCESS_LOG: LogWriter = LogWriter::new(LogOutput::Stderr);

/// Makes the writer of the process write to `output`.
pub fn set_log_output(output: LogOutput) {
    PROCESS_LOG.set_output(output);
}

/// Writes `bytes` whole to standard error beside the records of the process
/// ([`LogWriter::write_stderr_beside`]; the runtime information, `docs/design/logging.md` 7.3).
pub fn write_stderr_beside_records(bytes: &[u8]) -> Result<(), HostError> {
    PROCESS_LOG.write_stderr_beside(bytes)
}

/// The `LogSink` of the runtime's isolates: the writer of the process.
pub struct ProcessLog;

impl LogSink for ProcessLog {
    fn write_record(&mut self, bytes: &[u8]) -> Result<(), HostError> {
        PROCESS_LOG.write_record(bytes)
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    // Records the isolates of a process write at once from their threads come out one after
    // another, never mixed (docs/design/logging.md 4.3): each record is long, written whole, and
    // each thread's come in the order it wrote them.
    #[test]
    fn records_of_threads_do_not_mix() {
        let dir = std::env::temp_dir().join(format!("puy-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.txt");
        let _ = std::fs::remove_file(&path);
        let writer = std::sync::Arc::new(LogWriter::new(
            LogOutput::open(path.to_str().unwrap()).unwrap(),
        ));
        const THREADS: usize = 8;
        const RECORDS: usize = 50;
        let handles: Vec<_> = (0..THREADS)
            .map(|t| {
                let writer = std::sync::Arc::clone(&writer);
                std::thread::spawn(move || {
                    for r in 0..RECORDS {
                        // A record of 64 KiB, larger than a pipe's atomic write, of two lines
                        let body = format!("{t}").repeat(32 * 1024);
                        let record = format!("{t} {r} {body}\n  {t} {r} {body}\n");
                        writer.write_record(record.as_bytes()).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), THREADS * RECORDS * 2);
        let mut next = [0usize; THREADS];
        for (idx, pair) in lines.chunks(2).enumerate() {
            let (t, r) = {
                let mut parts = pair[0].splitn(3, ' ');
                let t: usize = parts.next().unwrap().parse().unwrap();
                let r: usize = parts.next().unwrap().parse().unwrap();
                (t, r)
            };
            let body = format!("{t}").repeat(32 * 1024);
            assert_eq!(pair[0], format!("{t} {r} {body}"), "{idx}");
            assert_eq!(pair[1], format!("  {t} {r} {body}"), "{idx}");
            assert_eq!(r, next[t], "{idx}");
            next[t] += 1;
        }
    }

    // A path is opened to append: what the file had stays, and the records follow it.
    #[test]
    fn a_file_is_appended_to() {
        let dir = std::env::temp_dir().join(format!("puy-log-append-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.txt");
        std::fs::write(&path, "before\n").unwrap();
        let writer = LogWriter::new(LogOutput::open(path.to_str().unwrap()).unwrap());
        writer.write_record(b"WARN  one\n").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(text, "before\nWARN  one\n");
        let missing = dir.join("no-such-dir").join("log.txt");
        let error = LogOutput::open(missing.to_str().unwrap()).unwrap_err();
        assert!(error.starts_with("cannot open `"), "{error}");
    }
}
