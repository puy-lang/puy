//! Prebuilt extensions: shared libraries behind the C ABI (`docs/spec/c-abi.md`), made into the
//! [`Extension`]s the compiler and the isolates take.
//!
//! - `load` opens a library, calls its entry point and checks its registration table.
//! - `held` gives `load` the libraries an executable or a package holds.
//! - `call` calls its functions and polls their waits.
//! - `refs` keeps the references a library has, and the instances of its classes.
//! - `values` copies the values across the boundary.
//! - `core_table` is the function table `core` a library calls the runtime through, `task_table` the
//!   one for tasks and other threads, `file_table` the one for files.
//!
//! What an extension does wrong is found as far as it can be (the spec says what is checked), but
//! a library is machine code in the process: the pointers it gives are trusted to be what the
//! ABI says they are, and that is what the `unsafe` code here relies on.
//!
//! Not here yet: the function tables besides these.
//!
//! [`Extension`]: puy_core::ext::Extension

mod call;
mod core_table;
mod file_table;
mod held;
mod load;
mod refs;
mod task_table;
mod values;

pub use held::{Library, Stored, load_library};
pub use load::{
    LoadError, LoadFailure, abi_version, describe_library, load_extensions, table_revision,
};
