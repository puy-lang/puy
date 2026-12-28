//! The function table `task` (`docs/spec/c-abi.md` 8.5): the tasks an extension starts, and its
//! work on other threads. What it starts is a wait of the runtime, which the extension polls.

use std::ffi::c_void;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use puy_core::ext::{ExtLane, PasError, Value};
use puy_ext_abi::*;

use super::call::{Held, Running, State};
use super::core_table::{arguments, die, lossy, reference_of, slot};
use super::values;

pub(super) static TASK: PuyTask = PuyTask {
    size: size_of::<PuyTask>() as u32,
    revision: PUY_TASK_REVISION,
    spawn,
    set_wait_target,
    offload,
    lane_new,
    lane_run,
    lane_free,
};

/// Whether the library may start work now.
pub(super) fn starts(state: &State) -> bool {
    matches!(state.running(), Running::Function { .. } | Running::Poll)
}

// ---- The waits of the runtime (chapter 6) ----

pub(super) type Work = Pin<Box<dyn Future<Output = Result<Value, PasError>>>>;

/// A wait given to an extension, which points into it: there until its `drop`.
struct RuntimeWait {
    wait: PuyWait,
    /// `None` once it ended.
    work: Option<Work>,
}

/// The wait of `work`, which belongs to the extension from here on.
pub(super) fn wait_for(work: Work) -> *const PuyWait {
    let wait = Box::into_raw(Box::new(RuntimeWait {
        wait: PuyWait {
            size: size_of::<PuyWait>() as u32,
            reserved: 0,
            state: std::ptr::null_mut(),
            poll: Some(wait_poll),
            drop: Some(wait_drop),
            abandoned: None,
        },
        work: Some(work),
    }));
    // SAFETY: made above, and shown to nobody yet
    unsafe {
        (*wait).wait.state = wait.cast();
        &raw const (*wait).wait
    }
}

/// The wait of work an extension asked for wrongly: the isolate ends with `message`, whatever the
/// extension does with the wait.
pub(super) fn failed(state: &State, message: String) -> *const PuyWait {
    let e = PasError::Fatal { message };
    state.end_with(&e);
    wait_for(Box::pin(std::future::ready(Err(e))))
}

unsafe extern "C" fn wait_poll(
    _: *mut PuyIsolate,
    state: *mut c_void,
    waker: *const PuyWaker,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: the state `wait_for` made, not dropped yet, and a waker and a result that are there
    // until this returns, by the ABI. Only the field `work` is borrowed: the extension may read the
    // other one
    unsafe {
        let work = &mut (*state.cast::<RuntimeWait>()).work;
        let polled = match work {
            Some(w) => wakers::with_lent(waker, |waker| {
                w.as_mut().poll(&mut Context::from_waker(waker))
            }),
            None => Poll::Ready(Err(PasError::invalid_operation(
                "the wait was polled after it ended",
            ))),
        };
        let Poll::Ready(r) = polled else {
            return PUY_PENDING;
        };
        *work = None;
        let slot = slot(result);
        match r {
            Ok(v) => {
                slot.put(Held::of(v));
                PUY_OK
            }
            Err(e) => slot.put_failure(e),
        }
    }
}

/// Reads nothing of the isolate, which may have ended.
unsafe extern "C" fn wait_drop(_: *mut PuyIsolate, state: *mut c_void) {
    // SAFETY: the state `wait_for` made, dropped once
    drop(unsafe { Box::from_raw(state.cast::<RuntimeWait>()) });
}

// ---- Tasks ----

unsafe extern "C" fn spawn(
    isolate: *mut PuyIsolate,
    callable: u64,
    args: *const PuyValue,
    count: u32,
    flags: u32,
) -> *const PuyWait {
    // SAFETY: the isolate the extension was given, by the ABI
    let state = unsafe { State::from_ptr(isolate) };
    if !starts(state) {
        return std::ptr::null();
    }
    let f = reference_of(state, callable, "spawn");
    // SAFETY: values of the extension, by the ABI
    let args = unsafe { arguments(state, args, count) };
    if args.is_ok() && flags & !PUY_SPAWN_DETACHED != 0 {
        return failed(
            state,
            format!("the extension gave `spawn` the unknown flags {flags:#x}"),
        );
    }
    wait_for(match args {
        Ok(args) => {
            let detached = flags & PUY_SPAWN_DETACHED != 0;
            // Asked for only: the arguments of the function point into the heap of the VM (4.2)
            let call = state.with_ctx(|ctx| ctx.tasks().start(&f, args, detached));
            Box::pin(call.expect("a function or a `poll` runs"))
        }
        Err(e) => Box::pin(std::future::ready(Err(e))),
    })
}

unsafe extern "C" fn set_wait_target(isolate: *mut PuyIsolate, target: *const PuyStr) {
    // SAFETY: the isolate the extension was given, and a text of its own, by the ABI
    let (state, target) = unsafe { (State::from_ptr(isolate), target.as_ref().map(|t| lossy(*t))) };
    if let (Running::Function { .. }, Some(target)) = (state.running(), target) {
        state.with_ctx(|ctx| ctx.set_wait_target(target));
    }
}

// ---- Other threads ----

/// A job of an extension, which is dropped wherever this is.
struct Job(PuyJob);

// SAFETY: the ABI says that a job is run and dropped on any thread
unsafe impl Send for Job {}

impl Job {
    /// The job at `job`, which is the runtime's from here on.
    ///
    /// # Safety
    ///
    /// It is one the ABI allows.
    unsafe fn take(job: *const PuyJob, function: &str) -> Job {
        // SAFETY: the caller's promise
        match unsafe { values::sized(job) } {
            Some(j) if j.run.is_some() && j.reserved == 0 => Job(j),
            _ => die(&format!(
                "an extension called `{function}` with a job that is not valid"
            )),
        }
    }

    fn run(self) {
        let run = self.0.run.expect("checked when it was taken");
        // SAFETY: the function of the job, called once
        unsafe { run(self.0.data) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(drop) = self.0.drop {
            // SAFETY: the function of the job, called once, after `run` if that is called
            unsafe { drop(self.0.data) };
        }
    }
}

/// The wait for a job, which ends without a value.
fn done(job: impl Future<Output = Result<(), PasError>> + 'static) -> *const PuyWait {
    wait_for(Box::pin(async move { job.await.map(Value::from) }))
}

unsafe extern "C" fn offload(isolate: *mut PuyIsolate, job: *const PuyJob) -> *const PuyWait {
    // SAFETY: as in `spawn`
    let state = unsafe { State::from_ptr(isolate) };
    if !starts(state) {
        return std::ptr::null();
    }
    // SAFETY: a job of the extension, by the ABI
    let job = unsafe { Job::take(job, "offload") };
    let ran = state.with_ctx(|ctx| ctx.offload(move || job.run()));
    done(ran.expect("a function or a `poll` runs"))
}

unsafe extern "C" fn lane_new(
    isolate: *mut PuyIsolate,
    lane: *mut *mut PuyLane,
    result: *mut PuyResult,
) -> PuyStatus {
    // SAFETY: as in `spawn`, and a result of the runtime
    let (state, slot) = unsafe { (State::from_ptr(isolate), slot(result)) };
    if !starts(state) {
        return PUY_REFUSED;
    }
    let made = state.with_ctx(|ctx| ctx.lane());
    match made.expect("a function or a `poll` runs") {
        Ok(l) => {
            // SAFETY: where the extension wants the lane, by the ABI
            unsafe { lane.write(Box::into_raw(Box::new(l)).cast()) };
            PUY_OK
        }
        Err(e) => slot.put_failure(e),
    }
}

unsafe extern "C" fn lane_run(lane: *mut PuyLane, job: *const PuyJob) -> *const PuyWait {
    // SAFETY: a lane `lane_new` made, not freed yet, and a job of the extension, by the ABI
    let (lane, job) = unsafe { (&*lane.cast::<ExtLane>(), Job::take(job, "lane_run")) };
    done(lane.run(move || job.run()))
}

unsafe extern "C" fn lane_free(lane: *mut PuyLane) {
    if !lane.is_null() {
        // SAFETY: made by `lane_new`, and freed once, by the ABI
        drop(unsafe { Box::from_raw(lane.cast::<ExtLane>()) });
    }
}
