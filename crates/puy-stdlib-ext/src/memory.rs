//! Large allocations that fail with `EOutOfMemory` instead of ending the process
//! (`docs/spec/stdlib/Puy.Imaging/README.md` 5.2). An allocation by Rust that goes over the limit
//! of the process is fatal (requirements §5.12), so [`check`] compares what is left first;
//! without limits, the allocator may still refuse in [`reserve`], under the mark that makes the
//! runtime's allocator return the refusal (`docs/design/host-interface.md` 3.8).

use puy_ext::prelude::*;

/// Fails unless `bytes` fit in what is left of the limits of the process and of the isolate.
pub fn check(ctx: &mut CallCtx<'_>, bytes: i64) -> Result<(), PasError> {
    let process = ctx
        .host()
        .memory
        .as_deref()
        .map_or(-1, crate::puy_runtime::available);
    let isolate = ctx.isolate_memory();
    let isolate = isolate
        .limit
        .map(|limit| limit.saturating_sub(isolate.used));
    if fits(bytes, process, isolate) {
        Ok(())
    } else {
        Err(out_of_memory())
    }
}

/// Whether `bytes` fit in what is left to the process (-1: no limit) and to the isolate (`None`:
/// no limit).
fn fits(bytes: i64, process: i64, isolate: Option<usize>) -> bool {
    (process < 0 || bytes <= process)
        && isolate.is_none_or(|left| usize::try_from(bytes).is_ok_and(|bytes| bytes <= left))
}

/// An empty buffer with room for `count` values.
pub fn reserve<T>(count: usize) -> Result<Vec<T>, PasError> {
    let mut buffer = Vec::new();
    puy_ext::fallible(|| buffer.try_reserve_exact(count)).map_err(|_| out_of_memory())?;
    Ok(buffer)
}

/// A buffer of `count` times `value`, as [`reserve`].
pub fn filled<T: Clone>(count: usize, value: T) -> Result<Vec<T>, PasError> {
    let mut buffer = reserve(count)?;
    buffer.resize(count, value);
    Ok(buffer)
}

pub fn out_of_memory() -> PasError {
    PasError::new("EOutOfMemory", "out of memory")
}

#[cfg(test)]
mod tests {
    use super::fits;

    // The smaller of the two limits decides, and exactly what is left still fits. No runtime
    // the cases run on has a limit of the process, so they cannot show it.
    #[test]
    fn both_limits_are_compared() {
        for (bytes, process, isolate, expected) in [
            (100, -1, None, true),
            (100, 100, None, true),
            (101, 100, None, false),
            (100, -1, Some(100), true),
            (101, -1, Some(100), false),
            (100, 99, Some(200), false),
            (100, 200, Some(99), false),
            (1, 0, None, false),
        ] {
            assert_eq!(
                fits(bytes, process, isolate),
                expected,
                "{bytes} in {process} and {isolate:?}"
            );
        }
    }
}
