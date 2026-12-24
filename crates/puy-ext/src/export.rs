//! The macros that make an extension crate a shared library (`docs/spec/extensions.md` 7.8). They
//! are here in both forms, so that the same source builds as either.

/// Makes the crate a shared library behind the C ABI (`docs/spec/c-abi.md`) when it is built with
/// the feature `shared` of `puy-ext`, and nothing otherwise. Written once, at the root of a crate
/// whose `crate-type` has `cdylib`, with the extensions the crate gives a custom runtime:
///
/// ```
/// #[puy_ext::pascal_module(unit = "Demo.Sums")]
/// mod sums {
///     use puy_ext::prelude::*;
///
///     #[pascal_function]
///     pub fn add(a: i32, b: i32) -> i32 {
///         a.wrapping_add(b)
///     }
/// }
///
/// pub fn extensions() -> Vec<&'static puy_ext::Extension> {
///     vec![sums::extension()]
/// }
///
/// puy_ext::export!(extensions());
/// # fn main() {}
/// ```
///
/// ```sh
/// cargo build --release --features puy-ext/shared
/// ```
#[cfg(not(feature = "shared"))]
#[macro_export]
macro_rules! export {
    ($extensions:expr $(,)?) => {
        const _: fn() -> ::std::vec::Vec<&'static $crate::Extension> = || $extensions;
    };
}

/// Makes the crate a shared library behind the C ABI: the entry point, and the allocator, which
/// counts the memory as the program's.
#[cfg(feature = "shared")]
#[macro_export]
macro_rules! export {
    ($extensions:expr $(,)?) => {
        #[global_allocator]
        static __PUY_ALLOCATOR: $crate::shared::Allocator = $crate::shared::Allocator;

        /// The entry point of the C ABI.
        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn puy_extension_v0(
            runtime: *const $crate::shared::PuyRuntime,
        ) -> *const $crate::shared::PuyExtension {
            // SAFETY: called by the runtime, once, as the ABI says
            unsafe { $crate::shared::start(runtime, || $extensions) }
        }
    };
}

/// The function `$function` of the registration table, made of the body `$body` (what the
/// attributes generate): with the function of the C ABI that calls it in a shared library.
#[cfg(not(feature = "shared"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __function {
    ($function:expr, $kind:ident, $name:expr, $body:ident, $calls_back:expr) => {
        $function
    };
}

#[cfg(feature = "shared")]
#[doc(hidden)]
#[macro_export]
macro_rules! __function {
    ($function:expr, $kind:ident, $name:expr, $body:ident, $calls_back:expr) => {{
        unsafe extern "C" fn shared(
            isolate: *mut $crate::shared::PuyIsolate,
            args: *const $crate::shared::PuyValue,
            count: u32,
            result: *mut $crate::shared::PuyResult,
        ) -> $crate::shared::PuyStatus {
            // SAFETY: called by the runtime as the ABI says
            unsafe { $crate::shared::$kind($name, $body, isolate, args, count, result) }
        }
        $crate::Function {
            shared: ::core::option::Option::Some((shared, $calls_back)),
            ..$function
        }
    }};
}
