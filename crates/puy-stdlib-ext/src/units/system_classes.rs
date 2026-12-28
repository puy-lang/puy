//! The Rust parts of `System.Classes`: the unit `System.Classes.Native`, which the Pascal unit
//! uses in its `implementation` part (`docs/design/stdlib.md` 3.1, 3.4.1; specification:
//! `docs/spec/stdlib/System.Classes/TStream.md`).
//!
//! `TFileHandle` owns a file the host's file system opened (`Fs::open`); `TFileStream` holds one
//! and does the rest in Pascal. Each operation is one call of the handle, suspendable and run to
//! its end (`cancel = "complete"`; requirements §7.1). A failure of the host is an `EInOutError`
//! (or the `ENotSupportedException` of a missing file system) with its kind and code, whose
//! message names the operation and the file; the Pascal unit raises its stream exceptions from
//! it. Closing drops the handle, which closes the file.
//!
//! An operation a deadline abandoned (`AbandonBlocking`; `docs/spec/tasks.md` 5.4) leaves the
//! handle broken: it lets go of the file, which closes once the operation ends, and every later
//! operation fails with the message `BrokenMessage` gives, which the Pascal unit raises as
//! `EStreamError`.

#[puy_ext::pascal_module(unit = "System.Classes.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;
    use puy_ext::{AbandonToken, BytesArg, File, HostError, OpenOptions, SeekFrom};

    /// The message of an operation on a file whose earlier operation was abandoned.
    const BROKEN: &str = "the stream is broken: an operation on it was abandoned";

    /// The message an operation fails with on a broken file (`EInOutError`), which the Pascal
    /// unit raises as `EStreamError` instead. Asked only once an operation failed.
    #[pascal_function]
    pub fn broken_message() -> String {
        BROKEN.to_string()
    }

    /// The 0-based position of the first line break (CR or LF) at or after the code unit
    /// `StartIndex` (0-based) of `S`, or -1 when there is none: the search of
    /// `TStreamReader.ReadLine`, done in place on the decoded text so that a line costs one call
    /// instead of a VM loop over its characters (`docs/spec/stdlib/System.Classes/Readers.md`).
    #[pascal_function]
    pub fn line_break_index(s: PasStr<'_>, start_index: i32) -> i32 {
        let start = usize::try_from(start_index).unwrap_or(0);
        let found = match s {
            PasStr::Ascii(b) => b
                .get(start..)
                .and_then(|b| b.iter().position(|&c| c == b'\n' || c == b'\r')),
            PasStr::Utf16(u) => u
                .get(start..)
                .and_then(|u| u.iter().position(|&c| c == 10 || c == 13)),
        };
        found.map_or(-1, |i| {
            i32::try_from(start + i).expect("a string's length fits in Integer")
        })
    }

    /// Whether only the variable passed refers to `Bytes`: then no other task can write the array
    /// (`TFileStream.WriteMoved`).
    #[pascal_function]
    pub fn is_only_reference(ctx: &mut CallCtx<'_>, bytes: BytesArg) -> Result<bool, PasError> {
        bytes.is_unique(ctx)
    }

    /// How many operations the running task has left behind (`TTimeoutOption.AbandonBlocking`):
    /// one that grows during a call tells that the call left one.
    #[pascal_function]
    pub fn abandoned_calls(ctx: &mut CallCtx<'_>) -> i64 {
        i64::from(ctx.abandoned_calls())
    }

    /// The ways `OpenFile` opens a file.
    const OPEN_READ: i32 = 0;
    const OPEN_WRITE: i32 = 1;
    const OPEN_READ_WRITE: i32 = 2;
    const CREATE: i32 = 3;
    const CREATE_NEW: i32 = 4;
    const OPEN_OR_CREATE: i32 = 5;

    /// An open file of the host (or a closed one).
    #[pascal_class(name = "TFileHandle")]
    pub struct FileHandle {
        file: Option<Box<dyn File>>,
        path: String,
        /// The token of the last operation, which tells if it was abandoned.
        last: Option<AbandonToken>,
    }

    /// The exception of the host's failure `e` in `what` (`read`, `write`, …) of the file `path`.
    pub(crate) fn failed(e: &HostError, what: &str, path: &str) -> PasError {
        PasError::host(e, format!("cannot {what} file '{path}': {}", e.fixed_text()))
    }

    /// Opens `Path`: `Mode` 0 to read, 1 to write, 2 to read and write (the file must exist), 3
    /// to create it (or cut it to 0 bytes), 4 to create it only if nothing is there yet, 5 to
    /// create it or keep the contents it has; 3 to 5 read and write. (The order of
    /// `TFileOpenMode`.)
    #[pascal_function(cancel = "complete")]
    pub fn open_file(
        ctx: &mut CallCtx<'_>,
        path: &str,
        mode: i32,
    ) -> impl Future<Output = Result<FileHandle, PasError>> + 'static {
        let (options, what) = options_of(mode);
        open(ctx, path, options, what)
    }

    /// How the host opens a file for the `Mode` of `OpenFile`, and the name of the operation in
    /// an error.
    pub(crate) fn options_of(mode: i32) -> (OpenOptions, &'static str) {
        let (read, write) = match mode {
            OPEN_READ => (true, false),
            OPEN_WRITE => (false, true),
            OPEN_READ_WRITE | CREATE | CREATE_NEW | OPEN_OR_CREATE => (true, true),
            _ => (true, false),
        };
        let options = OpenOptions {
            read,
            write,
            create: mode == CREATE || mode == OPEN_OR_CREATE,
            truncate: mode == CREATE,
            create_new: mode == CREATE_NEW,
            ..OpenOptions::default()
        };
        (options, if mode >= CREATE { "create" } else { "open" })
    }

    /// The options of `CreateFileWithPermissions`.
    pub(crate) fn options_with_permissions(permissions: i32) -> OpenOptions {
        OpenOptions {
            read: true,
            write: true,
            create_new: true,
            permissions: Some((permissions & 0o7777) as u32),
            ..OpenOptions::default()
        }
    }

    /// Creates `Path`, where nothing may be yet, with exactly the permission bits `Permissions`
    /// (`OpenOptions.permissions`), to read and write.
    #[pascal_function(cancel = "complete")]
    pub fn create_file_with_permissions(
        ctx: &mut CallCtx<'_>,
        path: &str,
        permissions: i32,
    ) -> impl Future<Output = Result<FileHandle, PasError>> + 'static {
        open(ctx, path, options_with_permissions(permissions), "create")
    }

    /// Opens `path` as `options` say; `what` names the operation in the error.
    fn open(
        ctx: &mut CallCtx<'_>,
        path: &str,
        options: OpenOptions,
        what: &'static str,
    ) -> impl Future<Output = Result<FileHandle, PasError>> + 'static {
        let path = path.to_string();
        if !ctx.host().inline.get() {
            ctx.set_wait_target(&path);
        }
        let call = ctx.host().fs().map(|fs| fs.open(&path, options));
        async move {
            let file = call?.await.map_err(|e| failed(&e, what, &path))?;
            Ok(FileHandle::opened(file, path))
        }
    }

    impl FileHandle {
        /// A handle of `file`, which the host opened by the name `path`.
        pub(crate) fn opened(file: Box<dyn File>, path: String) -> FileHandle {
            FileHandle {
                file: Some(file),
                path,
                last: None,
            }
        }
    }

    #[pascal_methods]
    impl FileHandle {
        /// The open file for an operation whose call is `ctx`, or the error of a closed or
        /// broken one (the Pascal unit checks that it is open first, and makes the error of a
        /// broken one its `EStreamError`).
        fn file(&mut self, ctx: &mut CallCtx<'_>) -> Result<&mut Box<dyn File>, PasError> {
            if self.last.as_ref().is_some_and(AbandonToken::is_abandoned) {
                // Let go of the file: it closes once the abandoned operation ends
                self.file = None;
                return Err(PasError::in_out(BROKEN, 0));
            }
            // A call done where it is made (no other task) never waits: nothing to watch or
            // abandon
            if ctx.host().inline.get() {
                self.last = None;
            } else {
                ctx.set_wait_target(&self.path);
                self.last = Some(ctx.abandon_token());
            }
            self.file.as_mut().ok_or_else(|| {
                PasError::new("EInvalidOperation", format!("the file '{}' is closed", self.path))
            })
        }

        /// Up to `Count` bytes from the position (fewer at the end of the file; none past it).
        #[pascal_function(cancel = "complete")]
        pub fn read(
            &mut self, ctx: &mut CallCtx<'_>,
            count: i32,
        ) -> impl Future<Output = Result<Vec<u8>, PasError>> + 'static {
            let path = self.path.clone();
            let call = self
                .file(ctx)
                .map(|f| f.read(usize::try_from(count).unwrap_or(0)));
            async move { call?.await.map_err(|e| failed(&e, "read", &path)) }
        }

        /// Writes the `Count` bytes of `Bytes` at `Offset` (the Pascal unit checked the range).
        #[pascal_function(cancel = "complete")]
        pub fn write(
            &mut self, ctx: &mut CallCtx<'_>,
            bytes: BytesArg,
            offset: i32,
            count: i32,
        ) -> impl Future<Output = Result<(), PasError>> + 'static {
            let path = self.path.clone();
            // The bytes are borrowed from the array, not copied. A write done on a thread reads
            // them from the array as well (`BytesArg::share`), or the host copies the part it
            // writes
            let call = self.file(ctx).and_then(|file| {
                let len = bytes.get(ctx)?.len();
                let range = usize::try_from(offset)
                    .ok()
                    .zip(usize::try_from(count).ok())
                    .and_then(|(o, c)| Some(o..o.checked_add(c)?))
                    .filter(|r| r.end <= len);
                let range = range.ok_or_else(|| {
                    PasError::new(
                        "ERangeError",
                        format!("bytes {offset}..+{count} out of {len} bytes"),
                    )
                })?;
                if !ctx.host().inline.get()
                    && let Some(shared) = bytes.share(ctx, range.clone())?
                {
                    return Ok(file.write_shared(shared));
                }
                Ok(file.write(&bytes.get(ctx)?[range]))
            });
            async move { call?.await.map_err(|e| failed(&e, "write", &path)) }
        }

        /// Moves the position: `Origin` 0 from the start, 1 from the position, 2 from the end.
        /// Returns the new position. (The Pascal unit refuses a negative offset from the start.)
        #[pascal_function(cancel = "complete")]
        pub fn seek(
            &mut self, ctx: &mut CallCtx<'_>,
            offset: i64,
            origin: i32,
        ) -> impl Future<Output = Result<i64, PasError>> + 'static {
            let path = self.path.clone();
            let pos = match origin {
                0 => SeekFrom::Start(offset.max(0) as u64),
                1 => SeekFrom::Current(offset),
                _ => SeekFrom::End(offset),
            };
            let call = self.file(ctx).map(|f| f.seek(pos));
            async move {
                let at = call?.await.map_err(|e| failed(&e, "seek in", &path))?;
                Ok(i64::try_from(at).unwrap_or(i64::MAX))
            }
        }

        /// The size of the file in bytes.
        #[pascal_function(cancel = "complete")]
        pub fn size(&mut self, ctx: &mut CallCtx<'_>) -> impl Future<Output = Result<i64, PasError>> + 'static {
            let path = self.path.clone();
            let call = self.file(ctx).map(|f| f.metadata());
            async move {
                let m = call?.await.map_err(|e| failed(&e, "read the size of", &path))?;
                Ok(i64::try_from(m.len).unwrap_or(i64::MAX))
            }
        }

        /// Cuts or extends the file to `Size` bytes (extended with zeros).
        #[pascal_function(cancel = "complete")]
        pub fn set_size(&mut self, ctx: &mut CallCtx<'_>, size: i64) -> impl Future<Output = Result<(), PasError>> + 'static {
            let path = self.path.clone();
            let call = self.file(ctx).map(|f| f.set_len(size.max(0) as u64));
            async move { call?.await.map_err(|e| failed(&e, "resize", &path)) }
        }

        /// Writes out what the host buffers.
        #[pascal_function(cancel = "complete")]
        pub fn flush(&mut self, ctx: &mut CallCtx<'_>) -> impl Future<Output = Result<(), PasError>> + 'static {
            let path = self.path.clone();
            let call = self.file(ctx).map(|f| f.flush());
            async move { call?.await.map_err(|e| failed(&e, "write", &path)) }
        }

        /// Closes the file (dropping the handle); nothing if it is closed.
        pub fn close(&mut self) {
            self.file = None;
        }
    }
}
