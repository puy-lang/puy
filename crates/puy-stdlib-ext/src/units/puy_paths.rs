//! The Rust part of `Puy.Paths`: the unit `Puy.Paths.Native`, which the Pascal unit uses in its
//! `implementation` part (specification: `docs/spec/stdlib/Puy.Paths/README.md`).
//!
//! Of `TFilePath`, only `Resolve` needs it: resolving symbolic links is a question to the file
//! system (`Fs.canonicalize`) that `System.IOUtils` does not ask. The other operations call
//! `System.IOUtils`. `TDirectoryScope.GetEntries` sorts with it.

#[puy_ext::pascal_module(unit = "Puy.Paths.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;

    /// The absolute path of `Path` with every symbolic link, `.` and `..` resolved
    /// (`Fs.canonicalize`; suspendable, run to its end: requirements §7.1). A missing file system
    /// is the `ENotSupportedException` of its absence; a failure of the host (the path does not
    /// exist, …) is an `EInOutError` with its kind and code.
    #[pascal_function(cancel = "complete")]
    pub fn canonical_path(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        crate::system_file_system::native::canonical_path(ctx, path)
    }

    /// The positions of `Names` in the order of their code points, as the listings of
    /// `System.IOUtils` are sorted.
    #[pascal_function]
    pub fn code_point_order(names: Vec<String>) -> Vec<i32> {
        let mut order: Vec<i32> = (0..).take(names.len()).collect();
        order.sort_by_key(|i| names[*i as usize].as_str());
        order
    }
}
