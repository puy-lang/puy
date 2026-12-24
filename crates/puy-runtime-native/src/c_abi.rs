//! Prebuilt extensions: shared libraries behind the C ABI (`docs/spec/c-abi.md`), made into the
//! [`Extension`]s the compiler and the isolates take.
//!
//! - `load` opens a library, calls its entry point and checks its registration table.
//! - `call` calls its functions and polls their waits.
//! - `refs` keeps the references a library has, and the instances of its classes.
//! - `values` copies the values across the boundary.
//! - `core_table` is the function table `core` a library calls the runtime through.
//!
//! What an extension does wrong is found as far as it can be (the spec says what is checked), but
//! a library is machine code in the process: the pointers it gives are trusted to be what the
//! ABI says they are, and that is what the `unsafe` code here relies on.
//!
//! Not here yet: the function tables besides `core`, and the systems other than Linux with glibc.
//!
//! [`Extension`]s the compiler and the isolates take.
//!
//! - `load` opens a library, calls its entry point and checks its registration table.
//! - `call` calls its functions and polls their waits.
//! - `refs` keeps the references a library has, and the instances of its classes.
//! - `values` copies the values across the boundary.
//! - `core_table` is the function table `core` a library calls the runtime through.
//!
//! What an extension does wrong is found as far as it can be (the spec says what is checked), but
//! a library is machine code in the process: the pointers it gives are trusted to be what the
//! ABI says they are, and that is what the `unsafe` code here relies on.
//!
//! Not here yet: references, classes and callbacks (a library that registers a class or a
//! function that calls back is refused, and an instance or a callable value as an argument is a
//! fatal error), the log, and the systems other than Linux with glibc.
//!
//! [`Extension`]: puy_core::ext::Extension

mod call;
mod core_table;
mod load;
mod refs;
mod values;

pub use load::{
    LoadError, LoadFailure, abi_version, describe_library, load_extensions, table_revision,
};
