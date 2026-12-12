//! The executable `puy` (requirements §9): the command with the extensions of the standard
//! library. A custom `puy` calls `puy::main_with` instead (`docs/spec/build.md` 6).

#[global_allocator]
static ALLOC: puy::CountingAlloc = puy::CountingAlloc;

fn main() -> std::process::ExitCode {
    puy::main()
}
