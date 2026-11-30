//! The Rust part of `Puy.Platform`: the unit `Puy.Platform.Native`, which the Pascal unit uses in
//! its `implementation` part (specification: `docs/spec/stdlib/Puy.Platform/README.md`).
//!
//! `TCapabilities` answers with what the isolate's `HostSet` has: each capability present, or
//! why it is missing (`docs/design/stdlib.md` 3.4.2).

#[puy_ext::pascal_module(unit = "Puy.Platform.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use puy_ext::{Absent, Capability};

    // The ordinals of `TCapability`. The VM supplies `Isolates` separately from the
    // capabilities in `HostSet` (docs/spec/isolates.md 16, 17.6).
    const PASCAL_ORDER: [Option<Capability>; 10] = [
        Some(Capability::Console),
        Some(Capability::Env),
        Some(Capability::Clock),
        Some(Capability::Random),
        Some(Capability::Memory),
        Some(Capability::Fs),
        Some(Capability::Os),
        None,
        Some(Capability::Process),
        Some(Capability::Net),
    ];

    /// The state of the capability `index` (an ordinal of `TCapability`), as an ordinal
    /// of `TCapabilityStatus`: 0 present, 1 unsupported, 2 not permitted.
    #[pascal_function]
    pub fn capability_status(ctx: &mut CallCtx<'_>, index: i32) -> Result<i32, PasError> {
        let cap = usize::try_from(index)
            .ok()
            .and_then(|i| PASCAL_ORDER.get(i).copied())
            .ok_or_else(|| PasError::range_error(format!("{index} is not a capability")))?;
        let Some(cap) = cap else {
            return Ok(if ctx.host().isolates.is_some() { 0 } else { 1 });
        };
        Ok(match ctx.host().absent(cap) {
            None => 0,
            Some(Absent::Unsupported) => 1,
            Some(Absent::NoPermission) => 2,
        })
    }

    /// How many isolates can run at once (`TCapabilities.ParallelThreads`;
    /// `docs/spec/isolates.md` 17.6): what the isolate host says, at least 1, and 1 without one.
    #[pascal_function]
    pub fn parallel_threads(ctx: &mut CallCtx<'_>) -> Result<i32, PasError> {
        let n = ctx.host().isolates.as_ref().map_or(1, |h| h.parallelism());
        Ok(i32::try_from(n.max(1)).unwrap_or(i32::MAX))
    }

    /// The ordinal of the actual backend in `Puy.Platform.TIOBackend`.
    #[pascal_function]
    pub fn io_backend(ctx: &mut CallCtx<'_>) -> Result<i32, PasError> {
        Ok(ctx.host().io_backend as i32)
    }
}
