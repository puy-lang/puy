//! The runtime's threads (`docs/design/tasks.md` 3.2, `docs/spec/tasks.md` 3, 11): the pool
//! the file operations run on, one per process and shared by the isolates, a pool without a
//! limit for the waits of `TPoll` with another backend than the reactor's, and one thread each
//! for writing standard output, writing standard error and reading standard input, which keeps
//! their order.
//!
//! A call made with the host's mark "may be done where it is called" (`HostSet::inline`: the
//! isolate has no other task) is done at once on the isolate's thread, as before the threads
//! existed: no thread is started for a program that never runs two tasks. Otherwise the work is
//! handed to a thread and the call returns a `Future` the thread completes, waking the task. WASI
//! has no threads: there every call is done at once.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use puy_host::{HostFuture, InlineHint, Offload};

/// The completion of work done on a thread: its result once there, and the `Waker` of the task
/// waiting for it.
struct Slot<T> {
    result: Option<T>,
    waker: Option<Waker>,
}

/// The `Future` of work handed to a thread. It counts as a wait of the isolate's thread for
/// work outside it ([`Pending`]) until its result is taken or it is dropped.
pub(crate) struct Done<T> {
    slot: Arc<Mutex<Slot<T>>>,
    pending: Option<Pending>,
}

impl<T> Future for Done<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let this = self.get_mut();
        let mut slot = this.slot.lock().unwrap_or_else(|e| e.into_inner());
        match slot.result.take() {
            Some(r) => {
                this.pending = None;
                Poll::Ready(r)
            }
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// The `Future` of work done at once or handed to a thread.
pub(crate) enum Work<T> {
    Now(Option<T>),
    // WASI has no threads to hand work to
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    Later(Done<T>),
}

impl<T> Future for Work<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        match self.get_mut() {
            Work::Now(r) => Poll::Ready(r.take().expect("work polled after completion")),
            Work::Later(d) => Pin::new(d).poll(cx),
        }
    }
}

// Nothing of it is pinned: `Done` holds an `Arc`, and the value of `Now` is moved out
impl<T> Unpin for Work<T> {}
impl<T> Unpin for Done<T> {}

std::thread_local! {
    /// The number of waits of this thread's isolate for work outside it, by [`Ends`].
    static PENDING: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
    /// When the isolate on this thread last did I/O ([`stir`]).
    static STIRRED: std::cell::Cell<Option<std::time::Instant>> =
        const { std::cell::Cell::new(None) };
}

/// The isolate on this thread does I/O (it starts or ends an operation, starts a wait, closes a
/// source, or signals a child), which may end one of its waits soon ([`last_io`]).
// WASI has no threads: nothing waits there
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) fn stir() {
    STIRRED.with(|s| s.set(Some(std::time::Instant::now())));
}

/// When the isolate on this thread last did I/O ([`stir`]).
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) fn last_io() -> Option<std::time::Instant> {
    STIRRED.with(|s| s.get())
}

/// Whether the work a [`Pending`] waits for ends of itself.
#[derive(Clone, Copy)]
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) enum Ends {
    /// The runtime's own work that always ends: starting a child, a file or name operation,
    /// a write to the console.
    Surely,
    /// What may never end or take long: an extension's job (`Offload`), the end of a child, a
    /// wait of `TPoll`.
    Maybe,
}

/// A wait of the isolate on this thread for I/O or work outside it: a job on another thread
/// (the runtime's or an extension's, such as the cryptography of a TLS handshake), a child
/// process to start or end. Made and dropped on the isolate's thread (it is not `Send`).
pub(crate) struct Pending {
    ends: Ends,
    _thread: std::marker::PhantomData<*const ()>,
}

#[cfg_attr(target_family = "wasm", allow(dead_code))]
impl Pending {
    pub(crate) fn new(ends: Ends) -> Pending {
        PENDING.with(|n| {
            let mut counts = n.get();
            counts[ends as usize] += 1;
            n.set(counts);
        });
        stir();
        Pending {
            ends,
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.with(|n| {
            let mut counts = n.get();
            counts[self.ends as usize] -= 1;
            n.set(counts);
        });
    }
}

/// The number of [`Pending`] waits of this thread for work that ends of itself, and for work
/// that may not.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) fn pending() -> (usize, usize) {
    let [surely, maybe] = PENDING.with(|n| n.get());
    (surely, maybe)
}

/// The result channel of a job and the future that receives it.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn completion<T: Send + 'static>(ends: Ends) -> (impl FnOnce(T) + Send, Done<T>) {
    let pending = Some(Pending::new(ends));
    let slot = Arc::new(Mutex::new(Slot {
        result: None,
        waker: None,
    }));
    let done = Arc::clone(&slot);
    let finish = move |result| {
        let waker = {
            let mut s = done.lock().unwrap_or_else(|e| e.into_inner());
            s.result = Some(result);
            s.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    };
    (finish, Done { slot, pending })
}

/// A job for a thread, with the slot its result goes to (the task is woken once it is there).
#[cfg(not(target_family = "wasm"))]
fn job<T: Send + 'static>(
    ends: Ends,
    f: impl FnOnce() -> T + Send + 'static,
) -> (Box<dyn FnOnce() + Send>, Done<T>) {
    let (finish, done) = completion(ends);
    (Box::new(|| finish(f())), done)
}

#[cfg(not(target_family = "wasm"))]
mod threads {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex, OnceLock};

    type Job = Box<dyn FnOnce() + Send>;

    /// The number of threads of the pool set with [`set_io_threads`] (0: not set).
    static IO_THREADS: AtomicUsize = AtomicUsize::new(0);

    /// The environment variable that sets the number of threads of the pool.
    pub const IO_THREADS_VAR: &str = "PUY_IO_THREADS";

    /// Sets how many threads the pool of file operations may start (at least 1). Threads already
    /// started stay; it takes effect as more are needed.
    pub fn set_io_threads(n: usize) {
        IO_THREADS.store(n.max(1), Ordering::Relaxed);
    }

    /// The number of threads the pool may start: [`set_io_threads`], else `max(4, available
    /// parallelism)`.
    pub fn io_threads() -> usize {
        let n = IO_THREADS.load(Ordering::Relaxed);
        if n > 0 {
            return n;
        }
        let n = default_io_threads();
        // The first value taken is kept
        match IO_THREADS.compare_exchange(0, n, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => n,
            Err(set) => set,
        }
    }

    /// The number of threads of the pool when it is not set: `max(4, available parallelism)`.
    pub fn default_io_threads() -> usize {
        crate::available_parallelism().max(4)
    }

    /// The number of threads the environment variable [`IO_THREADS_VAR`] asks for (`value`, if
    /// set): a positive integer, or the message of a value that is not one
    /// (`docs/spec/tasks.md` 3; the `puy` command reports it as F0006).
    pub fn io_threads_setting(value: Option<&std::ffi::OsStr>) -> Result<Option<usize>, String> {
        count_setting(IO_THREADS_VAR, value)
    }

    /// The number the environment variable `var` asks for (`value`, if set): a positive integer,
    /// or the message of a value that is not one (F0006; requirements §9.8).
    pub fn count_setting(
        var: &str,
        value: Option<&std::ffi::OsStr>,
    ) -> Result<Option<usize>, String> {
        let Some(v) = value else {
            return Ok(None);
        };
        match v.to_str().and_then(|t| t.trim().parse::<usize>().ok()) {
            Some(n) if n > 0 => Ok(Some(n)),
            _ => Err(crate::settings::invalid_setting(
                var,
                format!(
                    "expected a positive integer, found `{}`",
                    v.to_string_lossy()
                ),
            )),
        }
    }

    struct PoolState {
        jobs: VecDeque<Job>,
        threads: usize,
        idle: usize,
    }

    /// A pool of threads started as jobs come. The pool of the file operations has up to
    /// [`io_threads`]; past that, jobs wait in the queue. The pool of the waits that may never
    /// end (`TPoll` with another backend than the reactor's) has no limit, so that they hold up
    /// neither the file operations nor each other; its idle threads are used again.
    struct Pool {
        name: &'static str,
        state: Mutex<PoolState>,
        cond: Condvar,
    }

    impl Pool {
        fn new(name: &'static str) -> Pool {
            Pool {
                name,
                state: Mutex::new(PoolState {
                    jobs: VecDeque::new(),
                    threads: 0,
                    idle: 0,
                }),
                cond: Condvar::new(),
            }
        }
    }

    fn pool() -> &'static Pool {
        static POOL: OnceLock<Pool> = OnceLock::new();
        POOL.get_or_init(|| Pool::new("puy-io"))
    }

    fn waits() -> &'static Pool {
        static WAITS: OnceLock<Pool> = OnceLock::new();
        WAITS.get_or_init(|| Pool::new("puy-wait"))
    }

    /// Runs `job` on a thread of the pool without a limit (a wait that may never end): an idle
    /// thread for each job queued, else a new one. A job never waits behind another, and is never
    /// run on the caller's thread (it would never be woken there); without a thread for it, the
    /// error.
    pub fn submit_wait(job: Job) -> std::io::Result<()> {
        let pool = waits();
        let mut s = pool.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.jobs.len() < s.idle {
            s.jobs.push_back(job);
            pool.cond.notify_one();
            return Ok(());
        }
        s.threads += 1;
        drop(s);
        let started = std::thread::Builder::new()
            .name(pool.name.into())
            .spawn(move || {
                job();
                worker(pool);
            });
        if let Err(err) = started {
            pool.state.lock().unwrap_or_else(|e| e.into_inner()).threads -= 1;
            return Err(err);
        }
        Ok(())
    }

    /// Runs `job` on the blocking pool, returning it if no worker can be started.
    pub fn submit(job: Job) -> Result<(), (std::io::Error, Job)> {
        let pool = pool();
        let mut s = pool.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.idle == 0 && s.threads < io_threads() {
            match std::thread::Builder::new()
                .name(pool.name.into())
                .spawn(|| worker(pool))
            {
                Ok(_) => s.threads += 1,
                Err(err) if s.threads == 0 => return Err((err, job)),
                Err(_) => {} // Existing workers can still drain the queue.
            }
        }
        s.jobs.push_back(job);
        pool.cond.notify_one();
        Ok(())
    }

    fn worker(pool: &'static Pool) {
        loop {
            let job = {
                let mut s = pool.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(job) = s.jobs.pop_front() {
                        break job;
                    }
                    s.idle += 1;
                    s = pool.cond.wait(s).unwrap_or_else(|e| e.into_inner());
                    s.idle -= 1;
                }
            };
            job();
        }
    }

    struct SerialState {
        jobs: VecDeque<Job>,
        /// A job is running (on the thread, or at once on the caller's).
        busy: bool,
        started: bool,
    }

    /// A thread that runs its jobs one after another, in the order they came (standard output,
    /// standard error, standard input).
    pub struct Serial {
        name: &'static str,
        state: Mutex<SerialState>,
        cond: Condvar,
    }

    impl Serial {
        pub const fn new(name: &'static str) -> Serial {
            Serial {
                name,
                state: Mutex::new(SerialState {
                    jobs: VecDeque::new(),
                    busy: false,
                    started: false,
                }),
                cond: Condvar::new(),
            }
        }

        /// Runs `f` at once on this thread, after the jobs handed to the thread before it (so
        /// that the order holds).
        pub fn now<T>(&self, f: impl FnOnce() -> T) -> T {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            while s.busy || !s.jobs.is_empty() {
                s = self.cond.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            s.busy = true;
            drop(s);
            let r = f();
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.busy = false;
            self.cond.notify_all();
            r
        }

        /// Hands `job` to the thread (started on first use).
        pub fn submit(&'static self, job: Job) {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.jobs.push_back(job);
            if !s.started {
                let started = std::thread::Builder::new()
                    .name(self.name.into())
                    .spawn(move || self.run());
                if started.is_err() {
                    let job = s.jobs.pop_back().expect("pushed above");
                    drop(s);
                    return self.now(job);
                }
                s.started = true;
            }
            self.cond.notify_all();
        }

        fn run(&self) {
            loop {
                let job = {
                    let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if !s.busy
                            && let Some(job) = s.jobs.pop_front()
                        {
                            s.busy = true;
                            break job;
                        }
                        s = self.cond.wait(s).unwrap_or_else(|e| e.into_inner());
                    }
                };
                job();
                let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                s.busy = false;
                self.cond.notify_all();
            }
        }
    }
}

#[cfg(not(target_family = "wasm"))]
pub use threads::{
    IO_THREADS_VAR, Serial, count_setting, default_io_threads, io_threads, io_threads_setting,
    set_io_threads,
};

/// Whether [`blocking`] does its work before it returns: when `inline` (the isolate has no other
/// task), and on WASI, which has no threads, always.
pub(crate) fn at_once(inline: bool) -> bool {
    cfg!(target_family = "wasm") || inline
}

/// Does `f` on a thread of the pool, or before it returns ([`at_once`]).
pub(crate) fn blocking<T: Send + 'static>(
    inline: bool,
    f: impl FnOnce() -> T + Send + 'static,
) -> Work<T> {
    #[cfg(not(target_family = "wasm"))]
    if !at_once(inline) {
        let (run, done) = job(Ends::Surely, f);
        if let Err((_, run)) = threads::submit(run) {
            run();
        }
        return Work::Later(done);
    }
    let _ = inline;
    Work::Now(Some(f()))
}

pub(crate) struct NativeOffload(pub(crate) InlineHint);

impl Offload for NativeOffload {
    fn run(&self, f: Box<dyn FnOnce() + Send>) -> HostFuture<()> {
        #[cfg(not(target_family = "wasm"))]
        if !self.0.get() {
            let (run, done) = job(Ends::Maybe, f);
            return match threads::submit(run) {
                Ok(()) => Box::pin(async move {
                    done.await;
                    Ok(())
                }),
                Err((err, _)) => puy_host::ready(Err(puy_host::HostError::from_io(&err))),
            };
        }
        Box::pin(blocking(self.0.get(), move || {
            f();
            Ok(())
        }))
    }

    fn lane(&self) -> Result<Box<dyn puy_host::Lane>, puy_host::HostError> {
        #[cfg(not(target_family = "wasm"))]
        return match NativeLane::start() {
            Ok(lane) => Ok(Box::new(lane)),
            Err(err) => Err(puy_host::HostError::from_io(&err)),
        };
        #[cfg(target_family = "wasm")]
        Ok(Box::new(puy_host::InlineLane))
    }
}

/// The number of the next lane, for the name of its thread (`puy-lane-<number>`).
#[cfg(not(target_family = "wasm"))]
static LANES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A thread of its own that runs the jobs put on it in order (`Offload::lane`;
/// `docs/design/data.md` 5.1). Dropping it closes the queue: the thread runs what is left on it,
/// then ends.
#[cfg(not(target_family = "wasm"))]
struct NativeLane {
    jobs: std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
}

#[cfg(not(target_family = "wasm"))]
impl NativeLane {
    fn start() -> std::io::Result<NativeLane> {
        let (jobs, queue) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let number = LANES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::thread::Builder::new()
            .name(format!("puy-lane-{number}"))
            .spawn(move || {
                for job in queue {
                    job();
                }
            })?;
        Ok(NativeLane { jobs })
    }
}

#[cfg(not(target_family = "wasm"))]
impl puy_host::Lane for NativeLane {
    fn run(&self, f: Box<dyn FnOnce() + Send>) -> HostFuture<()> {
        let (run, done) = job(Ends::Maybe, f);
        match self.jobs.send(run) {
            Ok(()) => Box::pin(async move {
                done.await;
                Ok(())
            }),
            // The thread ends before the queue is closed only if a job panicked, which stops
            // the process in a release build (requirements §5.10)
            Err(_) => puy_host::ready(Err(puy_host::HostError::new(
                puy_host::HostErrorKind::Other,
                "the lane's thread has ended",
            ))),
        }
    }
}

/// Does `f` on a thread of the pool without a limit: a wait that may never end until it is woken
/// (`TPoll` with another backend than the reactor's; `docs/design/net.md` 9.3).
#[cfg(not(target_family = "wasm"))]
pub(crate) fn waiting<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<Work<T>> {
    let (run, done) = job(Ends::Maybe, f);
    threads::submit_wait(run)?;
    Ok(Work::Later(done))
}

/// Does `f` on the thread `serial` (after its earlier jobs), or at once on this thread when
/// `inline` (still after the jobs handed to the thread before; on WASI, always at once).
#[cfg(not(target_family = "wasm"))]
pub(crate) fn serial<T: Send + 'static>(
    serial: &'static Serial,
    inline: bool,
    f: impl FnOnce() -> T + Send + 'static,
) -> Work<T> {
    if inline {
        return Work::Now(Some(serial.now(f)));
    }
    let (run, done) = job(Ends::Surely, f);
    serial.submit(run);
    Work::Later(done)
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::ffi::OsStr;

    use super::io_threads_setting;

    /// Polls `fut` until it is ready, parking the thread between polls (its waker unparks it).
    fn block_on<F: std::future::Future + Unpin>(mut fut: F) -> F::Output {
        struct Unpark(std::thread::Thread);
        impl std::task::Wake for Unpark {
            fn wake(self: std::sync::Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = std::task::Waker::from(std::sync::Arc::new(Unpark(std::thread::current())));
        let mut cx = std::task::Context::from_waker(&waker);
        loop {
            if let std::task::Poll::Ready(r) = std::pin::Pin::new(&mut fut).poll(&mut cx) {
                return r;
            }
            std::thread::park();
        }
    }

    // Without the host's mark, a file operation runs on a thread of the pool, not the caller's
    // (docs/spec/tasks.md 3); the CLI case `tasks_file_wait` cannot tell the two apart.
    #[test]
    fn blocking_without_mark_runs_on_pool_thread() {
        let caller = std::thread::current().id();
        let work = super::blocking(false, || std::thread::current().id());
        assert!(matches!(work, super::Work::Later(_)));
        assert_ne!(block_on(work), caller);
    }

    // With the mark, it is done at once on the caller's thread (docs/spec/tasks.md 3).
    #[test]
    fn blocking_with_mark_runs_at_once() {
        let caller = std::thread::current().id();
        let work = super::blocking(true, || std::thread::current().id());
        assert!(matches!(work, super::Work::Now(Some(_))));
        assert_eq!(block_on(work), caller);
    }

    // A lane runs every job on one thread of its own, not the caller's, even with the host's
    // mark "may be done where it is called" (docs/design/data.md 5.1).
    #[test]
    fn lane_runs_jobs_on_one_thread_of_its_own() {
        use puy_host::Offload;
        let inline = puy_host::InlineHint::default();
        inline.set(true);
        let lane = super::NativeOffload(inline)
            .lane()
            .expect("a thread can be started");
        let caller = std::thread::current().id();
        let ids: Vec<_> = (0..3)
            .map(|_| {
                let (tx, rx) = std::sync::mpsc::channel();
                block_on(lane.run(Box::new(move || {
                    tx.send(std::thread::current().id()).expect("receiver kept");
                })))
                .expect("the lane's thread runs");
                rx.recv().expect("the job ran")
            })
            .collect();
        assert_ne!(ids[0], caller);
        assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    }

    // Jobs put on a lane run in the order they were put, and two lanes are two threads.
    #[test]
    fn lane_keeps_order_and_lanes_are_separate() {
        use puy_host::Offload;
        let offload = super::NativeOffload(puy_host::InlineHint::default());
        let (a, b) = (
            offload.lane().expect("thread"),
            offload.lane().expect("thread"),
        );
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut waits = Vec::new();
        for i in 0..20 {
            let seen = std::sync::Arc::clone(&seen);
            waits.push(a.run(Box::new(move || {
                seen.lock().expect("not poisoned").push(i);
            })));
        }
        for w in waits {
            block_on(w).expect("the lane's thread runs");
        }
        assert_eq!(
            *seen.lock().expect("not poisoned"),
            (0..20).collect::<Vec<_>>()
        );
        let id = |lane: &dyn puy_host::Lane| {
            let (tx, rx) = std::sync::mpsc::channel();
            block_on(lane.run(Box::new(move || {
                tx.send(std::thread::current().id()).expect("receiver kept");
            })))
            .expect("the lane's thread runs");
            rx.recv().expect("the job ran")
        };
        assert_ne!(id(a.as_ref()), id(b.as_ref()));
    }

    // Dropping a lane lets its thread finish the jobs already put on it (docs/design/data.md
    // 5.1), even when nobody waits for them.
    #[test]
    fn dropped_lane_finishes_its_jobs() {
        use puy_host::Offload;
        let lane = super::NativeOffload(puy_host::InlineHint::default())
            .lane()
            .expect("a thread can be started");
        let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        drop(lane.run(Box::new(move || {
            gate_rx.recv().expect("the gate is opened");
        })));
        drop(lane.run(Box::new(move || {
            done_tx.send("finished").expect("receiver kept");
        })));
        drop(lane);
        gate_tx.send(()).expect("the first job waits");
        assert_eq!(
            done_rx.recv_timeout(std::time::Duration::from_secs(10)),
            Ok("finished")
        );
    }

    // The OS file system says it is the OS's own (docs/design/data.md 7.1).
    #[test]
    fn std_fs_is_native_os() {
        use puy_host::Fs;
        assert!(crate::fs::StdFs::default().is_native_os());
    }

    // `PUY_IO_THREADS` takes a positive integer; anything else is the message of F0006, not the
    // default (requirements §9.8).
    #[test]
    fn io_threads_setting_takes_positive_integers() {
        assert_eq!(io_threads_setting(None), Ok(None));
        assert_eq!(io_threads_setting(Some(OsStr::new("8"))), Ok(Some(8)));
        for bad in ["0", "-1", "four", ""] {
            assert_eq!(
                io_threads_setting(Some(OsStr::new(bad))),
                Err(format!(
                    "invalid runtime setting `PUY_IO_THREADS`: expected a positive integer, found `{bad}`"
                )),
                "{bad}"
            );
        }
    }

    // `PUY_PARALLEL_THREADS` takes the same values, and its message names it
    // (docs/spec/isolates.md 17.6).
    #[test]
    fn parallel_threads_setting_takes_positive_integers() {
        use crate::parallel_threads_setting;
        assert_eq!(parallel_threads_setting(None), Ok(None));
        assert_eq!(parallel_threads_setting(Some(OsStr::new("2"))), Ok(Some(2)));
        assert_eq!(
            parallel_threads_setting(Some(OsStr::new("0"))),
            Err(
                "invalid runtime setting `PUY_PARALLEL_THREADS`: expected a positive integer, found `0`"
                    .to_string()
            )
        );
    }
}
