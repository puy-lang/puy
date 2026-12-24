//! The unit `TestExt.Offload`: work on threads of the host.
//! Compiled into the test runtime (`puy-testsuite`), and into the shared library of
//! `puy-test-extension`, which the same cases run with (`tests/shared_ext.rs`).

#[puy_ext::pascal_module(unit = "TestExt.Offload")]
pub mod test_ext_offload {
    use std::future::Future;

    use puy_ext::prelude::*;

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
