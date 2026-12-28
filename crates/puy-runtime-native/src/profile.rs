//! The profiler (`docs/spec/profile.md`): the clock the probes of the VM read
//! (`docs/design/instrumentation.md` 3.3), and where the profile is written.

use std::fs::File;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};
use puy_core::vm::{ProbeTotals, VerifiedModule};

use crate::launch::Reporter;

/// The environment variable that asks for the profile.
pub const PROFILE_VAR: &str = "PUY_PROFILE";
/// The environment variable of the file the call paths are written to.
pub const PROFILE_OUT_VAR: &str = "PUY_PROFILE_OUT";
/// The environment variable of the file the call paths of the waits are written to.
pub const PROFILE_WAITS_OUT_VAR: &str = "PUY_PROFILE_WAITS_OUT";

/// The profile was asked for: what is written besides the report on standard error.
#[derive(Debug, Default)]
pub struct ProfileOutput {
    /// The file of the call paths (`--profile-out`), with its path as it was given. It keeps what
    /// it had until the profile is written.
    pub(crate) paths: Option<(String, File)>,
    /// The same for the call paths of the waits (`--profile-waits-out`).
    pub(crate) waits: Option<(String, File)>,
}

/// Measures the runs of a module, from when it is started to [`Profiler::finish`].
pub struct Profiler {
    totals: Arc<ProbeTotals>,
    started: Instant,
    /// Ends the thread that moves the clock.
    stop: Arc<AtomicBool>,
}

impl Profiler {
    /// Starts the clock. `Err`: the thread that moves it cannot be started.
    pub fn start(module: &VerifiedModule) -> std::io::Result<Profiler> {
        let clock = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let (moved, stopped) = (Arc::clone(&clock), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("puy-profile".into())
            .spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1));
                    // The time itself, not a count of the sleeps: they last longer than asked
                    moved.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                }
            })?;
        Ok(Profiler {
            totals: ProbeTotals::profile(module, clock),
            started,
            stop,
        })
    }

    /// What the isolates to measure take as `IsolateConfig::probe`.
    pub fn probe(&self) -> Arc<ProbeTotals> {
        Arc::clone(&self.totals)
    }

    /// Writes the profile of the isolates that have ended: the report to standard error, in the
    /// form of `reporter`, and the call paths to the files of `output`. A file that cannot be
    /// written is reported, and does not change how the program ends.
    pub fn finish(self, output: &ProfileOutput, reporter: &Reporter) {
        let elapsed = self.started.elapsed();
        let profile = self.totals.report();
        if reporter.json {
            Reporter::write_json_line(profile.to_json(elapsed));
        } else {
            reporter.write_text(profile.render(elapsed));
        }
        if let Some(out) = &output.paths {
            write_paths(out, &profile.folded(), reporter);
        }
        if let Some(out) = &output.waits {
            write_paths(out, &profile.folded_waits(), reporter);
        }
    }
}

impl Drop for Profiler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Writes `text` to the file, or reports that it cannot be.
fn write_paths((path, file): &(String, File), text: &str, reporter: &Reporter) {
    if let Err(e) = overwrite(file, text) {
        cannot_write(path, &e, reporter);
    }
}

/// Reports that the file `path` cannot be written (F0002).
pub(crate) fn cannot_write(path: &str, e: &std::io::Error, reporter: &Reporter) {
    let d = Diagnostic::new(
        Code::F(2),
        Severity::Error,
        format!(
            "cannot write `{path}`: {}",
            puy_host::HostError::from_io(e).fixed_text()
        ),
        Stage::Driver,
    );
    reporter.standalone(&d, false);
}

fn overwrite(mut file: &File, text: &str) -> std::io::Result<()> {
    empty(file)?;
    file.write_all(text.as_bytes())
}

/// Empties the file, unless it is a device or a pipe, which has nothing to empty and refuses it.
pub(crate) fn empty(file: &File) -> std::io::Result<()> {
    if file.metadata()?.is_file() {
        file.set_len(0)?;
    }
    Ok(())
}
