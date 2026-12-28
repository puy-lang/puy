//! What the global allocator wrapper counts (`docs/design/host-interface.md` 3.8), compared to the
//! byte (but for the counts that running threads keep to themselves). The usage is that
//! of the whole process, so this file has no test harness (`harness = false`) and measures while no
//! other thread allocates (or on threads of its own): the harness runs a test on a thread of its
//! own even with `--test-threads=1`, and its main thread allocates (144 bytes on 64-bit Linux) when
//! it starts to wait for the result, which can fall between two readings.

use std::alloc::Layout;

use puy_host::MemoryStats;

#[global_allocator]
static ALLOC: puy_runtime_native::CountingAlloc = puy_runtime_native::CountingAlloc;

// A failed assertion panics on the main thread, and the exit code fails the test. The arguments
// (the filter of `cargo test`) are ignored: the measurements take no time.
fn main() {
    // First, while nothing has raised the peak above what it allocates
    #[cfg(not(target_os = "wasi"))]
    {
        threads_are_counted_within_their_batches();
        println!("test threads_are_counted_within_their_batches ... ok");
        ended_threads_are_counted_exactly();
        println!("test ended_threads_are_counted_exactly ... ok");
        the_thread_that_starts_the_program_is_counted();
        println!("test the_thread_that_starts_the_program_is_counted ... ok");
    }
    resizing_counts_only_the_difference();
    println!("test resizing_counts_only_the_difference ... ok");
    small_blocks_count_the_size_asked_for();
    println!("test small_blocks_count_the_size_asked_for ... ok");
    a_short_rise_counts_in_the_peak();
    println!("test a_short_rise_counts_in_the_peak ... ok");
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

// A running thread keeps at most 16 KiB of its count to itself, so the usage another thread reads
// is off by at most that for each of the others, and the peak by one more. Each block of 10,000
// bytes is below that, and 101 of them leave 10,000 bytes on each thread.
#[cfg(not(target_os = "wasi"))]
fn threads_are_counted_within_their_batches() {
    use std::sync::Barrier;

    const THREADS: usize = 4;
    const HELD: usize = THREADS * 101 * 10_000;
    const KEPT: usize = 16 * 1024;
    let mem = puy_runtime_native::ProcessMemory;
    let step = Barrier::new(THREADS + 1);
    let (before, held, after, peak) = std::thread::scope(|s| {
        let mut threads = Vec::with_capacity(THREADS);
        for _ in 0..THREADS {
            threads.push(s.spawn(|| {
                let layout = Layout::from_size_align(10_000, 8).unwrap();
                let mut blocks = [std::ptr::null_mut(); 101];
                step.wait();
                step.wait();
                // SAFETY: each block is freed once with its layout
                unsafe {
                    blocks.fill_with(|| std::alloc::alloc(layout));
                    step.wait();
                    step.wait();
                    blocks.iter().for_each(|&b| std::alloc::dealloc(b, layout));
                }
                step.wait();
                step.wait();
            }));
        }
        step.wait();
        let before = mem.current().unwrap();
        step.wait();
        step.wait();
        let held = mem.current().unwrap();
        step.wait();
        step.wait();
        let after = mem.current().unwrap();
        let peak = mem.peak().unwrap();
        step.wait();
        // The scope alone does not wait for the destructors of the thread-locals, which move the
        // counts
        for t in threads {
            t.join().unwrap();
        }
        (before, held, after, peak)
    });
    // Once the threads have ended: a panic before would leave them waiting
    let held = held - before;
    assert!(held.abs_diff(HELD) <= THREADS * KEPT, "{held}");
    assert!(after.abs_diff(before) <= THREADS * KEPT, "{after} {before}");
    let peak = peak - before;
    assert!(peak.abs_diff(HELD) <= (THREADS + 2) * KEPT, "{peak}");
}

// A thread that ends moves its count to the process: nothing is lost however many threads come and
// go. Each leaves a block smaller than what a thread may keep to itself, freed on this thread.
#[cfg(not(target_os = "wasi"))]
fn ended_threads_are_counted_exactly() {
    let mem = puy_runtime_native::ProcessMemory;
    let layout = Layout::from_size_align(10_000, 8).unwrap();
    // SAFETY: the block is allocated with a layout of a non-zero size
    let leave = || std::thread::spawn(move || unsafe { std::alloc::alloc(layout) } as usize);
    // What the first thread of the process sets up stays allocated
    let first = leave().join().unwrap();
    let before = mem.current().unwrap();
    let blocks: [usize; 100] = std::array::from_fn(|_| leave().join().unwrap());
    assert_eq!(mem.current().unwrap(), before + 1_000_000);
    for block in blocks {
        // SAFETY: the block was allocated with this layout and is freed once
        unsafe { std::alloc::dealloc(block as *mut u8, layout) };
    }
    assert_eq!(mem.current().unwrap(), before);
    // SAFETY: as above
    unsafe { std::alloc::dealloc(first as *mut u8, layout) };
}

// A block freed before the thread moves its count to the process still raises the peak: on one
// thread the peak is exact.
fn a_short_rise_counts_in_the_peak() {
    let mem = puy_runtime_native::ProcessMemory;
    let peak = mem.peak().unwrap();
    // Up to the peak so far, so that the next block passes it
    let fill = Layout::from_size_align(peak - mem.current().unwrap(), 8).unwrap();
    let block = Layout::from_size_align(3000, 8).unwrap();
    // SAFETY: each block is freed once with its layout, which has a non-zero size
    unsafe {
        let filled = std::alloc::alloc(fill);
        assert_eq!(mem.peak().unwrap(), peak);
        std::alloc::dealloc(std::alloc::alloc(block), block);
        assert_eq!(mem.peak().unwrap(), peak + 3000);
        std::alloc::dealloc(filled, fill);
    }
}

// `puy` runs the program on a second thread while the first waits: what the first allocated is in
// the usage the program reads, however little it is.
#[cfg(not(target_os = "wasi"))]
fn the_thread_that_starts_the_program_is_counted() {
    use std::time::{Duration, Instant};

    let mem = puy_runtime_native::ProcessMemory;
    let layout = Layout::from_size_align(10_000, 8).unwrap();
    puy_host::alloc::settle();
    let before = mem.current().unwrap();
    // SAFETY: the block is allocated and freed with a layout of a non-zero size
    let block = unsafe { std::alloc::alloc(layout) };
    let code = puy_runtime_native::launch::run_on_big_stack(move || {
        // The first thread counts its share after it has started this one
        let start = Instant::now();
        while mem.current().unwrap() < before + 10_000 {
            if start.elapsed() > Duration::from_secs(10) {
                return 1;
            }
            std::thread::yield_now();
        }
        0
    });
    // SAFETY: as above
    unsafe { std::alloc::dealloc(block, layout) };
    assert_eq!(code, 0);
}
