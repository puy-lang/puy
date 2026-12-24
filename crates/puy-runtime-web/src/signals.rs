//! The section `signals` (M7-43): the signals the page's JavaScript sends the program
//! (`run.interrupt()`, `run.signal(name)`; `docs/spec/web.md` 4.8), and the watchers of
//! `TSignals.Watch` they reach.
//!
//! A section of the runtime (`docs/spec/web.md` 2): its capabilities go into the `HostSet`
//! through [`install`] and its extensions into the runtime's set through [`extend`]. It has no
//! imports; the glue calls the exports `puy_interrupt` and `puy_signal` (`crate::entry`, which
//! holds the program that runs). The signals are those of the page's run, not of an OS: every
//! isolate of the run watches the same ones, as the isolates of a process do.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};

use puy_host::{HostError, HostFuture, HostSet, Signal, SignalWatch, Signals, signal_watch_closed};

thread_local! {
    // The live watchers of every isolate of the run (they share the thread)
    static WATCHERS: RefCell<Vec<Rc<RefCell<Queue>>>> = const { RefCell::new(Vec::new()) };
}

/// Adds the section's capabilities to the `HostSet` of an isolate.
pub(crate) fn install(host: &mut HostSet) {
    host.signals = Some(Box::new(PageSignals));
}

/// Adds the section's extensions to the runtime's set.
pub(crate) fn extend(set: puy_core::ext::ExtensionSet) -> puy_core::ext::ExtensionSet {
    set
}

/// The number of a signal: Linux's, on which the exit code of a run it ends is based (128 + the
/// number; `docs/spec/web.md` 4.3).
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub(crate) fn number(signal: Signal) -> u32 {
    match signal {
        Signal::Hup => 1,
        Signal::Int => 2,
        Signal::Quit => 3,
        Signal::Usr1 => 10,
        Signal::Usr2 => 12,
        Signal::Term => 15,
        Signal::Chld => 17,
        Signal::Winch => 28,
    }
}

/// The watchable signal whose [`number`] is `n`.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub(crate) fn from_number(n: u32) -> Option<Signal> {
    Signal::ALL.into_iter().find(|&signal| number(signal) == n)
}

/// Queues `signal` for every watcher of it. Returns whether there is one: without any, the
/// signal's default action is the caller's to take.
#[cfg_attr(
    not(any(test, all(target_arch = "wasm32", target_os = "unknown"))),
    allow(dead_code)
)]
pub(crate) fn deliver(signal: Signal) -> bool {
    let mut watched = false;
    let mut wakers = Vec::new();
    WATCHERS.with_borrow(|watchers| {
        for queue in watchers {
            let mut queue = queue.borrow_mut();
            if queue.watched.contains(&signal) {
                watched = true;
                wakers.append(&mut queue.push(signal));
            }
        }
    });
    wakers.into_iter().for_each(Waker::wake);
    watched
}

/// What one watcher watches, and what reached it and was not read yet.
struct Queue {
    watched: Vec<Signal>,
    signals: VecDeque<Signal>,
    wakers: Vec<Waker>,
    closed: bool,
}

impl Queue {
    /// Queues `signal` unless it is queued already. Returns the wakers to wake once the queue is
    /// no longer borrowed (a waker may look at it).
    fn push(&mut self, signal: Signal) -> Vec<Waker> {
        if self.signals.contains(&signal) {
            return Vec::new();
        }
        self.signals.push_back(signal);
        std::mem::take(&mut self.wakers)
    }
}

struct PageSignals;

impl Signals for PageSignals {
    fn watch(&mut self, signals: &[Signal]) -> Result<Box<dyn SignalWatch>, HostError> {
        let queue = Rc::new(RefCell::new(Queue {
            watched: signals.to_vec(),
            signals: VecDeque::new(),
            wakers: Vec::new(),
            closed: false,
        }));
        WATCHERS.with_borrow_mut(|watchers| watchers.push(Rc::clone(&queue)));
        Ok(Box::new(PageSignalWatch(queue)))
    }
}

struct PageSignalWatch(Rc<RefCell<Queue>>);

impl SignalWatch for PageSignalWatch {
    fn ready(&mut self) -> HostFuture<()> {
        let queue = Rc::clone(&self.0);
        Box::pin(poll_fn(move |cx| {
            let mut queue = queue.borrow_mut();
            if queue.closed {
                return Poll::Ready(Err(signal_watch_closed()));
            }
            if !queue.signals.is_empty() {
                return Poll::Ready(Ok(()));
            }
            if !queue.wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
                queue.wakers.push(cx.waker().clone());
            }
            Poll::Pending
        }))
    }

    fn peek(&self) -> Option<Signal> {
        self.0.borrow().signals.front().copied()
    }

    fn try_next(&mut self) -> Option<Signal> {
        self.0.borrow_mut().signals.pop_front()
    }

    fn close(&mut self) {
        WATCHERS.with_borrow_mut(|watchers| watchers.retain(|queue| !Rc::ptr_eq(queue, &self.0)));
        let mut queue = self.0.borrow_mut();
        queue.closed = true;
        queue.signals.clear();
        let wakers = std::mem::take(&mut queue.wakers);
        drop(queue);
        wakers.into_iter().for_each(Waker::wake);
    }
}

impl Drop for PageSignalWatch {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Context;

    // A signal reaches every watcher of it once until it is read, in the order of arrival, and
    // no other watcher. Without a watcher (the last one was dropped), it is not taken.
    #[test]
    fn delivers_to_each_watcher_once_in_order() {
        let mut host = PageSignals;
        let mut first = host.watch(&[Signal::Usr2]).unwrap();
        let mut second = host.watch(&[Signal::Usr2, Signal::Hup]).unwrap();
        for signal in [Signal::Usr2, Signal::Hup, Signal::Usr2] {
            assert!(deliver(signal), "{signal:?}");
        }
        assert!(!deliver(Signal::Term));
        assert_eq!(second.peek(), Some(Signal::Usr2));
        assert_eq!(second.try_next(), Some(Signal::Usr2));
        assert_eq!(second.try_next(), Some(Signal::Hup));
        assert_eq!(second.try_next(), None);
        assert_eq!(first.try_next(), Some(Signal::Usr2));
        assert_eq!(first.try_next(), None);
        drop(second);
        assert!(!deliver(Signal::Hup));
        assert!(deliver(Signal::Usr2));
    }

    // Closing a watcher fails its pending wait and drops what it had queued.
    #[test]
    fn close_fails_the_wait() {
        let mut watcher = PageSignals.watch(&[Signal::Usr1]).unwrap();
        let mut ready = watcher.ready();
        let mut cx = Context::from_waker(Waker::noop());
        assert!(ready.as_mut().poll(&mut cx).is_pending());
        assert!(deliver(Signal::Usr1));
        watcher.close();
        let Poll::Ready(Err(error)) = ready.as_mut().poll(&mut cx) else {
            panic!("the wait did not fail");
        };
        assert_eq!(error.message, "the signal watcher is closed");
        assert_eq!(watcher.try_next(), None);
    }

    // The numbers are Linux's, and the glue's names (`SIGNAL_NUMBERS` of js/puy.js) have the
    // same ones: the glue sends the number, and gives 128 + it as the exit code.
    #[test]
    fn glue_has_the_numbers_of_the_signals() {
        let glue = include_str!("../js/puy.js");
        for (name, n) in [
            ("SIGHUP", 1),
            ("SIGINT", 2),
            ("SIGQUIT", 3),
            ("SIGUSR1", 10),
            ("SIGUSR2", 12),
            ("SIGTERM", 15),
            ("SIGCHLD", 17),
            ("SIGWINCH", 28),
        ] {
            assert_eq!(from_number(n).map(Signal::name), Some(name), "{n}");
            assert!(
                glue.lines().any(|line| line == format!("  {name}: {n},")),
                "{name}"
            );
        }
        assert_eq!(from_number(9), None);
    }
}
