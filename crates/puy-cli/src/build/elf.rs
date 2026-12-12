//! The executables of ELF (Linux; `docs/spec/build.md` 2.5): the runtime with the `.puyc` and a
//! footer appended (the form is in `puy_runtime_native::payload`, which the runtime reads).

/// The runtime's bytes `runtime` with `puyc` attached.
pub fn attach(runtime: &[u8], puyc: &[u8]) -> Vec<u8> {
    crate::runtime::payload::attach(runtime, puyc)
}
