//! The extensions of the test runtime as a shared library (`docs/design/c-abi.md` 3.9): the same
//! sources as in `puy-testsuite`, so that the same cases run both ways, and one unit more for what
//! only a shared library has (`docs/spec/c-abi.md` 7, 8.4).

// The sources declare more than the units use of each other
#![allow(dead_code)]

#[path = "../../puy-testsuite/src/ext/basic.rs"]
mod basic;
#[path = "../../puy-testsuite/src/ext/files.rs"]
mod files;
#[path = "../../puy-testsuite/src/ext/nullable.rs"]
mod nullable;
#[path = "../../puy-testsuite/src/ext/offload.rs"]
mod offload;
#[path = "../../puy-testsuite/src/ext/refused.rs"]
mod refused;

#[puy_ext::pascal_module(unit = "TestExt.Shared")]
mod shared {
    use puy_ext::prelude::*;

    /// Panics, which ends the process with F0001.
    #[pascal_function]
    pub fn panic_now(what: &str) {
        panic!("the extension panicked: {what}");
    }

    /// Panics while the task waits.
    #[pascal_function]
    pub async fn panic_later() {
        std::future::ready(()).await;
        panic!("the extension panicked later");
    }

    /// Whether the memory of the library counts as the program's.
    #[pascal_function]
    pub fn hold_bytes(count: i64) -> Buffer {
        Buffer(vec![1; count as usize])
    }

    /// A block of memory of the library.
    #[pascal_class(name = "TBuffer")]
    pub struct Buffer(Vec<u8>);

    #[pascal_methods]
    impl Buffer {
        pub fn size(&self) -> i64 {
            self.0.len() as i64
        }
    }

    /// Whether both arrays are at the same place: not when each was copied.
    #[pascal_function]
    pub fn same_place(a: &[i32], b: &[i32]) -> bool {
        a.as_ptr() == b.as_ptr() && a == b
    }

    #[pascal_function]
    pub fn reverse_cardinals(a: &[u32]) -> Vec<u32> {
        a.iter().rev().copied().collect()
    }

    #[pascal_function]
    pub fn reverse_int64s(a: &[i64]) -> Vec<i64> {
        a.iter().rev().copied().collect()
    }

    #[pascal_function]
    pub fn reverse_doubles(a: &[f64]) -> Vec<f64> {
        a.iter().rev().copied().collect()
    }

    /// The bits of each number in the other type of its size: neither has a kind of its own.
    #[pascal_function]
    pub fn to_words(a: &[i16]) -> Vec<u16> {
        a.iter().map(|&x| x as u16).collect()
    }

    #[pascal_function]
    pub fn to_short_ints(a: Vec<u16>) -> Vec<i8> {
        a.iter().map(|&x| x as i8).collect()
    }

    #[pascal_function]
    pub fn flip_all(a: Vec<bool>) -> Vec<bool> {
        a.iter().map(|x| !x).collect()
    }

    /// The length of what the initializer below allocated before the entry point was called, grown
    /// and freed since.
    #[pascal_function]
    pub fn early_length() -> i32 {
        let mut early = super::EARLY.lock().unwrap();
        early.push_str(" and more");
        let len = early.len() as i32;
        *early = String::new();
        len
    }

    #[pascal_callback(name = "TNotify")]
    pub type Notify = fn(x: i32);

    thread_local! {
        static KEPT: std::cell::RefCell<Option<PasFn<Notify>>> =
            const { std::cell::RefCell::new(None) };
    }

    /// Keeps the callable value in a thread-local value, which is dropped after the isolate ended.
    #[pascal_function]
    pub fn keep_past_the_end(f: PasFn<Notify>) {
        KEPT.with(|k| *k.borrow_mut() = Some(f));
    }
}

#[cfg(feature = "uses-host")]
#[puy_ext::pascal_module(unit = "TestExt.UsesHost")]
mod uses_host {
    use puy_ext::prelude::*;

    #[pascal_function]
    pub fn has_files(ctx: &mut CallCtx<'_>) -> bool {
        ctx.host().fs().is_ok()
    }
}

static EARLY: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Runs when the library is opened, before the entry point is called, as an initializer of a C
/// library a dependency links would.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_init_func"))]
#[cfg_attr(windows, unsafe(link_section = ".CRT$XCU"))]
static INITIALIZER: extern "C" fn() = {
    extern "C" fn allocate() {
        *EARLY.lock().unwrap() = "early".repeat(2);
    }
    allocate
};

/// The extensions of the library.
pub fn extensions() -> Vec<&'static puy_ext::Extension> {
    vec![
        basic::test_ext::extension(),
        files::test_ext_files::extension(),
        files::test_ext_files_unsaid::extension(),
        nullable::test_ext_nullable::extension(),
        offload::test_ext_offload::extension(),
        refused::test_ext_refused::extension(),
        shared::extension(),
    ]
}

puy_ext::export!(extensions());
