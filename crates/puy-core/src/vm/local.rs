//! Isolates run in turns on one thread (`docs/spec/isolates.md` 16): on WASI, in the browser and
//! in an embedding that gives no isolate host, the isolates of a program share the thread of
//! its root.
//!
//! [`LocalIsolates`] is the isolate host of such a target: `spawn` keeps the start. The root
//! isolate takes the starts ([`IsolateHost::take_start`]), makes each isolate on its thread, and
//! from then on each call of its `run(budget)` runs one slice (one `run` call) of the isolate at
//! the head of its turns: itself or one it started. One that used up its budget goes to the back;
//! one that waits leaves the turns until it is woken (a wake of one of its tasks) or its next
//! time comes. The order depends on nothing but the program, so the same input gives the same
//! order every time.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use puy_host::{HostError, HostSet, IsolateHost, IsolateStart};

use super::{Isolate, RunOutcome};

/// The isolate host of a target without threads (`docs/spec/isolates.md` 16): the root isolate
/// runs the isolates started on it in turns with itself, on its thread.
pub struct LocalIsolates {
    /// The starts not yet taken, in the order they were asked for.
    starts: Mutex<VecDeque<IsolateStart>>,
    /// The capabilities of a new isolate.
    make_host: Box<dyn Fn() -> HostSet + Send + Sync>,
}

impl LocalIsolates {
    /// Isolates whose capabilities `make_host` makes.
    pub fn new(make_host: Box<dyn Fn() -> HostSet + Send + Sync>) -> Arc<LocalIsolates> {
        Arc::new(LocalIsolates {
            starts: Mutex::new(VecDeque::new()),
            make_host,
        })
    }

    fn starts(&self) -> std::sync::MutexGuard<'_, VecDeque<IsolateStart>> {
        self.starts.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl IsolateHost for LocalIsolates {
    fn spawn(&self, start: IsolateStart) -> Result<(), HostError> {
        self.starts().push_back(start);
        Ok(())
    }

    fn host_set(&self) -> HostSet {
        (self.make_host)()
    }

    fn parallelism(&self) -> u32 {
        1
    }

    fn take_start(&self) -> Option<IsolateStart> {
        self.starts().pop_front()
    }
}

/// Whose slice comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Root,
    /// The isolate of this number.
    Child(u64),
}

/// An isolate the root runs.
struct Member {
    iso: Isolate,
    /// It waits: out of the turns until woken.
    waiting: bool,
    /// Its finishing stage runs (its program ended).
    finishing: bool,
}

/// The isolates a root runs in turns with itself.
pub(super) struct Turns {
    /// By number, which is the order they were started in.
    members: BTreeMap<u64, Member>,
    /// The slices to come, in order.
    queue: VecDeque<Turn>,
    /// The root waits: out of the turns until woken.
    root_waiting: bool,
}

impl Isolate {
    /// Makes the isolates its host was asked to start, and takes them into its turns (a root
    /// whose host has no threads; [`IsolateHost::take_start`]). One that cannot be made placed
    /// its result itself (`EIsolateInitError`).
    pub(super) fn adopt_starts(&mut self) {
        let Some(host) = self.host.isolates.clone() else {
            return;
        };
        while let Some(start) = host.take_start() {
            let number = start.number();
            let Ok(iso) = Isolate::from_start(start) else {
                continue;
            };
            // A wake of the child wakes the runtime's loop, which runs the root again
            let root = Arc::clone(&self.sched.wakes);
            iso.sched
                .wakes
                .set_notifier(Box::new(move || root.notify()));
            let turns = self.turns.get_or_insert_with(|| {
                // The root ran the slice that started it
                Box::new(Turns {
                    members: BTreeMap::new(),
                    queue: VecDeque::from([Turn::Root]),
                    root_waiting: false,
                })
            });
            turns.members.insert(
                number,
                Member {
                    iso,
                    waiting: false,
                    finishing: false,
                },
            );
            turns.queue.push_back(Turn::Child(number));
        }
    }

    /// After a slice of a root running alone, which ended with `o`: takes the isolates it
    /// started into its turns, if its host left them to it. The root that waits then lets them
    /// run (`BudgetExhausted`).
    pub(super) fn begin_turns(&mut self, o: RunOutcome) -> RunOutcome {
        self.adopt_starts();
        match self.turns.as_mut() {
            Some(turns) if matches!(o, RunOutcome::Waiting) => {
                turns.queue.retain(|&t| t != Turn::Root);
                turns.root_waiting = true;
                RunOutcome::BudgetExhausted
            }
            _ => o,
        }
    }

    /// One slice of the isolate whose turn it is (`docs/spec/isolates.md` 16). The root's own
    /// outcome is returned as it is, except that it waits while another one can run
    /// (`BudgetExhausted`); after another one's slice, `BudgetExhausted` while one can run,
    /// `Waiting` when all of them wait. An internal error of any of them is returned.
    pub(super) fn run_in_turns(&mut self, budget: u32) -> RunOutcome {
        let mut turns = self.turns.take().expect("checked by the caller");
        turns.wake(self);
        // None can run: the root runs all the same, as when it runs alone (on WASI, running
        // again polls its calls), and waits again
        let turn = turns.queue.pop_front().unwrap_or(Turn::Root);
        let outcome = match turn {
            Turn::Root => {
                turns.root_waiting = false;
                self.sched.wakes.take_woke();
                let o = self.run_own(budget);
                if matches!(o, RunOutcome::Waiting) {
                    turns.root_waiting = true;
                } else {
                    turns.queue.push_back(Turn::Root);
                }
                Some(o)
            }
            Turn::Child(number) => turns.run_child(number),
        };
        if let Some(RunOutcome::Finished(_)) = &outcome {
            // The isolates still there when the root's program ended are abandoned past the
            // grace period (13.6): they run no more
            self.turns = None;
            return outcome.expect("matched");
        }
        self.turns = Some(turns);
        self.adopt_starts();
        let mut turns = self.turns.take().expect("put back above");
        turns.wake(self);
        let busy = !turns.queue.is_empty();
        if !turns.members.is_empty() {
            self.turns = Some(turns);
        }
        match outcome {
            Some(RunOutcome::Waiting) | None if busy => RunOutcome::BudgetExhausted,
            Some(RunOutcome::Waiting) | None => RunOutcome::Waiting,
            Some(o) => o,
        }
    }

    /// The earliest of the next times of the isolates it runs in turns ([`Isolate::next_timer`]).
    pub(super) fn turns_next_timer(&mut self) -> Option<u64> {
        let turns = self.turns.as_mut()?;
        turns
            .members
            .values_mut()
            .filter_map(|m| m.iso.own_next_timer())
            .min()
    }

    /// The first timer of the programs of the isolates it runs in turns
    /// ([`Isolate::next_program_timer`]).
    pub(super) fn turns_next_program_timer(&mut self) -> Option<u64> {
        let turns = self.turns.as_mut()?;
        turns
            .members
            .values_mut()
            .filter_map(|m| m.iso.own_manual_timer())
            .min()
    }
}

impl Turns {
    /// Puts those that wait and were woken, or whose next time came, at the back of the turns:
    /// the root first, then by number.
    fn wake(&mut self, root: &mut Isolate) {
        if self.root_waiting && (root.sched.wakes.take_woke() || root.own_timer_due()) {
            self.root_waiting = false;
            self.queue.push_back(Turn::Root);
        }
        for (&number, m) in &mut self.members {
            if m.waiting && (m.iso.sched.wakes.take_woke() || m.iso.own_timer_due()) {
                m.waiting = false;
                self.queue.push_back(Turn::Child(number));
            }
        }
    }

    /// A slice of the isolate numbered `number`, with its own budget. `Some` only for an
    /// internal error.
    fn run_child(&mut self, number: u64) -> Option<RunOutcome> {
        let m = self.members.get_mut(&number)?;
        m.iso.sched.wakes.take_woke();
        let budget = m.iso.config.budget;
        match m.iso.run_own(budget) {
            // Its program ended: its finishing stage runs, then it places its result
            RunOutcome::Finished(_) if !m.finishing => {
                m.finishing = true;
                m.iso.finish();
                self.queue.push_back(Turn::Child(number));
            }
            RunOutcome::Finished(_) => {
                self.members.remove(&number);
            }
            RunOutcome::BudgetExhausted => self.queue.push_back(Turn::Child(number)),
            RunOutcome::Waiting => m.waiting = true,
            o @ RunOutcome::Fatal(_) => return Some(o),
        }
        None
    }
}
