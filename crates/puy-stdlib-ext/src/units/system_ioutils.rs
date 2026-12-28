//! The Rust part of `System.IOUtils`: the unit `System.IOUtils.Native`, which the Pascal unit
//! uses in its `implementation` part (`docs/design/stdlib.md` 3.1; specification:
//! `docs/spec/stdlib/System.IOUtils/README.md`).
//!
//! Each function is one call of the host's file system (`Fs`; suspendable, run to its end:
//! `cancel = "complete"`, requirements §7.1) or of its OS information (`Os`). A missing file
//! system is the `ENotSupportedException` of its absence; any other failure of the host is an
//! `EInOutError` with its kind and code, whose message names the operation and the path. The
//! Pascal unit checks the arguments first and turns the failures it names after Delphi's
//! exceptions (`EFileNotFoundException`, …) from these.

#[puy_ext::pascal_module(unit = "System.IOUtils.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;
    use puy_ext::{DirReader, DirScope, FileLock, FileTimes, FileType, HostError, HostFuture, Metadata, OpenOptions, ScopeLinks, TreeDeletion};

    use crate::system_classes::native::{failed as file_failed, options_of, options_with_permissions};

    /// The exception of the host's failure `e` in `what`, the operation with its paths
    /// (`list directory 'd'`, `copy file 'a' to 'b'`).
    fn failed(e: &HostError, what: &str) -> PasError {
        PasError::host(e, format!("cannot {what}: {}", e.fixed_text()))
    }

    /// The operation `op` on `path` as `failed` names it.
    fn on(op: &str, path: &str) -> String {
        format!("{op} '{path}'")
    }

    /// The operation `op` from `source` to `dest` as `failed` names it: a failure may be on
    /// either side, so both paths are named.
    fn between(op: &str, source: &str, dest: &str) -> String {
        format!("{op} '{source}' to '{dest}'")
    }

    /// Waits for `call` (or raises the exception of a missing file system) and turns a failure
    /// of the host into the exception of `what`.
    async fn run<T: 'static>(
        call: Result<HostFuture<T>, HostError>,
        what: String,
    ) -> Result<T, PasError> {
        call.map_err(PasError::from)?.await.map_err(|e| failed(&e, &what))
    }

    /// The number of a kind of file, as `FileKind` of the Pascal unit: 1 a file, 2 a directory,
    /// 3 a symbolic link, 4 anything else.
    fn kind(t: FileType) -> i32 {
        match t {
            FileType::File => 1,
            FileType::Dir => 2,
            FileType::Symlink => 3,
            FileType::Other => 4,
        }
    }

    /// One entry of a listing.
    #[pascal_record(name = "TNativeDirEntry")]
    pub struct Entry {
        pub name: String,
        pub kind: i32,
    }

    /// The entries of the directory `Path` (`Fs.read_dir`), sorted by name in the order of the
    /// code points (the same on every target; `.` and `..` are never listed).
    #[pascal_function(cancel = "complete")]
    pub fn list_dir(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<Vec<Entry>, PasError>> + 'static {
        let path = path.to_string();
        let call = ctx.host().fs().map(|fs| fs.read_dir(&path));
        async move {
            entries(call, on("list directory", &path)).await
        }
    }

    /// The entries that the reader of `call` gives, sorted as [`list_dir`] says.
    async fn entries(
        call: Result<HostFuture<Box<dyn DirReader>>, HostError>,
        what: String,
    ) -> Result<Vec<Entry>, PasError> {
        let mut reader = run(call, what.clone()).await?;
        let mut entries = Vec::new();
        loop {
            let batch = reader
                .next_batch(256)
                .await
                .map_err(|e| failed(&e, &what))?;
            if batch.is_empty() {
                break;
            }
            entries.extend(batch.into_iter().map(|e| Entry {
                name: e.name,
                kind: kind(e.file_type),
            }));
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// The attributes of a path. A time the file system does not keep is `Has… = False`.
    #[pascal_record(name = "TNativeFileInfo")]
    pub struct Info {
        pub kind: i32,
        pub size: i64,
        pub read_only: bool,
        pub has_modified: bool,
        pub modified: i64,
        pub has_accessed: bool,
        pub accessed: i64,
        pub has_created: bool,
        pub created: i64,
        /// The permission bits, the low 12 bits of `st_mode`.
        pub has_permissions: bool,
        pub permissions: i32,
        pub has_status_changed: bool,
        pub status_changed: i64,
        pub has_identity: bool,
        pub device: u64,
        pub inode: u64,
        pub link_count: u64,
        pub has_owner: bool,
        pub user_id: u32,
        pub group_id: u32,
    }

    /// The attributes of `Path` (`Fs.metadata`); with `FollowLink`, of what a symbolic link
    /// points to.
    #[pascal_function(cancel = "complete")]
    pub fn file_info(
        ctx: &mut CallCtx<'_>,
        path: &str,
        follow_link: bool,
    ) -> impl Future<Output = Result<Info, PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.metadata(path, follow_link));
        let what = on("read the attributes of", path);
        async move {
            run(call, what).await.map(|m| info(&m))
        }
    }

    fn info(m: &Metadata) -> Info {
        Info {
            kind: kind(m.file_type),
            size: i64::try_from(m.len).unwrap_or(i64::MAX),
            read_only: m.readonly,
            has_modified: m.modified.is_some(),
            modified: m.modified.unwrap_or(0),
            has_accessed: m.accessed.is_some(),
            accessed: m.accessed.unwrap_or(0),
            has_created: m.created.is_some(),
            created: m.created.unwrap_or(0),
            has_permissions: m.permissions.is_some(),
            permissions: m.permissions.map_or(0, |p| (p & 0o7777) as i32),
            has_status_changed: m.status_changed.is_some(),
            status_changed: m.status_changed.unwrap_or(0),
            has_identity: m.identity.is_some(),
            device: m.identity.map_or(0, |i| i.device),
            inode: m.identity.map_or(0, |i| i.inode),
            link_count: m.identity.map_or(0, |i| i.links),
            has_owner: m.owner.is_some(),
            user_id: m.owner.map_or(0, |o| o.user),
            group_id: m.owner.map_or(0, |o| o.group),
        }
    }

    /// Sets one time of `Path` (`Fs.set_times`): `Which` 0 the creation, 1 the last access, 2 the
    /// last write; `Nanos` since the UNIX epoch.
    #[pascal_function(cancel = "complete")]
    pub fn set_time(
        ctx: &mut CallCtx<'_>,
        path: &str,
        which: i32,
        nanos: i64,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.set_times(path, one_time(which, nanos)));
        run(call, on("set the time of", path))
    }

    fn one_time(which: i32, nanos: i64) -> FileTimes {
        let mut times = FileTimes::default();
        match which {
            0 => times.created = Some(nanos),
            1 => times.accessed = Some(nanos),
            _ => times.modified = Some(nanos),
        }
        times
    }

    /// Sets or clears the read-only attribute of `Path` (`Fs.set_readonly`).
    #[pascal_function(cancel = "complete")]
    pub fn set_read_only(
        ctx: &mut CallCtx<'_>,
        path: &str,
        read_only: bool,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.set_readonly(path, read_only));
        run(call, on("set the attributes of", path))
    }

    /// Sets the permission bits of `Path` (`Fs.set_permissions`).
    #[pascal_function(cancel = "complete")]
    pub fn set_permissions(
        ctx: &mut CallCtx<'_>,
        path: &str,
        permissions: i32,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let bits = (permissions & 0o7777) as u32;
        let call = ctx.host().fs().map(|fs| fs.set_permissions(path, bits));
        run(call, on("set the permissions of", path))
    }

    /// Sets the owner of `Path` (`Fs.set_owner`). An id that is not a `u32` (-1) leaves the user
    /// or the group as it is; the Pascal unit checks the range.
    #[pascal_function(cancel = "complete")]
    pub fn set_owner(
        ctx: &mut CallCtx<'_>,
        path: &str,
        user_id: i64,
        group_id: i64,
        follow_link: bool,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let (user, group) = (u32::try_from(user_id).ok(), u32::try_from(group_id).ok());
        let call = ctx
            .host()
            .fs()
            .map(|fs| fs.set_owner(path, user, group, follow_link));
        run(call, on("set the owner of", path))
    }

    /// Creates the symbolic link `Path` to `Target` (`Fs.create_symlink`).
    #[pascal_function(cancel = "complete")]
    pub fn create_sym_link(
        ctx: &mut CallCtx<'_>,
        path: &str,
        target: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.create_symlink(path, target));
        run(call, on("create link", path))
    }

    /// Creates `Path` as another name of the file `Target` (`Fs.create_hard_link`).
    #[pascal_function(cancel = "complete")]
    pub fn create_hard_link(
        ctx: &mut CallCtx<'_>,
        path: &str,
        target: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.create_hard_link(path, target));
        run(call, between("create hard link", path, target))
    }

    /// The target of the symbolic link `Path`, as stored in it (`Fs.read_link`).
    #[pascal_function(cancel = "complete")]
    pub fn read_link(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.read_link(path));
        run(call, on("read link", path))
    }

    /// Copies the contents of the file `Source` to `Dest`, replacing it (`Fs.copy`).
    #[pascal_function(cancel = "complete")]
    pub fn copy_file(
        ctx: &mut CallCtx<'_>,
        source: &str,
        dest: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.copy(source, dest));
        let what = between("copy file", source, dest);
        async move {
            run(call, what).await?;
            Ok(())
        }
    }

    /// Renames or moves a file or a directory (`Fs.rename`).
    #[pascal_function(cancel = "complete")]
    pub fn move_path(
        ctx: &mut CallCtx<'_>,
        source: &str,
        dest: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.rename(source, dest));
        run(call, between("move", source, dest))
    }

    /// Removes a file or a symbolic link itself (`Fs.remove_file`).
    #[pascal_function(cancel = "complete")]
    pub fn erase_file(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.remove_file(path));
        run(call, on("delete file", path))
    }

    /// Removes an empty directory (`Fs.remove_dir`).
    #[pascal_function(cancel = "complete")]
    pub fn delete_dir(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.remove_dir(path));
        run(call, on("delete directory", path))
    }

    /// Creates a directory and its missing parents; an existing directory is not an error
    /// (`Fs.create_dir`).
    #[pascal_function(cancel = "complete")]
    pub fn make_dir(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        make_dir_with_parents(ctx, path, true)
    }

    pub(crate) fn make_dir_with_parents(
        ctx: &mut CallCtx<'_>,
        path: &str,
        recursive: bool,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.create_dir(path, recursive));
        run(call, on("create directory", path))
    }

    /// Creates the directory `Path`, where nothing may be yet, with exactly the permission bits
    /// `Permissions` (`Fs.create_dir_with_permissions`).
    #[pascal_function(cancel = "complete")]
    pub fn make_dir_with_permissions(
        ctx: &mut CallCtx<'_>,
        path: &str,
        permissions: i32,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let bits = (permissions & 0o7777) as u32;
        let call = ctx.host().fs().map(|fs| fs.create_dir_with_permissions(path, bits));
        run(call, on("create directory", path))
    }

    /// The directory for temporary files (`Os.temp_dir`); `''` without the OS information or
    /// where there is none (requirements §5.8).
    #[pascal_function]
    pub fn temp_dir(ctx: &mut CallCtx<'_>) -> Result<String, PasError> {
        match ctx.host().os.as_deref_mut() {
            Some(os) => os.temp_dir().map_err(|e| {
                PasError::host(&e, format!("cannot get the temporary directory: {}", e.fixed_text()))
            }),
            None => Ok(String::new()),
        }
    }

    /// The home directory of the user (`Os.home_dir`); `''` without the OS information or where
    /// there is none.
    #[pascal_function]
    pub fn home_dir(ctx: &mut CallCtx<'_>) -> Result<String, PasError> {
        match ctx.host().os.as_deref_mut() {
            Some(os) => os.home_dir().map_err(|e| {
                PasError::host(&e, format!("cannot get the home directory: {}", e.fixed_text()))
            }),
            None => Ok(String::new()),
        }
    }
    #[pascal_class(name = "TFileHandle", unit = "System.Classes.Native")]
    pub type FileHandle = crate::system_classes::native::FileHandle;

    /// A directory of the host held open (`Fs.open_scope`), or closed. Its operations are those
    /// above and of `System.Classes.Native` with names in the directory
    /// (`docs/spec/stdlib/System.SysUtils/DirectoryScope.md`).
    #[pascal_class(name = "TScopeHandle")]
    pub struct ScopeHandle {
        scope: Option<Box<dyn DirScope>>,
        race_free: bool,
    }

    impl ScopeHandle {
        fn opened(scope: Box<dyn DirScope>) -> ScopeHandle {
            ScopeHandle {
                race_free: scope.is_race_free(),
                scope: Some(scope),
            }
        }

        /// The directory held open, for the units that hand it to the OS (`DirScope::os_target`).
        pub fn scope(&mut self) -> Result<&mut Box<dyn DirScope>, PasError> {
            self.scope
                .as_mut()
                .ok_or_else(|| PasError::invalid_operation("the directory is closed"))
        }
    }

    /// A tree being deleted (`DirScope::delete_tree`).
    #[pascal_class(name = "TTreeHandle")]
    pub struct TreeHandle {
        deletion: Box<dyn TreeDeletion>,
        what: String,
    }

    #[pascal_methods]
    impl TreeHandle {
        /// Goes on for some entries, few enough to be canceled soon; whether that was the end.
        #[pascal_function(cancel = "complete")]
        pub fn step(&mut self) -> impl Future<Output = Result<bool, PasError>> + 'static {
            let call = self.deletion.step(256);
            let what = self.what.clone();
            async move {
                call.await.map_err(|e| {
                    // With the name of the entry that stays
                    let text = if e.names_step() { &e.message } else { e.fixed_text() };
                    PasError::host(&e, format!("cannot {what}: {text}"))
                })
            }
        }
    }

    /// [`run`] for an operation of a scope.
    async fn run_in<T: 'static>(
        call: Result<HostFuture<T>, PasError>,
        what: String,
    ) -> Result<T, PasError> {
        run(Ok(call?), what).await
    }

    /// Holds the directory `Path` open; `Links` is the ordinal of `TScopeLinks`.
    #[pascal_function(cancel = "complete")]
    pub fn open_scope(
        ctx: &mut CallCtx<'_>,
        path: &str,
        links: i32,
    ) -> impl Future<Output = Result<ScopeHandle, PasError>> + 'static {
        let links = match links {
            0 => ScopeLinks::InsideOnly,
            1 => ScopeLinks::NoLinks,
            _ => ScopeLinks::FollowOutside,
        };
        let call = ctx.host().fs().map(|fs| fs.open_scope(path, links));
        let what = on("open directory", path);
        async move { run(call, what).await.map(ScopeHandle::opened) }
    }

    /// The lock of a file of the host (`Fs.try_lock`), or one that was released.
    #[pascal_class(name = "TLockHandle")]
    pub struct LockHandle {
        lock: Option<Box<dyn FileLock>>,
    }

    #[pascal_methods]
    impl LockHandle {
        /// Lets go of the lock; nothing the second time.
        #[pascal_function]
        pub fn release(&mut self) {
            self.lock = None;
        }
    }

    /// Takes the lock of the file `Path`, creating the file if it does not exist, or gives `nil`
    /// while someone else has it.
    #[pascal_function(cancel = "complete")]
    pub fn try_lock(
        ctx: &mut CallCtx<'_>,
        path: &str,
        shared: bool,
    ) -> impl Future<Output = Result<Option<LockHandle>, PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.try_lock(path, shared));
        let what = on("lock file", path);
        async move {
            let taken = run(call, what).await?;
            Ok(taken.map(|lock| LockHandle { lock: Some(lock) }))
        }
    }

    /// Whether a path of the host's file system may go through a symbolic link (`Fs.has_links`).
    #[pascal_function]
    pub fn has_links(ctx: &mut CallCtx<'_>) -> bool {
        ctx.host().fs().ok().is_none_or(|fs| fs.has_links())
    }

    #[pascal_methods]
    impl ScopeHandle {
        /// Whether no program can lead an operation out of the directory.
        pub fn race_free(&self) -> bool {
            self.race_free
        }

        /// Closes the directory; nothing if it is closed.
        pub fn close(&mut self) {
            self.scope = None;
        }

        #[pascal_function(cancel = "complete")]
        pub fn open_scope(
            &mut self,
            name: &str,
        ) -> impl Future<Output = Result<ScopeHandle, PasError>> + 'static {
            let call = self.scope().map(|s| s.open_scope(name));
            let what = on("open directory", name);
            async move { run_in(call, what).await.map(ScopeHandle::opened) }
        }

        /// `Mode` as `OpenFile` of `System.Classes.Native`.
        #[pascal_function(cancel = "complete")]
        pub fn open_file(
            &mut self,
            ctx: &mut CallCtx<'_>,
            name: &str,
            mode: i32,
        ) -> impl Future<Output = Result<FileHandle, PasError>> + 'static {
            let (options, what) = options_of(mode);
            self.open(ctx, name, options, what)
        }

        #[pascal_function(cancel = "complete")]
        pub fn create_file_with_permissions(
            &mut self,
            ctx: &mut CallCtx<'_>,
            name: &str,
            permissions: i32,
        ) -> impl Future<Output = Result<FileHandle, PasError>> + 'static {
            self.open(ctx, name, options_with_permissions(permissions), "create")
        }

        #[pascal_function(cancel = "complete")]
        pub fn info(
            &mut self,
            name: &str,
            follow_link: bool,
        ) -> impl Future<Output = Result<Info, PasError>> + 'static {
            let call = self.scope().map(|s| s.metadata(name, follow_link));
            let what = on("read the attributes of", name);
            async move { run_in(call, what).await.map(|m| info(&m)) }
        }

        #[pascal_function(cancel = "complete")]
        pub fn list_dir(
            &mut self,
            name: &str,
        ) -> impl Future<Output = Result<Vec<Entry>, PasError>> + 'static {
            let call = self.scope().map(|s| s.read_dir(name));
            let what = on("list directory", name);
            async move { entries(Ok(call?), what).await }
        }

        #[pascal_function(cancel = "complete")]
        pub fn make_dir(
            &mut self,
            name: &str,
            recursive: bool,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            run_in(
                self.scope().map(|s| s.create_dir(name, recursive)),
                on("create directory", name),
            )
        }

        #[pascal_function(cancel = "complete")]
        pub fn make_dir_with_permissions(
            &mut self,
            name: &str,
            permissions: i32,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            let bits = (permissions & 0o7777) as u32;
            run_in(
                self.scope().map(|s| s.create_dir_with_permissions(name, bits)),
                on("create directory", name),
            )
        }

        #[pascal_function(cancel = "complete")]
        pub fn erase_file(
            &mut self,
            name: &str,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            run_in(self.scope().map(|s| s.remove_file(name)), on("delete file", name))
        }

        #[pascal_function(cancel = "complete")]
        pub fn delete_dir(
            &mut self,
            name: &str,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            run_in(self.scope().map(|s| s.remove_dir(name)), on("delete directory", name))
        }

        /// Starts to delete `Name` with everything in it, which the steps then do.
        #[pascal_function(cancel = "complete")]
        pub fn delete_tree(
            &mut self,
            name: &str,
            cross_mounts: bool,
        ) -> impl Future<Output = Result<TreeHandle, PasError>> + 'static {
            let call = self.scope().map(|s| s.delete_tree(name, cross_mounts));
            let what = on("delete tree", name);
            async move {
                run_in(call, what.clone())
                    .await
                    .map(|deletion| TreeHandle { deletion, what })
            }
        }

        #[pascal_function(cancel = "complete")]
        pub fn move_path(
            &mut self,
            source: &str,
            dest: &str,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            run_in(self.scope().map(|s| s.rename(source, dest)), between("move", source, dest))
        }

        /// `Which` as `SetTime` above.
        #[pascal_function(cancel = "complete")]
        pub fn set_time(
            &mut self,
            name: &str,
            which: i32,
            nanos: i64,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            run_in(
                self.scope().map(|s| s.set_times(name, one_time(which, nanos))),
                on("set the time of", name),
            )
        }

        #[pascal_function(cancel = "complete")]
        pub fn set_permissions(
            &mut self,
            name: &str,
            permissions: i32,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            let bits = (permissions & 0o7777) as u32;
            run_in(
                self.scope().map(|s| s.set_permissions(name, bits)),
                on("set the permissions of", name),
            )
        }

        /// The ids as `SetOwner` above.
        #[pascal_function(cancel = "complete")]
        pub fn set_owner(
            &mut self,
            name: &str,
            user_id: i64,
            group_id: i64,
            follow_link: bool,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            let (user, group) = (u32::try_from(user_id).ok(), u32::try_from(group_id).ok());
            run_in(
                self.scope().map(|s| s.set_owner(name, user, group, follow_link)),
                on("set the owner of", name),
            )
        }

        #[pascal_function(cancel = "complete")]
        pub fn create_sym_link(
            &mut self,
            name: &str,
            target: &str,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            run_in(self.scope().map(|s| s.create_symlink(name, target)), on("create link", name))
        }

        #[pascal_function(cancel = "complete")]
        pub fn create_hard_link(
            &mut self,
            name: &str,
            target: &str,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            run_in(
                self.scope().map(|s| s.create_hard_link(name, target)),
                between("create hard link", name, target),
            )
        }

        #[pascal_function(cancel = "complete")]
        pub fn read_link(
            &mut self,
            name: &str,
        ) -> impl Future<Output = Result<String, PasError>> + 'static {
            run_in(self.scope().map(|s| s.read_link(name)), on("read link", name))
        }
    }

    impl ScopeHandle {
        /// Opens the file `name` as `options` say; `what` names the operation in the error.
        fn open(
            &mut self,
            ctx: &mut CallCtx<'_>,
            name: &str,
            options: OpenOptions,
            what: &'static str,
        ) -> impl Future<Output = Result<FileHandle, PasError>> + 'static {
            if !ctx.host().inline.get() {
                ctx.set_wait_target(name);
            }
            let call = self.scope().map(|s| s.open(name, options));
            let name = name.to_string();
            async move {
                match call?.await {
                    Ok(file) => Ok(FileHandle::opened(file, name)),
                    Err(e) => Err(file_failed(&e, what, &name)),
                }
            }
        }
    }
}
