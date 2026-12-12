//! The extension crate of the test application (docs/spec/build.md 6.1).

/// Greetings from Rust.
#[puy_ext::pascal_module(unit = "Demo.Greet", capabilities(fs))]
pub mod greet {
    /// The greeting for `name`.
    #[pascal_function]
    pub fn greeting(name: &str) -> String {
        format!("Hello, {name}, from Rust")
    }
}

/// The extensions of this crate.
pub fn extensions() -> Vec<&'static puy_ext::Extension> {
    vec![greet::extension()]
}
