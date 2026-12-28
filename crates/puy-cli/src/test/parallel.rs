//! Native test workers and the real-time watchdog (docs/spec/isolates.md 18).

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};

use puy_core::vm::IsolateHandle;
use puy_host::Signal;

use super::*;

enum Event {
    Started(ActiveTest),
    Finished(Box<Result<TestReport, Fatal>>),
    /// A signal interrupts the run (`docs/design/process.md` 7.4).
    Interrupted(Signal),
}

/// The sender of the events that come from no worker.
const RUNNER: usize = usize::MAX;

type Events = (usize, Event);

#[derive(Default)]
enum AbortSlot {
    #[default]
    Starting,
    /// The test's isolate, and whether it was interrupted already (once only: a second
    /// interruption would end it at once).
    Ready(IsolateHandle, bool),
    Abandoned,
}

impl AbortSlot {
    /// Interrupts the test's isolate by `signal` unless it was already.
    fn interrupt(&mut self, signal: Signal) {
        if let AbortSlot::Ready(handle, interrupted) = self
            && !std::mem::replace(interrupted, true)
        {
            handle.interrupt(signal);
        }
    }
}

struct ActiveTest {
    work: TestWork,
    start: Instant,
    abort: Arc<Mutex<AbortSlot>>,
}

impl ActiveTest {
    fn abandon(self, run: &TestRun) -> TestReport {
        let previous = {
            let mut slot = self.abort.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *slot, AbortSlot::Abandoned)
        };
        let elapsed = self.start.elapsed();
        let (outcome, details) = judge(None, None, run.timeout, None);
        let mut report = TestReport::new(
            self.work.name().to_owned(),
            self.work.location(),
            outcome,
            details,
        );
        report.elapsed = elapsed;
        report.lost = true;
        self.work.console.record(&mut report);
        if let AbortSlot::Ready(handle, _) = previous {
            handle.abort();
        }
        report
    }
}

struct Worker {
    thread: JoinHandle<()>,
    /// A worker takes more work only after its last result has been accepted.
    advance: Sender<()>,
    active: Option<ActiveTest>,
}

struct Pool {
    queue: Mutex<VecDeque<TestWork>>,
    run: TestRun,
    jobs: usize,
    /// The signal that interrupted the run: a test that starts now is interrupted at once.
    interrupt: Mutex<Option<Signal>>,
}

impl Pool {
    fn spawn(self: &Arc<Self>, id: usize, events: Arc<Sender<Events>>) -> Result<Worker, Fatal> {
        let pool = Arc::clone(self);
        let (advance, acknowledged) = mpsc::channel();
        let thread = thread::Builder::new()
            .name(format!("puy-test-{id}"))
            .stack_size(runtime::ISOLATE_STACK)
            .spawn(move || pool.work(id, acknowledged, &events))
            .map_err(|e| {
                Fatal::Vm(VmError::internal(format!(
                    "cannot start a test worker: {e}"
                )))
            })?;
        Ok(Worker {
            thread,
            advance,
            active: None,
        })
    }

    fn work(&self, id: usize, acknowledged: Receiver<()>, events: &Sender<Events>) {
        loop {
            let (test, start) = {
                let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
                let Some(test) = queue.pop_front() else {
                    return;
                };
                (test, Instant::now())
            };
            let abort = Arc::new(Mutex::new(AbortSlot::Starting));
            let active = ActiveTest {
                work: test.clone(),
                start,
                abort: Arc::clone(&abort),
            };
            if events.send((id, Event::Started(active))).is_err() {
                return;
            }
            // Numbered from 1; the one in place of a worker given up has a number of its own
            let worker = (self.jobs > 1).then_some(id + 1);
            let result = match self.run.run_one(&test, worker, start, |isolate| {
                let mut slot = abort.lock().unwrap_or_else(|e| e.into_inner());
                if matches!(*slot, AbortSlot::Abandoned) {
                    return false;
                }
                *slot = AbortSlot::Ready(isolate.handle(), false);
                if let Some(signal) = *self.interrupt.lock().unwrap_or_else(|e| e.into_inner()) {
                    slot.interrupt(signal);
                }
                true
            }) {
                Ok(Some(report)) => Ok(report),
                Ok(None) => return,
                Err(error) => Err(error),
            };
            if events
                .send((id, Event::Finished(Box::new(result))))
                .is_err()
                || acknowledged.recv().is_err()
            {
                // The result receiver or this worker's acknowledgement sender was dropped.
                return;
            }
        }
    }
}

pub(super) fn run_tests(
    run: TestRun,
    queue: Vec<TestWork>,
    jobs: usize,
    reports: &mut OrderedReports,
    port: &InterruptPort,
) -> Result<RunEnd, Fatal> {
    let mut remaining = queue.len();
    let (events, incoming) = mpsc::channel();
    let events = Arc::new(events);
    let pool = Arc::new(Pool {
        queue: Mutex::new(queue.into()),
        run,
        jobs,
        interrupt: Mutex::new(None),
    });
    // A signal the port passes on interrupts the run (`docs/design/process.md` 7.4)
    let shutdown_grace = pool.run.config.shutdown_grace;
    let runner_events = Arc::downgrade(&events);
    port.connect(Box::new(move |signal| {
        if let Some(events) = runner_events.upgrade() {
            let _ = events.send((RUNNER, Event::Interrupted(signal)));
        }
    }));
    let mut interrupted: Option<(Interrupted, Option<Instant>)> = None;
    let grace = pool
        .run
        .limit()
        .and_then(|limit| limit.checked_add(pool.run.config.shutdown_grace));
    let mut workers = HashMap::with_capacity(jobs);
    let mut next_id = jobs;
    // A worker was given up: it is not joined
    let mut abandoned = false;
    let start = Instant::now();
    let mut duration = Duration::ZERO;
    for id in 0..jobs {
        workers.insert(id, pool.spawn(id, Arc::clone(&events))?);
    }
    // Only workers keep the sender alive. A replacement gets a clone before the old worker
    // is allowed to exit.
    let worker_events = Arc::downgrade(&events);
    drop(events);
    while remaining > 0 {
        let mut deadline = grace.and_then(|grace| {
            workers
                .iter()
                .filter_map(|(&id, worker)| {
                    let deadline = worker.active.as_ref()?.start.checked_add(grace)?;
                    Some((deadline, id))
                })
                .min()
        });
        // Past the grace period of an interruption, the tests still running are given up
        if let Some((_, Some(end))) = &interrupted
            && deadline.is_none_or(|(d, _)| *end < d)
        {
            deadline = Some((*end, RUNNER));
        }
        let event = match deadline {
            Some((deadline, _)) => {
                incoming.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => incoming.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let (position, report) = match event {
            Ok((id, event)) => {
                if let Event::Interrupted(signal) = event {
                    if interrupted.is_none() {
                        *pool.interrupt.lock().unwrap_or_else(|e| e.into_inner()) = Some(signal);
                        // No test starts any more
                        remaining -= pool
                            .queue
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .drain(..)
                            .count();
                        for worker in workers.values() {
                            if let Some(active) = &worker.active {
                                active
                                    .abort
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .interrupt(signal);
                            }
                        }
                        let end = Instant::now().checked_add(shutdown_grace);
                        let running = Vec::new();
                        interrupted = Some((Interrupted { signal, running }, end));
                    }
                    continue;
                }
                let Some(worker) = workers.get_mut(&id) else {
                    // A result from a detached worker that found its way back.
                    continue;
                };
                match event {
                    Event::Started(test) => {
                        // A test that started around the interruption is interrupted too
                        if let Some((info, _)) = &interrupted {
                            test.abort
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .interrupt(info.signal);
                        }
                        worker.active = Some(test);
                        continue;
                    }
                    Event::Interrupted(_) => continue,
                    Event::Finished(result) => {
                        let active = worker.active.take().expect("workers report a start first");
                        let mut report = (*result)?;
                        active.work.console.record(&mut report);
                        let _ = worker.advance.send(());
                        (active.work.position, report)
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) if deadline.is_some_and(|(_, id)| id == RUNNER) => {
                // The tests still running are given up, and the run ends
                let (info, _) = interrupted
                    .as_mut()
                    .expect("the deadline of an interruption");
                for worker in workers.values_mut() {
                    if let Some(active) = worker.active.take() {
                        let name = active.work.name().to_owned();
                        info.running.push((active.work.position, name));
                        active.abandon(&pool.run);
                    }
                }
                abandoned = true;
                break;
            }
            Err(RecvTimeoutError::Timeout) => {
                let (_, id) = deadline.expect("only a timed receive can time out");
                let events = worker_events
                    .upgrade()
                    .ok_or_else(|| Fatal::Vm(VmError::internal("test workers disconnected")))?;
                let worker = workers
                    .remove(&id)
                    .expect("the deadline belongs to a live worker");
                let active = worker
                    .active
                    .expect("the deadline belongs to a running test");
                let position = active.work.position;
                let report = active.abandon(&pool.run);
                // Without acknowledgement the old worker cannot take more work.
                drop(worker.advance);
                workers.insert(next_id, pool.spawn(next_id, events)?);
                next_id += 1;
                abandoned = true;
                (position, report)
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Fatal::Vm(VmError::internal("test workers disconnected")));
            }
        };
        remaining -= 1;
        duration = start.elapsed();
        match &mut interrupted {
            // Ended by the interruption, or after it: not a result (`docs/spec/test.md`)
            Some((info, _)) => info.running.push((position, report.name)),
            None => reports.record(position, report),
        }
    }
    if !abandoned {
        for worker in workers.into_values() {
            worker
                .thread
                .join()
                .map_err(|_| Fatal::Vm(VmError::internal("a test worker panicked")))?;
        }
    }
    Ok(RunEnd {
        duration,
        abandoned,
        interrupted: interrupted.map(|(mut info, _)| {
            info.running.sort();
            info
        }),
    })
}
