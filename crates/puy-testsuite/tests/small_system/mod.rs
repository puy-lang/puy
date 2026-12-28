//! A system with little memory, for the tests of what a refused allocation does
//! (`docs/design/host-interface.md` 3.8). Each test installs [`SmallSystem`] as its global
//! allocator and [`run`]s its program in a child process (as in `allocator.rs`), since a refusal
//! outside the mark of `puy_host::alloc` ends the process with F0003.

use std::alloc::{GlobalAlloc, Layout};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use puy_core::source::MemorySourceProvider;

/// The runtime's allocator on a system that has room for only `ROOM` large blocks.
pub struct SmallSystem;

/// The size from which a block is large: less than the data of the programs, more than
/// anything else they allocate.
pub const LARGE: usize = 1 << 20;
/// The number of large blocks there are.
static HELD: AtomicUsize = AtomicUsize::new(0);
static ROOM: AtomicUsize = AtomicUsize::new(usize::MAX);

/// More than any system gives: what the runtime's allocator is asked for instead of a large block
/// there is no room for, so that the refusal takes the runtime's own path.
const HUGE: usize = isize::MAX as usize - 4096;

// SAFETY: delegates to the runtime's allocator, with the size of the caller or, when there is no
// room, one the system refuses, so that no block is ever given with another size than asked for.
unsafe impl GlobalAlloc for SmallSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let large = layout.size() >= LARGE;
        let asked = if large && HELD.load(Ordering::Relaxed) >= ROOM.load(Ordering::Relaxed) {
            Layout::from_size_align(HUGE, layout.align()).unwrap_or(layout)
        } else {
            layout
        };
        let p = unsafe { puy_runtime_native::CountingAlloc.alloc(asked) };
        if large && !p.is_null() {
            HELD.fetch_add(1, Ordering::Relaxed);
        }
        p
    }

    // `realloc` keeps the default of `GlobalAlloc`, made of these two
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if layout.size() >= LARGE {
            HELD.fetch_sub(1, Ordering::Relaxed);
        }
        unsafe { puy_runtime_native::CountingAlloc.dealloc(ptr, layout) }
    }
}

/// Does `f` with room for `room` large blocks more than there are.
#[allow(dead_code, reason = "not every test that includes this module uses it")]
pub fn with_room<R>(room: usize, f: impl FnOnce() -> R) -> R {
    ROOM.store(HELD.load(Ordering::Relaxed) + room, Ordering::Relaxed);
    let result = f();
    ROOM.store(usize::MAX, Ordering::Relaxed);
    result
}

/// Compiles `program` and runs it with `args`, with room for `room` large blocks (what the
/// compiler and the isolate hold does not count).
#[allow(dead_code, reason = "not every test that includes this module uses it")]
pub fn run(program: &str, args: Vec<String>, room: usize) {
    run_with(program, args, room, |_| {});
}

/// [`run`] on the native host changed by `change`.
#[allow(dead_code, reason = "not every test that includes this module uses it")]
pub fn run_with(
    program: &str,
    args: Vec<String>,
    room: usize,
    change: impl FnOnce(&mut puy_host::HostSet),
) {
    run_extended(
        program,
        args,
        room,
        change,
        puy_runtime_native::extensions(),
    );
}

/// [`run_with`] in a runtime that has the extensions `extensions`.
pub fn run_extended(
    program: &str,
    args: Vec<String>,
    room: usize,
    change: impl FnOnce(&mut puy_host::HostSet),
    extensions: puy_core::ext::ExtensionSet,
) {
    let opts = puy_core::driver::CompileOptions {
        extensions: extensions.clone(),
        ..Default::default()
    };
    let mut provider = MemorySourceProvider::new();
    let out = puy_core::driver::compile("refused.pas", program.into(), &mut provider, &opts);
    let module = out
        .module
        .unwrap_or_else(|| panic!("{:?}", out.diagnostics));
    let module = puy_core::bytecode::Module::decode(&module, puy_core::VERSION).expect("module");
    let reactor = puy_runtime_native::Reactor::new().expect("reactor");
    let config = puy_core::vm::IsolateConfig {
        extensions,
        ..Default::default()
    };
    let mut host = puy_runtime_native::host_set(Some(&reactor));
    change(&mut host);
    let result = puy_runtime_native::run_module(
        Arc::new(module),
        host,
        reactor,
        config,
        std::iter::once("refused".to_string()).chain(args).collect(),
        |_| ROOM.store(HELD.load(Ordering::Relaxed) + room, Ordering::Relaxed),
        None,
    );
    ROOM.store(usize::MAX, Ordering::Relaxed);
    match result {
        Ok(puy_runtime_native::RunResult::Exit { program, .. }) => assert!(
            matches!(program.kind, puy_core::vm::ExitKind::Code(0)),
            "{program:?}"
        ),
        Ok(puy_runtime_native::RunResult::Fatal(e)) => panic!("{e:?}"),
        Err(e) => panic!("{e:?}"),
    }
}
