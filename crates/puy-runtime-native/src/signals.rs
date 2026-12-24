//! Signal watchers (`docs/design/process.md` 6): one process-wide table of watchers, fed by
//! the OS handlers through a dispatcher (a thread on Unix, the console's handler thread on
//! Windows). Pascal code never runs in a handler.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

use puy_host::{HostError, HostFuture, Signal, SignalWatch, Signals, signal_watch_closed};

mod shutdown;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
use windows as platform;

pub use shutdown::{
    ShutdownHook, exit_by_signal, install_default_shutdown, install_process_shutdown,
    shutdown_signal,
};
#[cfg(unix)]
pub(crate) use unix::{ignore_sigpipe, notify_child, write_byte};

/// How many watchers each signal has, by [`Signal::index`]. Read by the OS handlers.
static COUNTS: [AtomicUsize; Signal::ALL.len()] = [const { AtomicUsize::new(0) }; 8];

struct Entry {
    id: u64,
    mask: u8,
    queue: Arc<Queue>,
}

/// The live watchers. Installing and restoring the OS handlers happens under this lock too.
static WATCHERS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn watchers() -> MutexGuard<'static, Vec<Entry>> {
    WATCHERS.lock().unwrap_or_else(|error| error.into_inner())
}

fn bit(signal: Signal) -> u8 {
    1 << signal.index()
}

fn watched(signal: Signal) -> bool {
    COUNTS[signal.index()].load(Ordering::Acquire) > 0
}

/// A signal came: to its watchers, or, while it has none, to the default end of the program
/// if that takes it (`docs/design/process.md` 7.1).
fn dispatch(signal: Signal) {
    if !watched(signal) && shutdown::takes(signal) {
        shutdown::signaled(signal);
    } else {
        deliver(signal);
    }
}

/// Queues `signal` for every watcher of it.
fn deliver(signal: Signal) {
    for entry in watchers().iter() {
        if entry.mask & bit(signal) != 0 {
            entry.queue.push(signal);
        }
    }
}

#[derive(Default)]
struct Queue(Mutex<QueueState>);

#[derive(Default)]
struct QueueState {
    signals: VecDeque<Signal>,
    wakers: Vec<Waker>,
    closed: bool,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn push(&self, signal: Signal) {
        let mut state = self.lock();
        if state.closed || state.signals.contains(&signal) {
            return;
        }
        state.signals.push_back(signal);
        let wakers = std::mem::take(&mut state.wakers);
        drop(state);
        wakers.into_iter().for_each(Waker::wake);
    }

    fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        state.signals.clear();
        let wakers = std::mem::take(&mut state.wakers);
        drop(state);
        wakers.into_iter().for_each(Waker::wake);
    }
}

struct NativeSignalWatch {
    id: u64,
    mask: u8,
    queue: Arc<Queue>,
    closed: bool,
}

impl SignalWatch for NativeSignalWatch {
    fn ready(&mut self) -> HostFuture<()> {
        let queue = Arc::clone(&self.queue);
        Box::pin(poll_fn(move |cx| {
            let mut state = queue.lock();
            if state.closed {
                return Poll::Ready(Err(signal_watch_closed()));
            }
            if !state.signals.is_empty() {
                return Poll::Ready(Ok(()));
            }
            if !state.wakers.iter().any(|waker| waker.will_wake(cx.waker())) {
                state.wakers.push(cx.waker().clone());
            }
            Poll::Pending
        }))
    }

    fn peek(&self) -> Option<Signal> {
        self.queue.lock().signals.front().copied()
    }

    fn try_next(&mut self) -> Option<Signal> {
        self.queue.lock().signals.pop_front()
    }

    fn close(&mut self) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        let mut list = watchers();
        list.retain(|entry| entry.id != self.id);
        for signal in Signal::ALL {
            if self.mask & bit(signal) != 0
                && COUNTS[signal.index()].fetch_sub(1, Ordering::AcqRel) == 1
                && !shutdown::takes(signal)
            {
                platform::restore(signal);
            }
        }
        drop(list);
        self.queue.close();
    }
}

impl Drop for NativeSignalWatch {
    fn drop(&mut self) {
        self.close();
    }
}

/// The process's signals (`HostSet::signals`).
pub(crate) struct NativeSignals;

impl Signals for NativeSignals {
    fn watch(&mut self, signals: &[Signal]) -> Result<Box<dyn SignalWatch>, HostError> {
        watch(signals)
    }
}

/// Starts watching `signals`, installing the OS handler of each signal that had no watcher.
pub(crate) fn watch(signals: &[Signal]) -> Result<Box<dyn SignalWatch>, HostError> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let mask = signals.iter().fold(0, |mask, &signal| mask | bit(signal));
    let mut list = watchers();
    let mut counted = Vec::new();
    for signal in Signal::ALL {
        if mask & bit(signal) == 0 {
            continue;
        }
        if COUNTS[signal.index()].fetch_add(1, Ordering::AcqRel) == 0
            && !shutdown::takes(signal)
            && let Err(error) = platform::install(signal)
        {
            COUNTS[signal.index()].fetch_sub(1, Ordering::AcqRel);
            for signal in counted {
                if COUNTS[Signal::index(signal)].fetch_sub(1, Ordering::AcqRel) == 1 {
                    platform::restore(signal);
                }
            }
            return Err(error);
        }
        counted.push(signal);
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let queue = Arc::new(Queue::default());
    list.push(Entry {
        id,
        mask,
        queue: Arc::clone(&queue),
    });
    Ok(Box::new(NativeSignalWatch {
        id,
        mask,
        queue,
        closed: false,
    }))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::task::{Context, Wake};

    struct ThreadWake(std::thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    fn complete(mut future: HostFuture<()>) -> Result<(), HostError> {
        let waker = Waker::from(Arc::new(ThreadWake(std::thread::current())));
        let mut cx = Context::from_waker(&waker);
        loop {
            if let Poll::Ready(result) = future.as_mut().poll(&mut cx) {
                return result;
            }
            std::thread::park();
        }
    }

    fn raise(number: libc::c_int) {
        // SAFETY: sends a signal whose handler a test installed to this process.
        unsafe {
            libc::raise(number);
        }
    }

    /// Takes `count` signals from `watch` as they arrive, failing after a generous deadline
    /// (delivery goes through the dispatcher thread), then checks that nothing else is queued.
    fn take(watch: &mut dyn SignalWatch, count: usize) -> Vec<Signal> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut taken = Vec::new();
        while taken.len() < count {
            match watch.try_next() {
                Some(signal) => taken.push(signal),
                None => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "only {taken:?} arrived"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
        }
        assert_eq!(watch.try_next(), None, "after {taken:?}");
        taken
    }

    // A raised signal reaches every watcher of it once however often it arrives unread, only
    // the watchers of it see it, and the queue keeps the order of arrival.
    #[test]
    fn delivers_to_each_watcher_once_in_order() {
        let mut first = watch(&[Signal::Usr2]).unwrap();
        let mut second = watch(&[Signal::Usr2, Signal::Winch]).unwrap();
        // Signals are delivered in order: once SIGWINCH reaches it, those raised before it
        // have reached every watcher.
        let mut marker = watch(&[Signal::Winch]).unwrap();
        raise(libc::SIGUSR2);
        complete(first.ready()).unwrap();
        complete(second.ready()).unwrap();
        assert_eq!(second.peek(), Some(Signal::Usr2));
        // Unread, the second SIGUSR2 is not queued again; SIGWINCH only reaches `second`.
        raise(libc::SIGUSR2);
        raise(libc::SIGWINCH);
        complete(marker.ready()).unwrap();
        assert_eq!(take(&mut *second, 2), [Signal::Usr2, Signal::Winch]);
        assert_eq!(take(&mut *first, 1), [Signal::Usr2]);
        // SIGWINCH comes before SIGUSR2 here, against the order of their numbers.
        raise(libc::SIGWINCH);
        raise(libc::SIGUSR2);
        assert_eq!(take(&mut *second, 2), [Signal::Winch, Signal::Usr2]);
        assert_eq!(take(&mut *first, 1), [Signal::Usr2]);
    }

    // Closing a watcher fails its pending wait and drops what it had queued.
    #[test]
    fn close_fails_the_wait() {
        let mut watcher = watch(&[Signal::Usr1]).unwrap();
        let ready = watcher.ready();
        watcher.close();
        let error = complete(ready).unwrap_err();
        assert_eq!(error.message, "the signal watcher is closed");
        assert_eq!(watcher.try_next(), None);
    }

    fn disposition(number: libc::c_int) -> usize {
        // SAFETY: only reads the disposition into a zeroed record.
        unsafe {
            let mut action = std::mem::zeroed::<libc::sigaction>();
            assert_eq!(libc::sigaction(number, std::ptr::null(), &mut action), 0);
            action.sa_sigaction
        }
    }

    // The first watcher of a signal installs the handler, and the last one to close puts the
    // replaced disposition back.
    #[test]
    fn last_close_restores_the_disposition() {
        let before = disposition(libc::SIGQUIT);
        let mut first = watch(&[Signal::Quit]).unwrap();
        let mut second = watch(&[Signal::Quit]).unwrap();
        assert_ne!(disposition(libc::SIGQUIT), before);
        first.close();
        assert_ne!(disposition(libc::SIGQUIT), before);
        second.close();
        assert_eq!(disposition(libc::SIGQUIT), before);
    }

    static CHAINED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

    extern "C" fn previous(number: i32) {
        CHAINED.store(number, Ordering::SeqCst);
    }

    // With no watcher of the signal, the handler calls the handler it replaced (an embedder's).
    #[test]
    fn unwatched_signal_chains_to_the_previous_handler() {
        let index = Signal::Hup.index();
        unix::set_previous(index, previous as *const () as usize, 0);
        unix::call_handler(libc::SIGHUP);
        assert_eq!(CHAINED.load(Ordering::SeqCst), libc::SIGHUP);
    }
}
