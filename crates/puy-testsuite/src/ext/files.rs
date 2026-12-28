//! The unit `TestExt.Files`: the files of the program (`docs/spec/extensions.md` 5.11).
//! Compiled into the test runtime (`puy-testsuite`), and into the shared library of
//! `puy-test-extension`, which the same cases run with (`tests/shared_ext.rs`).

#[puy_ext::pascal_module(unit = "TestExt.Files", files)]
pub mod test_ext_files {
    use std::future::Future;

    use puy_ext::prelude::*;
    use puy_ext::{FileKind, FileTime, SeekFrom};

    /// The contents of a file.
    #[pascal_function]
    pub fn load(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<Vec<u8>, PasError>> + 'static {
        ctx.files().read_all(path)
    }

    /// Makes `data` the contents of a file.
    #[pascal_function]
    pub fn save(
        ctx: &mut CallCtx<'_>,
        path: &str,
        data: &[u8],
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        ctx.files().write_all(path, data)
    }

    /// Every operation on an open file, one after another: what each gave.
    #[pascal_function]
    pub fn tour(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let files = ctx.files();
        let path = path.to_string();
        async move {
            let file = files.open(&path, FileMode::Create).await?;
            file.write("hello, world").await?;
            file.write("").await?;
            let end = file.seek(SeekFrom::Current(0)).await?;
            let world = file.seek(SeekFrom::End(-5)).await?;
            file.write("W").await?;
            file.flush().await?;
            let size = file.size().await?;
            file.set_size(9).await?;
            let start = file.seek(SeekFrom::Start(0)).await?;
            let first = file.read(5).await?;
            let nothing = file.read(0).await?.len();
            let rest = file.read(usize::MAX).await?;
            let past = file.read(5).await?.len();
            file.close().await?;
            // Again, to read only
            let file = files.open(&path, FileMode::Read).await?;
            let refused = file.write("x").await.is_err();
            let before = file.seek(SeekFrom::Current(-1)).await.is_err();
            Ok(format!(
                "{end} {world} {size} {start} {:?} {nothing} {:?} {past} {refused} {before}",
                String::from_utf8_lossy(&first),
                String::from_utf8_lossy(&rest),
            ))
        }
    }

    /// The attributes of a path.
    #[pascal_function]
    pub fn describe(
        ctx: &mut CallCtx<'_>,
        path: &str,
        follow_link: bool,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let info = ctx.files().info(path, follow_link);
        async move {
            let i = info.await?;
            Ok(format!(
                "{:?} {} {} {:?} {:?} {:?}",
                i.kind, i.size, i.read_only, i.created, i.accessed, i.modified
            ))
        }
    }

    /// The entries of a directory by name, a directory with `/` after it.
    #[pascal_function]
    pub fn entries(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let list = ctx.files().list(path);
        async move {
            let mut names: Vec<String> = list
                .await?
                .into_iter()
                .map(|e| match e.kind {
                    FileKind::Directory => e.name + "/",
                    FileKind::File => e.name,
                    kind => format!("{}: {kind:?}", e.name),
                })
                .collect();
            names.sort();
            Ok(names.join(" "))
        }
    }

    /// The operations on paths that change the file system.
    #[pascal_function]
    pub fn arrange(
        ctx: &mut CallCtx<'_>,
        dir: &str,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let files = ctx.files();
        let dir = dir.to_string();
        async move {
            let at = |name: &str| format!("{dir}/{name}");
            files.create_dir(&at("deep/er"), true).await?;
            files.create_dir(&at("deep/er"), true).await?;
            files.create_dir(&at("empty"), false).await?;
            files.write_all(&at("a"), "1").await?;
            files.copy(&at("a"), &at("deep/b")).await?;
            files.rename(&at("a"), &at("c")).await?;
            files.write_all(&at("gone"), "2").await?;
            files.remove_file(&at("gone")).await?;
            files.remove_dir(&at("empty")).await?;
            files.set_time(&at("c"), FileTime::Modified, 42).await?;
            files.set_read_only(&at("c"), true).await?;
            files.canonicalize(&at("deep/../c")).await
        }
    }

    /// How opening a file to read ends: `ok`, the kind of the failure, or `-` for one that is not of
    /// a file system, which is then raised.
    #[pascal_function]
    pub fn open_kind(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let open = ctx.files().open(path, FileMode::Read);
        async move {
            match open.await {
                Ok(_) => Ok("ok".to_string()),
                Err(e) => e.host_kind().map(|k| format!("{k:?}")).ok_or(e),
            }
        }
    }

    /// A file that is open for as long as the instance lives.
    #[pascal_class(name = "TKept")]
    pub struct Kept(OpenFile);

    #[pascal_methods]
    impl Kept {
        pub fn write(&self, data: &[u8]) -> impl Future<Output = Result<(), PasError>> + 'static {
            self.0.write(data)
        }
    }

    /// Opens a new file.
    #[pascal_function]
    pub fn keep(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<Kept, PasError>> + 'static {
        let open = ctx.files().open(path, FileMode::Create);
        async move { open.await.map(Kept) }
    }

    /// Starts to write a file, and gives that up at once.
    #[pascal_function]
    pub fn give_up(ctx: &mut CallCtx<'_>, path: &str) {
        drop(ctx.files().write_all(path, "never"));
    }
}

/// The same without `files` in the attribute.
#[puy_ext::pascal_module(unit = "TestExt.FilesUnsaid")]
pub mod test_ext_files_unsaid {
    use std::future::Future;

    use puy_ext::prelude::*;

    /// The contents of a file.
    #[pascal_function]
    pub fn load_unsaid(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<Vec<u8>, PasError>> + 'static {
        ctx.files().read_all(path)
    }
}
