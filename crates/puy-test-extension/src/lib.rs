//! The extensions of the test runtime as a shared library (`docs/design/c-abi.md` 3.9): the same
//! sources as in `puy-testsuite`, so that the same cases run both ways, and one unit more for what
//! only a shared library has (`docs/spec/c-abi.md` 7, 8.4).

// The sources declare more than the units use of each other
#![allow(dead_code)]

#[path = "../../puy-testsuite/src/ext/basic.rs"]
mod basic;
#[path = "../../puy-testsuite/src/ext/nullable.rs"]
mod nullable;
#[path = "../../puy-testsuite/src/ext/offload.rs"]
mod offload;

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

static EARLY: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Runs when the library is opened, before the entry point is called, as an initializer of a C
/// library a dependency links would.
#[cfg(target_os = "linux")]
#[used]
#[unsafe(link_section = ".init_array")]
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
        nullable::test_ext_nullable::extension(),
        offload::test_ext_offload::extension(),
        shared::extension(),
    ]
}

puy_ext::export!(extensions());
