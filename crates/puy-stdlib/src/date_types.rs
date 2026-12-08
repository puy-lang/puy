//! The built-in distinct types of dates, shared by the build (`build.rs`, which includes this
//! file) and the compiler (`docs/spec/types.md` 8.4).

/// The names of the built-in distinct types of dates: the first is a distinct type of `Double`,
/// the others distinct types of the first. The compiler adds them to its type table in this
/// order; the build reads a part with the helper of the first for the names of the others.
pub const DATE_TYPE_NAMES: [&str; 3] = ["TDateTime", "TDate", "TTime"];
