//! The unit `TestExt.Offload`: work on threads of the host.
//! Compiled into the test runtime (`puy-testsuite`), and into the shared library of
//! `puy-test-extension`, which the same cases run with (`tests/shared_ext.rs`).

#[puy_ext::pascal_module(unit = "TestExt.Offload")]
pub mod test_ext_offload {
    use std::future::Future;

    use puy_ext::prelude::*;

    #[pascal_callback(name = "TOffloadFunc")]
    pub type OffloadFunc = fn(x: i32) -> i32;

    /// Simulates blocking Rust work and returns its value to Pascal.
    #[pascal_function(cancel = "detach")]
    pub fn offload_answer(
        ctx: &mut CallCtx<'_>,
        delay_ms: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        ctx.offload(move || {
            if delay_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
            }
            42
        })
    }

    /// Starts a task that calls `F(1)` (with `ctx.tasks` when `later`), then hands out a job: the
    /// result of the task, and whether the job ran on a thread that is not the isolate's, as it must
    /// when the task could run meanwhile.
    #[pascal_function(cancel = "detach")]
    pub fn spawn_then_offload(
        ctx: &mut CallCtx<'_>,
        f: PasFn<OffloadFunc>,
        later: bool,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let args = vec![Value::from(1)];
        let call = if later {
            ctx.tasks().spawn_call(&f, args)
        } else {
            ctx.spawn_call(&f, args)
        };
        let job = ctx.offload(|| std::thread::current().id());
        let isolate = std::thread::current().id();
        async move {
            let off = job.await? != isolate;
            let got = call.await?.as_int();
            Ok(format!("{got:?}, off the isolate: {off}"))
        }
    }

    /// Starts a detached task that calls `F(1)`, and waits for a job of `delay_ms` before it looks
    /// at the task: a call abandoned meanwhile still holds the task's future.
    #[pascal_function(cancel = "detach")]
    pub fn offload_then_task(
        ctx: &mut CallCtx<'_>,
        f: PasFn<OffloadFunc>,
        delay_ms: i32,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.spawn_detached(&f, vec![Value::from(1)]);
        let job = ctx.offload(move || {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
        });
        async move {
            job.await?;
            call.await.map(|_| ())
        }
    }

    /// Waits for a detached task that calls `F(1)`, then starts one with a text for the `Integer`,
    /// whether or not the caller was canceled meanwhile (cancel mode `complete`).
    #[pascal_function(cancel = "complete")]
    pub fn spawn_wrongly_after(
        ctx: &mut CallCtx<'_>,
        f: PasFn<OffloadFunc>,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let first = ctx.spawn_detached(&f, vec![Value::from(1)]);
        let tasks = ctx.tasks();
        async move {
            first.await?;
            let second = tasks.spawn_detached(&f, vec![Value::from("one")]);
            second.await.map(|_| ())
        }
    }

    /// Runs two jobs on a lane of its own, the first after `delay_ms`, and tells whether both ran
    /// on one thread that is not the isolate's (`docs/spec/extensions.md` 5.8).
    #[pascal_function(cancel = "detach")]
    pub fn lane_threads(
        ctx: &mut CallCtx<'_>,
        delay_ms: i32,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let lane = ctx.lane();
        let isolate = std::thread::current().id();
        Box::pin(async move {
            let lane = lane?;
            let first = lane
                .run(move || {
                    if delay_ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
                    }
                    std::thread::current().id()
                })
                .await?;
            let second = lane.run(|| std::thread::current().id()).await?;
            Ok(format!(
                "one thread: {}, off the isolate: {}",
                first == second,
                first != isolate
            ))
        })
    }
}
