//! What the global allocator wrapper counts (`docs/design/host-interface.md` 3.8), compared to the
//! byte. The usage is that of the whole process, so this file has no test harness
//! (`harness = false`) and measures on the only thread: the harness runs a test on a thread of its
//! own even with `--test-threads=1`, and its main thread allocates (144 bytes on 64-bit Linux) when
//! it starts to wait for the result, which can fall between two readings.

use std::alloc::Layout;

use puy_host::MemoryStats;

#[global_allocator]
static ALLOC: puy_runtime_native::CountingAlloc = puy_runtime_native::CountingAlloc;

// A failed assertion panics on the main thread, and the exit code fails the test. The arguments
// (the filter of `cargo test`) are ignored: the measurements take no time.
fn main() {
    resizing_counts_only_the_difference();
    println!("test resizing_counts_only_the_difference ... ok");
    small_blocks_count_the_size_asked_for();
    println!("test small_blocks_count_the_size_asked_for ... ok");
}

// Resizing a block moves the usage by the difference of the sizes, and growing it never
// counts the old and the new block at once (the peak stays below old + new), as it did when
// `realloc` allocated anew and copied.
fn resizing_counts_only_the_difference() {
    const MIB: usize = 1 << 20;
    let mem = puy_runtime_native::ProcessMemory;
    let old = Layout::from_size_align(64 * MIB, 8).unwrap();
    // SAFETY: the block is resized and freed with the layout of its current size
    unsafe {
        let p = std::alloc::alloc(old);
        assert!(!p.is_null());
        let before = mem.current().unwrap();
        let q = std::alloc::realloc(p, old, 128 * MIB);
        assert!(!q.is_null());
        assert_eq!(mem.current().unwrap(), before + 64 * MIB);
        assert!(
            mem.peak().unwrap() < before + 128 * MIB,
            "peak {} before {before}",
            mem.peak().unwrap()
        );
        let grown = Layout::from_size_align(128 * MIB, 8).unwrap();
        let r = std::alloc::realloc(q, grown, MIB);
        assert!(!r.is_null());
        assert_eq!(mem.current().unwrap(), before - 63 * MIB);
        std::alloc::dealloc(r, Layout::from_size_align(MIB, 8).unwrap());
    }
}

// Small blocks count the size asked for, and freeing one brings the usage back even where the
// wrapper keeps the block for reuse (the cache per thread of the musl builds; §5.12 does not
// count the kept blocks). Resizing inside a class and out of it moves the usage by the
// difference.
fn small_blocks_count_the_size_asked_for() {
    let mem = puy_runtime_native::ProcessMemory;
    let before = mem.current().unwrap();
    // SAFETY: each block is resized and freed with the layout of its current size
    unsafe {
        let p = std::alloc::alloc(Layout::from_size_align(20, 8).unwrap());
        assert!(!p.is_null());
        assert_eq!(mem.current().unwrap(), before + 20);
        let q = std::alloc::realloc(p, Layout::from_size_align(20, 8).unwrap(), 30);
        assert_eq!(mem.current().unwrap(), before + 30);
        let r = std::alloc::realloc(q, Layout::from_size_align(30, 8).unwrap(), 5000);
        assert!(!r.is_null());
        assert_eq!(mem.current().unwrap(), before + 5000);
        let s = std::alloc::realloc(r, Layout::from_size_align(5000, 8).unwrap(), 100);
        assert_eq!(mem.current().unwrap(), before + 100);
        std::alloc::dealloc(s, Layout::from_size_align(100, 8).unwrap());
        assert_eq!(mem.current().unwrap(), before);
        // The freed block is reused, and counted again
        let t = std::alloc::alloc(Layout::from_size_align(97, 8).unwrap());
        assert_eq!(mem.current().unwrap(), before + 97);
        std::alloc::dealloc(t, Layout::from_size_align(97, 8).unwrap());
        assert_eq!(mem.current().unwrap(), before);
    }
}
