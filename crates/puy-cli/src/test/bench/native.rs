//! Runs measurements on one worker so the runner can report even if an isolate cannot stop.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;

use puy_core::vm::{IsolateHandle, VmError};
use puy_host::Signal;

use super::*;

enum Event {
    Measured(Box<Result<BenchReport, Fatal>>),
    Interrupted {
        info: Interrupted,
        deadline: Option<Instant>,
    },
}

#[derive(Default)]
struct State {
    /// The benchmark being measured, including the gaps between samples of that benchmark.
    running: Option<usize>,
    isolate: Option<IsolateHandle>,
    interrupted: bool,
}

struct Session {
    // Starting a benchmark, publishing a result and accepting a signal share this lock.
    state: Mutex<State>,
    events: Sender<Event>,
}

impl Session {
    fn start(&self, running: Option<usize>) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.interrupted {
            return false;
        }
        state.running = running;
        true
    }

    fn attach(&self, iso: &Isolate) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.interrupted {
            return false;
        }
        state.isolate = Some(iso.handle());
        true
    }

    fn complete(&self, result: Result<Option<BenchReport>, Fatal>) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.running = None;
        state.isolate = None;
        if state.interrupted {
            return false;
        }
        let result = result
            .transpose()
            .expect("a benchmark stops early only after accepting a signal");
        let fatal = result.is_err();
        self.events.send(Event::Measured(Box::new(result))).is_ok() && !fatal
    }

    fn interrupt(&self, signal: Signal, grace: Duration, module: &VerifiedModule) {
        let deadline = Instant::now().checked_add(grace);
        let (running, isolate) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.interrupted = true;
            (state.running, state.isolate.take())
        };
        if let Some(isolate) = isolate {
            isolate.interrupt(signal);
        }
        let running = running
            .map(|index| (index, module.module().tests[index].name.clone()))
            .into_iter()
            .collect();
        let _ = self.events.send(Event::Interrupted {
            info: Interrupted { signal, running },
            deadline,
        });
    }
}

pub(super) fn measure_benchmarks(
    benchmarks: Benchmarks,
    chosen: &[usize],
    args: &BenchArgs,
    mut record: impl FnMut(BenchReport),
) -> Result<Option<Interrupted>, Fatal> {
    let (events, incoming) = mpsc::channel();
    let (advance, acknowledged) = mpsc::channel();
    let session = Arc::new(Session {
        state: Mutex::new(State::default()),
        events,
    });
    let grace = benchmarks.config.shutdown_grace;
    let module = benchmarks.module.clone();
    // Only the worker keeps the channel open; its exit tells the runner that the isolate ended.
    let signal_session = Arc::downgrade(&session);
    let _ = runtime::install_process_shutdown(move |signal| {
        if let Some(session) = signal_session.upgrade() {
            session.interrupt(signal, grace, &module);
        }
        grace
    });
    benchmarks.print_running(chosen.len(), args);
    let chosen = chosen.to_vec();
    let args = args.clone();
    let worker = thread::Builder::new()
        .name("puy-bench".into())
        .stack_size(runtime::ISOLATE_STACK)
        .spawn(move || {
            for index in chosen {
                let entry = &benchmarks.module.module().tests[index];
                if !session.start(entry.skip.is_none().then_some(index)) {
                    break;
                }
                let result = benchmarks.measure_one(index, &args, |iso| session.attach(iso));
                // Print the previous result before timing the next benchmark.
                if !session.complete(result) || acknowledged.recv().is_err() {
                    break;
                }
            }
        })
        .map_err(|e| {
            Fatal::Vm(VmError::internal(format!(
                "cannot start a benchmark worker: {e}"
            )))
        })?;
    let mut interrupted = None;
    let mut deadline: Option<Instant> = None;
    loop {
        let event = match deadline {
            Some(end) => incoming.recv_timeout(end.saturating_duration_since(Instant::now())),
            None => incoming.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match event {
            Ok(Event::Measured(result)) => {
                record((*result)?);
                let _ = advance.send(());
            }
            Ok(Event::Interrupted {
                info,
                deadline: end,
            }) => {
                interrupted = Some(info);
                deadline = end;
            }
            // Leave the worker behind. The runner will report and exit by the signal.
            Err(RecvTimeoutError::Timeout) => return Ok(interrupted),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    worker
        .join()
        .map_err(|_| Fatal::Vm(VmError::internal("the benchmark worker panicked")))?;
    Ok(interrupted)
}
