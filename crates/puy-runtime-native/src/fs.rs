//! The file system on `std::fs` (`docs/design/stdlib.md` 3.4.1). Shared by the native and the
//! WASI runtimes: on WASI only the preopened directories are reachable, and a path outside them
//! fails with `NotFound` or `PermissionDenied`.
//!
//! An operation runs on a thread of the runtime's pool (`pool.rs`; `docs/spec/tasks.md` 3), so
//! that other tasks run while it waits, unless the host's mark says it may be done at once (the
//! isolate has no other task; on WASI, always).

use std::io::{Read, Seek, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use puy_host::{
    DirEntry, DirReader, File, FileTimes, FileType, Fs, HostError, HostErrorKind, HostFuture,
    InlineHint, Metadata, OpenOptions, SeekFrom,
};

use crate::pool;

/// The file system of the OS.
#[derive(Default)]
pub struct StdFs {
    inline: InlineHint,
}

impl StdFs {
    /// A file system that reads the isolate's mark `inline` (`HostSet::inline`).
    pub fn new(inline: InlineHint) -> StdFs {
        StdFs { inline }
    }

    /// Does `f` (at once, or on the pool), its result made into a `HostFuture`.
    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> std::io::Result<T> + Send + 'static,
    ) -> HostFuture<T> {
        run(&self.inline, move || {
            f().map_err(|e| HostError::from_io(&e))
        })
    }
}

/// Does `f` at once if `inline` says so, else on the pool.
fn run<T: Send + 'static>(
    inline: &InlineHint,
    f: impl FnOnce() -> Result<T, HostError> + Send + 'static,
) -> HostFuture<T> {
    Box::pin(pool::blocking(inline.get(), f))
}

/// [`run`], the result then made into a value that stays on the isolate's thread.
fn run_map<R: Send + 'static, T: 'static>(
    inline: &InlineHint,
    f: impl FnOnce() -> Result<R, HostError> + Send + 'static,
    map: impl FnOnce(R) -> T + 'static,
) -> HostFuture<T> {
    if inline.get() {
        return puy_host::ready(f().map(map));
    }
    let work = pool::blocking(false, f);
    Box::pin(async move { work.await.map(map) })
}

fn is_directory() -> HostError {
    HostError::new(HostErrorKind::IsDirectory, "is a directory")
}

fn path_text(p: std::path::PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

/// Nanoseconds since the UNIX epoch (negative before it); `None` past the range of `i64`.
fn nanos(t: SystemTime) -> Option<i64> {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).ok(),
        Err(e) => i64::try_from(e.duration().as_nanos()).ok().map(|n| -n),
    }
}

/// The `SystemTime` of nanoseconds since the UNIX epoch; an error when the OS cannot represent it
/// (WASI has no time before the epoch), instead of the panic of `+` / `-`.
fn system_time(nanos: i64) -> Result<SystemTime, HostError> {
    let d = Duration::from_nanos(nanos.unsigned_abs());
    let t = if nanos >= 0 {
        UNIX_EPOCH.checked_add(d)
    } else {
        UNIX_EPOCH.checked_sub(d)
    };
    t.ok_or_else(|| HostError::unsupported("the time is out of the range of this system"))
}

fn file_type(t: std::fs::FileType) -> FileType {
    if t.is_symlink() {
        FileType::Symlink
    } else if t.is_dir() {
        FileType::Dir
    } else if t.is_file() {
        FileType::File
    } else {
        FileType::Other
    }
}

fn metadata(m: &std::fs::Metadata) -> Metadata {
    Metadata {
        file_type: file_type(m.file_type()),
        len: m.len(),
        modified: m.modified().ok().and_then(nanos),
        accessed: m.accessed().ok().and_then(nanos),
        created: m.created().ok().and_then(nanos),
        readonly: m.permissions().readonly(),
    }
}

#[cfg(windows)]
pub(crate) fn open_unix_socket_file(
    path: &std::path::Path,
) -> std::io::Result<Option<std::fs::File>> {
    use std::mem::size_of;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FileAttributeTagInfo, GetFileInformationByHandleEx,
    };
    use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_AF_UNIX;

    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: the handle is open and info is writable for the indicated class and size.
    let result = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if result == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((info.ReparseTag == IO_REPARSE_TAG_AF_UNIX).then_some(file))
}

#[cfg(windows)]
fn path_metadata(path: &std::path::Path, follow_links: bool) -> std::io::Result<Metadata> {
    let entry = if follow_links {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    };
    if entry.as_ref().map_or(follow_links, is_reparse_point)
        && let Some(file) = unix_socket_metadata(path, follow_links)
    {
        return Ok(file);
    }
    entry.map(|entry| metadata(&entry))
}

#[cfg(windows)]
fn is_reparse_point(entry: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    entry.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(windows)]
fn unix_socket_metadata(path: &std::path::Path, follow_links: bool) -> Option<Metadata> {
    use std::borrow::Cow;

    // Following the final component of a socket path fails. Resolve terminal links with
    // read_link only for this fallback and keep the original result for other paths.
    let mut path = Cow::Borrowed(path);
    // Windows limits path resolution to 63 reparse points.
    for _ in 0..=63 {
        if !is_reparse_point(&std::fs::symlink_metadata(&path).ok()?) {
            return None;
        }
        if let Some(file) = open_unix_socket_file(&path).ok()? {
            let mut info = metadata(&file.metadata().ok()?);
            info.file_type = FileType::Other;
            return Some(info);
        }
        if !follow_links {
            return None;
        }
        let target = std::fs::read_link(&path).ok()?;
        path = Cow::Owned(path.with_file_name(target));
    }
    None
}

#[cfg(not(windows))]
fn path_metadata(path: &std::path::Path, follow_links: bool) -> std::io::Result<Metadata> {
    let entry = if follow_links {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    }?;
    Ok(metadata(&entry))
}

fn open(path: &str, o: OpenOptions) -> Result<std::fs::File, HostError> {
    let opened = std::fs::OpenOptions::new()
        .read(o.read)
        .write(o.write)
        .append(o.append)
        .truncate(o.truncate)
        .create(o.create)
        .create_new(o.create_new)
        .open(path);
    let is_dir = || std::fs::metadata(path).is_ok_and(|m| m.is_dir());
    match opened {
        // Unix opens a directory for reading; the error comes only at the first read
        Ok(f) if f.metadata().is_ok_and(|m| m.is_dir()) => Err(is_directory()),
        Ok(f) => Ok(f),
        // Windows refuses a directory with `PermissionDenied`, or with `NotFound` when the path
        // ends in a separator (`docs/design/host-interface.md` 3.3), so any failure on a
        // directory is `IsDirectory`
        Err(_) if is_dir() => Err(is_directory()),
        Err(e) => Err(HostError::from_io(&e)),
    }
}

/// Opens `path` (a file or a directory) to set its times. On Unix it is opened for reading, as
/// std has no stable way to set the times by path: a file the owner may not read cannot have its
/// times set, though the OS would allow it by path.
fn open_for_times(path: &str) -> std::io::Result<std::fs::File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES only, which a read-only file allows too; backup semantics to
        // open a directory
        const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        std::fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }
    #[cfg(not(windows))]
    {
        // Setting the times of an open file needs no write access on Unix
        std::fs::File::open(path)
    }
}

fn set_times(path: &str, t: FileTimes) -> Result<(), HostError> {
    let mut times = std::fs::FileTimes::new();
    if let Some(n) = t.accessed {
        times = times.set_accessed(system_time(n)?);
    }
    if let Some(n) = t.modified {
        times = times.set_modified(system_time(n)?);
    }
    if let Some(n) = t.created {
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
            times = times.set_created(system_time(n)?);
        }
        #[cfg(not(windows))]
        {
            let _ = n;
            return Err(HostError::unsupported(
                "setting the creation time is not supported on this system",
            ));
        }
    }
    // Opening a pipe would wait for its other end, and opening a device may act on it
    let meta = std::fs::metadata(path).map_err(|e| HostError::from_io(&e))?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(HostError::unsupported(
            "setting the times is supported only for files and directories",
        ));
    }
    let f = open_for_times(path).map_err(|e| HostError::from_io(&e))?;
    f.set_times(times).map_err(|e| HostError::from_io(&e))
}

fn set_readonly(path: &str, readonly: bool) -> std::io::Result<()> {
    let mut perm = std::fs::metadata(path)?.permissions();
    #[cfg(unix)]
    {
        // `set_readonly(false)` would give everyone the write permission; give the owner's back
        use std::os::unix::fs::PermissionsExt;
        let mode = perm.mode();
        perm.set_mode(if readonly {
            mode & !0o222
        } else {
            mode | 0o200
        });
    }
    #[cfg(not(unix))]
    perm.set_readonly(readonly);
    std::fs::set_permissions(path, perm)
}

/// `canonicalize` gives a verbatim path on Windows (`\\?\C:\a`); hand back the ordinary form
/// (`C:\a`, `\\server\share\a`) that the rest of the program writes.
fn ordinary_path(p: String) -> String {
    if !cfg!(windows) {
        return p;
    }
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = p.strip_prefix(r"\\?\")
        && rest.as_bytes().get(1) == Some(&b':')
    {
        rest.to_string()
    } else {
        p
    }
}

impl Fs for StdFs {
    // On WASI it reaches only the preopened directories; whether SQLite may open them itself
    // there is decided with WASI's SQLite (M6; docs/design/data.md 6.4)
    fn is_native_os(&self) -> bool {
        cfg!(not(target_family = "wasm"))
    }

    fn open(&mut self, path: &str, options: OpenOptions) -> HostFuture<Box<dyn File>> {
        let path = path.to_string();
        let inline = self.inline.clone();
        run_map(
            &self.inline,
            move || open(&path, options),
            move |f| {
                Box::new(StdFile {
                    file: Arc::new(Mutex::new(f)),
                    inline,
                }) as Box<dyn File>
            },
        )
    }

    fn metadata(&mut self, path: &str, follow_links: bool) -> HostFuture<Metadata> {
        let path = path.to_string();
        self.run(move || path_metadata(path.as_ref(), follow_links))
    }

    fn read_dir(&mut self, path: &str) -> HostFuture<Box<dyn DirReader>> {
        let path = path.to_string();
        let inline = self.inline.clone();
        run_map(
            &self.inline,
            move || std::fs::read_dir(path).map_err(|e| HostError::from_io(&e)),
            move |r| {
                Box::new(StdDirReader {
                    dir: Arc::new(Mutex::new(r)),
                    inline,
                }) as Box<dyn DirReader>
            },
        )
    }

    fn create_dir(&mut self, path: &str, recursive: bool) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || {
            if recursive {
                std::fs::create_dir_all(path)
            } else {
                std::fs::create_dir(path)
            }
        })
    }

    fn remove_dir(&mut self, path: &str) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || std::fs::remove_dir(path))
    }

    fn remove_file(&mut self, path: &str) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || std::fs::remove_file(path))
    }

    fn rename(&mut self, from: &str, to: &str) -> HostFuture<()> {
        let (from, to) = (from.to_string(), to.to_string());
        self.run(move || std::fs::rename(from, to))
    }

    fn copy(&mut self, from: &str, to: &str) -> HostFuture<u64> {
        let (from, to) = (from.to_string(), to.to_string());
        self.run(move || std::fs::copy(from, to))
    }

    fn set_times(&mut self, path: &str, times: FileTimes) -> HostFuture<()> {
        let path = path.to_string();
        run(&self.inline, move || set_times(&path, times))
    }

    fn set_readonly(&mut self, path: &str, readonly: bool) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || set_readonly(&path, readonly))
    }

    fn canonicalize(&mut self, path: &str) -> HostFuture<String> {
        let path = path.to_string();
        self.run(move || std::fs::canonicalize(path).map(|p| ordinary_path(path_text(p))))
    }

    fn read_link(&mut self, path: &str) -> HostFuture<String> {
        let path = path.to_string();
        self.run(move || std::fs::read_link(path).map(path_text))
    }
}

/// An open file of the OS. The file is shared with the work on it running on the pool: an
/// operation abandoned by its task keeps it open until the operation ends
/// (`docs/spec/tasks.md` 5.4).
struct StdFile {
    file: Arc<Mutex<std::fs::File>>,
    inline: InlineHint,
}

impl StdFile {
    /// Does `f` on the file (at once, or on the pool).
    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut std::fs::File) -> std::io::Result<T> + Send + 'static,
    ) -> HostFuture<T> {
        let file = Arc::clone(&self.file);
        run(&self.inline, move || {
            let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut file).map_err(|e| HostError::from_io(&e))
        })
    }
}

impl File for StdFile {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        self.run(move |f| {
            // The buffer grows with what is read, not with `max`; a refused allocation is an
            // error (`OutOfMemory`), not the end of the process
            // (`docs/design/host-interface.md` 3.8)
            let mut buf = Vec::new();
            puy_host::alloc::fallible(|| {
                f.take(u64::try_from(max).unwrap_or(u64::MAX))
                    .read_to_end(&mut buf)
            })?;
            Ok(buf)
        })
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        let bytes = bytes.to_vec();
        self.run(move |f| f.write_all(&bytes))
    }

    fn seek(&mut self, pos: SeekFrom) -> HostFuture<u64> {
        self.run(move |f| {
            f.seek(match pos {
                SeekFrom::Start(n) => std::io::SeekFrom::Start(n),
                SeekFrom::End(n) => std::io::SeekFrom::End(n),
                SeekFrom::Current(n) => std::io::SeekFrom::Current(n),
            })
        })
    }

    fn set_len(&mut self, len: u64) -> HostFuture<()> {
        self.run(move |f| f.set_len(len))
    }

    fn flush(&mut self) -> HostFuture<()> {
        self.run(|f| f.flush())
    }

    fn sync(&mut self) -> HostFuture<()> {
        self.run(|f| f.sync_all())
    }

    fn metadata(&mut self) -> HostFuture<Metadata> {
        self.run(|f| f.metadata().map(|m| metadata(&m)))
    }
}

/// A directory of the OS being listed.
struct StdDirReader {
    dir: Arc<Mutex<std::fs::ReadDir>>,
    inline: InlineHint,
}

impl DirReader for StdDirReader {
    fn next_batch(&mut self, max: usize) -> HostFuture<Vec<DirEntry>> {
        let dir = Arc::clone(&self.dir);
        run(&self.inline, move || {
            let mut dir = dir.lock().unwrap_or_else(|e| e.into_inner());
            let mut out = Vec::new();
            while out.len() < max {
                let Some(e) = dir.next() else { break };
                let entry = e.and_then(|e| {
                    Ok(DirEntry {
                        name: e.file_name().to_string_lossy().into_owned(),
                        file_type: file_type(e.file_type()?),
                    })
                });
                match entry {
                    Ok(entry) => out.push(entry),
                    Err(e) => return Err(HostError::from_io(&e)),
                }
            }
            Ok(out)
        })
    }
}
