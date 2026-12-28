//! A cache of blocks of up to 32 KiB per thread, in front of musl's `malloc` (the Linux release
//! binaries).
//!
//! musl's `malloc` (mallocng) takes one lock for the whole process, so isolates that allocate
//! and free on several threads at once wait on each other: an allocation-heavy load ran 2.1
//! times slower than with glibc on 4 threads and 2.6 times on 8 (`docs/notes/benchmark-m5g/
//! M5-373.md`). This layer keeps the blocks a thread frees in lists of its own and gives
//! them back to the next allocations of the same size on that thread, without the lock
//! (`docs/notes/benchmark-m5g/M5-385.md`).
//!
//! - A request of at most [`MAX_CACHED`] bytes and an alignment of at most [`ALIGN`] falls in one
//!   of the classes, 16 bytes apart up to 508 bytes and four to a doubling above, and is served
//!   by a block of the size of its class, taken from `malloc` with that size. Every block of a
//!   class is an ordinary block of `malloc` at least that large, so any thread may reuse it, and
//!   `free` or `realloc` takes it back.
//! - The classes end 4 bytes short of the multiples of 16 (12, 28, 44, ... 508 bytes): mallocng
//!   puts a request of n bytes in a slot of the next multiple of 16 at or above n + 4, so the
//!   size of a class takes the same slot as any request of the class, and rounding a request up
//!   to its class costs no memory. The larger classes are the sizes of mallocng's own slots, for
//!   the same reason. With the small ones alone, threads that made arrays of a few KiB still
//!   waited on each other: 4 took 11 times as long as one
//!   (`docs/notes/benchmark-m7c/M7-162.md`).
//! - A block freed on another thread than the one that allocated it goes to the cache of the
//!   thread that frees it (no owner is recorded).
//! - A thread keeps at most [`LIMIT`] bytes of blocks; a block freed past that goes back to
//!   `malloc` at once. When the thread ends, a destructor of a key of `pthread` gives all its
//!   blocks back, and from then on the thread's blocks go straight to `malloc`. A thread whose
//!   first cached block is freed while the thread is already ending (in the last round of the
//!   destructors of the keys, from the destructor of another thread-local) registers too late
//!   to be called, and loses the blocks it keeps then (at most [`LIMIT`] bytes). Threads free
//!   blocks long before they end, so this is left as it is.
//! - The process-wide usage (§5.12) does not count the cached blocks: the wrapper counts the
//!   sizes asked for, as without the cache (`puy_host::alloc::count_alloc`).
//!
//! The wrapper that calls these functions is out of line and hides its arguments from the
//! callers, so the code of this layer does not change the machine code of the places that
//! allocate (the VM's loop, `run_loop`, whose speed depends on where its code falls against the
//! 64-byte lines; `docs/notes/benchmark-m5g/M5-392.md`).
//!
//! The cache lives in a thread-local with a constant initializer and no destructor, which
//! registers nothing and stays readable until the thread is gone, so the allocator may use it at
//! any time, even from the destructors of other thread-locals. Nothing here allocates.

use std::alloc::Layout;
use std::cell::UnsafeCell;
use std::sync::OnceLock;

/// The step between the sizes of the classes, and the alignment of the blocks of `malloc`.
pub(crate) const ALIGN: usize = 16;
/// The bytes mallocng keeps in front of a block in its slot.
const HEADER: usize = 4;
/// The classes 16 bytes apart.
const FINE: usize = 32;
/// The slots of mallocng above them, in units of [`ALIGN`]: four to a doubling.
const COARSE: [u16; 24] = [
    36, 42, 50, 63, 72, 84, 102, 127, 146, 170, 204, 255, 292, 340, 409, 511, 584, 682, 818, 1023,
    1169, 1364, 1637, 2047,
];
const CLASSES: usize = FINE + COARSE.len();
/// The size of the largest request the cache serves (the size of the last class).
pub(crate) const MAX_CACHED: usize = class_size(CLASSES - 1);
/// The most bytes of free blocks a thread keeps.
pub(crate) const LIMIT: usize = 1 << 20;

/// The class of a request of `size` bytes aligned to `align`, if the cache serves it.
pub(crate) fn class_of(size: usize, align: usize) -> Option<usize> {
    if size == 0 || size > MAX_CACHED || align > ALIGN {
        return None;
    }
    let units = (size + HEADER).div_ceil(ALIGN);
    if units <= FINE {
        return Some(units - 1);
    }
    Some(FINE + COARSE.partition_point(|&slot| usize::from(slot) < units))
}

/// The size of the blocks of `class`.
const fn class_size(class: usize) -> usize {
    let units = if class < FINE {
        class + 1
    } else {
        COARSE[class - FINE] as usize
    };
    units * ALIGN - HEADER
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// The thread has cached nothing yet, and its destructor is not registered.
    New,
    /// The destructor is registered: the thread may keep blocks.
    Live,
    /// The thread is ending (or its destructor could not be registered): blocks go straight to
    /// `malloc`.
    Closed,
}

struct Cache {
    /// The first free block of each class. A free block holds the address of the next one in
    /// its first word.
    heads: [*mut u8; CLASSES],
    /// The bytes of the blocks in the lists.
    held: usize,
    state: State,
}

thread_local! {
    static CACHE: UnsafeCell<Cache> = const {
        UnsafeCell::new(Cache {
            heads: [std::ptr::null_mut(); CLASSES],
            held: 0,
            state: State::New,
        })
    };
}

/// Runs `f` on the cache of the current thread. `f` must not allocate (it would come back here
/// while the cache is borrowed).
fn with<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    // SAFETY: the cache is the current thread's, and nothing in `f` re-enters the allocator, so
    // this is the only reference to it
    CACHE.with(|c| f(unsafe { &mut *c.get() }))
}

/// The key of `pthread` whose destructor empties the cache of an ending thread. `None` if it
/// could not be created (the threads then keep no blocks).
fn key() -> Option<libc::pthread_key_t> {
    static KEY: OnceLock<Option<libc::pthread_key_t>> = OnceLock::new();
    *KEY.get_or_init(|| {
        let mut key: libc::pthread_key_t = 0;
        // SAFETY: `key` is a valid place for the new key; `close` has the destructor's signature
        let r = unsafe { libc::pthread_key_create(&mut key, Some(close)) };
        (r == 0).then_some(key)
    })
}

/// Registers the destructor for the current thread: the key gets a value other than null, so
/// `pthread` calls [`close`] when the thread ends. Neither musl nor glibc allocates for it.
fn register() -> State {
    let Some(key) = key() else {
        return State::Closed;
    };
    // SAFETY: the key is valid; the value is only a mark, never read as a pointer
    let r = unsafe { libc::pthread_setspecific(key, std::ptr::dangling::<libc::c_void>()) };
    if r == 0 { State::Live } else { State::Closed }
}

/// The destructor of the key: gives the blocks of the ending thread back to `malloc` and closes
/// its cache, so that blocks freed later in the thread's end go straight to `malloc`.
extern "C" fn close(_: *mut libc::c_void) {
    with(|c| {
        c.state = State::Closed;
        for head in &mut c.heads {
            while !head.is_null() {
                let p = *head;
                // SAFETY: a block in a list is free and holds the next one in its first word
                *head = unsafe { p.cast::<*mut u8>().read() };
                #[cfg(test)]
                tests::record_closed(p);
                // SAFETY: the block was taken from `malloc`
                unsafe { libc::free(p.cast()) };
            }
        }
        c.held = 0;
    });
}

/// Takes a block of `class` from the cache of the current thread, or null if it has none.
fn take(class: usize) -> *mut u8 {
    with(|c| {
        let p = c.heads[class];
        if !p.is_null() {
            // SAFETY: a block in a list is free and holds the next one in its first word
            c.heads[class] = unsafe { p.cast::<*mut u8>().read() };
            c.held -= class_size(class);
        }
        p
    })
}

/// Puts a free block of `class` into the cache of the current thread, unless the thread holds
/// [`LIMIT`] bytes already or is ending. Whether the block was kept.
fn put(ptr: *mut u8, class: usize) -> bool {
    let size = class_size(class);
    with(|c| {
        if c.state == State::New {
            c.state = register();
        }
        if c.state != State::Live || c.held + size > LIMIT {
            return false;
        }
        // SAFETY: the block is free, at least 12 bytes and aligned to `ALIGN`
        unsafe { ptr.cast::<*mut u8>().write(c.heads[class]) };
        c.heads[class] = ptr;
        c.held += size;
        true
    })
}

/// Allocates a block for a request of `class`: a cached one if there is one, or a new one from
/// `malloc`. Null if `malloc` refuses.
///
/// # Safety
/// `class` comes from [`class_of`].
#[inline(never)]
pub(crate) unsafe fn alloc(class: usize) -> *mut u8 {
    let p = take(class);
    if !p.is_null() {
        return p;
    }
    // SAFETY: any size may be asked for; musl's blocks are aligned to `ALIGN`
    unsafe { libc::malloc(class_size(class)).cast() }
}

/// Frees a block of `class`: into the cache of the current thread while it holds less than
/// [`LIMIT`] bytes, or back to `malloc`.
///
/// # Safety
/// `ptr` was allocated by [`alloc`] or [`realloc`] for a request of `class`, and is not used
/// afterwards.
#[inline(never)]
pub(crate) unsafe fn dealloc(ptr: *mut u8, class: usize) {
    if !put(ptr, class) {
        // SAFETY: the block was taken from `malloc`
        unsafe { libc::free(ptr.cast()) }
    }
}

/// Resizes a block of a request of `layout` to `new_size` bytes, where the cache serves the old or
/// the new request (with the same alignment). A block that stays in its class is kept as it is;
/// one that changes classes is copied to a block of the new class, and cached. If the cache serves
/// only one of the requests, `malloc` resizes the block, to the size of the new class if there is
/// one, so that the block can be cached later. Null if `malloc` refuses (the old block is then left
/// as it was).
///
/// # Safety
/// `ptr` was allocated by this layer or by the system allocator (which takes the blocks the
/// cache does not serve, aligned to at most [`ALIGN`], from `malloc`) for `layout`, and
/// `new_size` is not zero.
#[inline(never)]
pub(crate) unsafe fn realloc(ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    let old = class_of(layout.size(), layout.align());
    let new = class_of(new_size, layout.align());
    if old.is_some() && old == new {
        return ptr;
    }
    if let (Some(old), Some(new)) = (old, new) {
        // Between two classes `malloc` would copy too, but under its lock
        // SAFETY: the classes come from `class_of`; both blocks hold the bytes copied, and the old
        // one is not used afterwards
        unsafe {
            let p = alloc(new);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(ptr, p, layout.size().min(new_size));
                dealloc(ptr, old);
            }
            return p;
        }
    }
    let size = new.map_or(new_size, class_size);
    // SAFETY: the block was taken from `malloc`, and `size` is not zero
    unsafe { libc::realloc(ptr.cast(), size).cast() }
}

/// The bytes the current thread keeps.
#[cfg(test)]
fn held() -> usize {
    with(|c| c.held)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The addresses of the blocks given back by [`close`], for the test of the end of a thread.
    /// Each block is recorded with the mark of the thread that gave it back: the tests run in
    /// parallel, and another thread may take the same address again and give it back in its own
    /// end. The mark is a thread-local with a constant initializer, which stays readable in the
    /// destructors of the keys (`std::thread::current` is gone by then on musl).
    static CLOSED: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

    thread_local! {
        static MARK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    pub(super) fn record_closed(p: *mut u8) {
        CLOSED.lock().unwrap().push((MARK.get(), p as usize));
    }

    /// Runs `f` on a new thread, whose cache starts empty.
    fn on_thread<R: Send>(f: impl FnOnce() -> R + Send) -> R {
        std::thread::scope(|s| s.spawn(f).join().expect("the thread runs to the end"))
    }

    // The classes are 16 bytes apart and end 4 bytes short of the multiples of 16, up to 508
    // bytes, and four to a doubling above, up to 32 KiB; empty, larger or more aligned requests are
    // not cached.
    #[test]
    fn classes_cover_small_requests() {
        for (size, align, class) in [
            (1, 1, Some(0)),
            (12, 8, Some(0)),
            (13, 8, Some(1)),
            (28, 8, Some(1)),
            (44, 16, Some(2)),
            (45, 16, Some(3)),
            (493, 1, Some(31)),
            (508, 16, Some(31)),
            (509, 8, Some(32)),
            (572, 8, Some(32)),
            (573, 8, Some(33)),
            (4096, 16, Some(44)),
            (32748, 8, Some(55)),
            (32749, 8, None),
            (0, 1, None),
            (64, 32, None),
        ] {
            assert_eq!(class_of(size, align), class, "{size} {align}");
        }
        assert_eq!(
            [0, 2, 31, 32, 44, 55].map(class_size),
            [12, 44, 508, 572, 4668, 32748]
        );
    }

    // A freed block is given to the next allocation of its class on the same thread, and the
    // bytes the thread keeps go up and down with it.
    #[test]
    fn freed_block_is_reused() {
        on_thread(|| unsafe {
            let p = alloc(2);
            assert!(!p.is_null());
            dealloc(p, 2);
            assert_eq!(held(), 44);
            assert_eq!(alloc(2), p);
            assert_eq!(held(), 0);
            dealloc(p, 2);
        });
    }

    // A thread keeps at most LIMIT bytes: the block freed past it goes back to malloc.
    #[test]
    fn keeps_at_most_the_limit() {
        on_thread(|| unsafe {
            let n = LIMIT / 508;
            let blocks: Vec<*mut u8> = (0..=n).map(|_| alloc(31)).collect();
            for (i, &p) in blocks.iter().enumerate() {
                dealloc(p, 31);
                assert_eq!(held(), (i + 1).min(n) * 508, "{i}");
            }
        });
    }

    // A block allocated on one thread and freed on another goes to the cache of the thread that
    // freed it, and that thread reuses it.
    #[test]
    fn block_freed_on_another_thread_is_reused_there() {
        // SAFETY: the block is freed once, by the other thread, with its class
        let p = unsafe { alloc(5) } as usize;
        on_thread(|| unsafe {
            dealloc(p as *mut u8, 5);
            assert_eq!(held(), 92);
            assert_eq!(alloc(5) as usize, p);
            dealloc(p as *mut u8, 5);
        });
    }

    // When a thread ends, the destructor gives all its blocks back to malloc, and blocks freed
    // after that are not kept.
    #[test]
    fn ending_thread_gives_its_blocks_back() {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        let mark = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let freed = on_thread(|| unsafe {
            MARK.set(mark);
            let blocks: Vec<usize> = (0..10).map(|i| alloc(i % 4) as usize).collect();
            for (i, &p) in blocks.iter().enumerate() {
                dealloc(p as *mut u8, i % 4);
            }
            blocks
        });
        let closed = CLOSED.lock().unwrap();
        for &p in &freed {
            assert!(closed.contains(&(mark, p)), "{p:#x}");
        }
        drop(closed);
        on_thread(|| unsafe {
            dealloc(alloc(0), 0);
            close(std::ptr::null_mut());
            dealloc(alloc(0), 0);
            assert_eq!(held(), 0);
        });
    }

    // Resizing keeps a block that stays in its class, and keeps the contents when the block moves
    // to another class (the old block is then cached) or to and from a size the cache does not
    // serve.
    #[test]
    fn resizing_keeps_the_contents() {
        on_thread(|| unsafe {
            let mut size = 20;
            let mut p = alloc(class_of(size, 8).unwrap());
            for i in 0..20 {
                p.add(i).write(i as u8);
            }
            for (new, same, kept) in [
                (28, true, 0),
                (4000, false, 28),
                (100, false, 28 + 4076),
                (40000, false, 28 + 4076),
                (3990, false, 28 + 4076),
            ] {
                let q = realloc(p, Layout::from_size_align(size, 8).unwrap(), new);
                assert!(!q.is_null());
                assert!(!same || q == p, "{new}");
                assert_eq!(held(), kept, "{new}");
                for i in 0..20 {
                    assert_eq!(q.add(i).read(), i as u8, "{new} {i}");
                }
                (p, size) = (q, new);
            }
            dealloc(p, class_of(size, 8).unwrap());
            assert_eq!(held(), 28 + 4076 + 4076);
        });
    }
}
