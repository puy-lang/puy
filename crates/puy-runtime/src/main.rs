//! The executable `puy-runtime` (`docs/spec/build.md` 1): the runtime with the extensions of the
//! standard library.

#[global_allocator]
static ALLOC: puy_runtime::CountingAlloc = puy_runtime::CountingAlloc;

fn main() -> std::process::ExitCode {
    puy_runtime::main_with(Vec::new())
}
