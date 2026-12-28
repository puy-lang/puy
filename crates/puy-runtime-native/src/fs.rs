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
    InlineHint, Metadata, OpenOptions, SeekFrom, SharedBytes, copied,
};
#[cfg(unix)]
use puy_host::{FileIdentity, FileOwner};

use crate::pool;

#[cfg(any(unix, target_os = "wasi"))]
mod scope;
#[cfg(windows)]
#[path = "fs/scope/windows.rs"]
mod scope;

/// The file system of the OS.
#[derive(Default)]
pub struct StdFs {
    inline: InlineHint,
    #[cfg(unix)]
    walk_scopes: bool,
}

impl StdFs {
    /// A file system that reads the isolate's mark `inline` (`HostSet::inline`).
    pub fn new(inline: InlineHint) -> StdFs {
        StdFs {
            inline,
            #[cfg(unix)]
            walk_scopes: false,
        }
    }

    /// Makes the directories opened with `open_scope` look names up part by part, as where Linux
    /// has no `openat2`, for the tests of that way.
    #[cfg(unix)]
    #[doc(hidden)]
    pub fn walking_scopes(mut self) -> StdFs {
        self.walk_scopes = true;
        self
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

#[cfg(not(windows))]
fn no_creation_time() -> HostError {
    HostError::unsupported("setting the creation time is not supported on this system")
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
    let info = Metadata {
        file_type: file_type(m.file_type()),
        len: m.len(),
        modified: m.modified().ok().and_then(nanos),
        accessed: m.accessed().ok().and_then(nanos),
        created: m.created().ok().and_then(nanos),
        // WASI has no such attribute, and std finds every file read-only: the C library leaves the
        // permission bits 0
        readonly: !cfg!(target_os = "wasi") && m.permissions().readonly(),
        permissions: None,
        status_changed: None,
        identity: None,
        owner: None,
    };
    #[cfg(unix)]
    let info = unix_metadata(m, info);
    info
}

/// `info` with what only Unix keeps, from the same answer `m` of the OS.
#[cfg(unix)]
fn unix_metadata(m: &std::fs::Metadata, info: Metadata) -> Metadata {
    use std::os::unix::fs::MetadataExt;
    Metadata {
        permissions: Some(m.mode() & 0o7777),
        status_changed: m
            .ctime()
            .checked_mul(1_000_000_000)
            .and_then(|n| n.checked_add(m.ctime_nsec())),
        identity: Some(FileIdentity {
            device: m.dev(),
            inode: m.ino(),
            links: m.nlink(),
        }),
        owner: Some(FileOwner {
            user: m.uid(),
            group: m.gid(),
        }),
        ..info
    }
}

/// Whether both paths, their links followed, name the same regular file. One that cannot be read is
/// not: the operation that needs it reports why.
fn name_one_file(a: &str, b: &str) -> bool {
    match (regular_file_id(a), regular_file_id(b)) {
        (Ok(Some(a)), Ok(Some(b))) => a == b,
        _ => false,
    }
}

/// The device and the number there of the regular file `path`, or `None` for anything else.
#[cfg(unix)]
fn regular_file_id(path: &str) -> std::io::Result<Option<(u64, u64)>> {
    let m = metadata(&std::fs::metadata(path)?);
    let id = m.identity.map(|id| (id.device, id.inode));
    Ok(id.filter(|_| m.file_type == FileType::File))
}

#[cfg(target_os = "wasi")]
fn regular_file_id(path: &str) -> std::io::Result<Option<(u64, u64)>> {
    scope::regular_file_id(path)
}

#[cfg(windows)]
fn regular_file_id(path: &str) -> std::io::Result<Option<(u64, u64)>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Ok(None);
    }
    let (volume, index) = volume_and_index(&file)?;
    Ok((index != 0).then_some((u64::from(volume), index)))
}

/// The serial number of the volume of an open file, and the number of the file there.
#[cfg(windows)]
pub(crate) fn volume_and_index(file: &std::fs::File) -> std::io::Result<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open and info has space for the result.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((info.dwVolumeSerialNumber, index))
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
    let mut options = std::fs::OpenOptions::new();
    options
        .read(o.read)
        .write(o.write)
        .append(o.append)
        .truncate(o.truncate)
        .create(o.create)
        .create_new(o.create_new);
    // The low 12 bits: the others are not permissions
    let permissions = o.permissions.map(|p| p & 0o7777);
    if let Some(permissions) = permissions {
        #[cfg(unix)]
        if o.create_new {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, permissions);
        } else {
            return Err(puy_host::no_creation_permissions());
        }
        #[cfg(not(unix))]
        {
            let _ = permissions;
            return Err(puy_host::no_creation_permissions());
        }
    }
    let opened = options.open(path);
    let is_dir = || std::fs::metadata(path).is_ok_and(|m| m.is_dir());
    match opened {
        // Unix opens a directory for reading; the error comes only at the first read
        Ok(f) if f.metadata().is_ok_and(|m| m.is_dir()) => Err(is_directory()),
        #[cfg(unix)]
        Ok(f) if let Some(permissions) = permissions => {
            if let Err(e) = give_exactly(&f, permissions) {
                // What this call created must not stay with other permissions
                let _ = std::fs::remove_file(path);
                return Err(HostError::from_io(&e));
            }
            Ok(f)
        }
        Ok(f) => Ok(f),
        // Windows refuses a directory with `PermissionDenied`, or with `NotFound` when the path
        // ends in a separator (`docs/design/host-interface.md` 3.3), so any failure on a
        // directory is `IsDirectory`
        Err(_) if is_dir() => Err(is_directory()),
        Err(e) => Err(HostError::from_io(&e)),
    }
}

/// Whether something created with the mode `asked` needs its mode `now` set again: the umask took
/// bits from it, or the OS added or ignored some (the set-group-ID bit of a directory).
#[cfg(unix)]
fn mode_differs(m: &std::fs::Metadata, asked: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    m.mode() & 0o7777 != asked
}

/// An error if `m` has a permission bit that `asked` has not: a file system that keeps no
/// permissions may take a mode without a word.
#[cfg(unix)]
fn check_not_wider(m: &std::fs::Metadata, asked: u32) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    check_no_wider_mode(m.mode() & 0o7777, asked)
}

/// [`check_not_wider`] of the permission bits `given`.
#[cfg(unix)]
fn check_no_wider_mode(given: u32, asked: u32) -> std::io::Result<()> {
    if given & !asked != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "the file system does not keep the permissions",
        ));
    }
    Ok(())
}

/// Gives the file or directory `f`, just created with the mode `asked`, exactly that mode.
/// Creating it took the bits of the umask away, so until now it had fewer bits, never more.
#[cfg(unix)]
fn give_exactly(f: &std::fs::File, asked: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if mode_differs(&f.metadata()?, asked) {
        f.set_permissions(std::fs::Permissions::from_mode(asked))?;
        check_not_wider(&f.metadata()?, asked)?;
    }
    Ok(())
}

/// Creates the directory `path` with exactly the mode `asked`.
#[cfg(unix)]
fn create_dir_with_permissions(path: &str, asked: u32) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(asked).create(path)?;
    let given = give_dir_exactly(path, asked);
    if given.is_err() {
        // What this call created must not stay with other permissions
        let _ = std::fs::remove_dir(path);
    }
    given
}

/// [`give_exactly`] for the directory `path`; a link put in its place meanwhile is not followed.
#[cfg(unix)]
fn give_dir_exactly(path: &str, asked: u32) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    // A path that ends in a separator would follow a link
    let path = match path.trim_end_matches('/') {
        "" => path,
        trimmed => trimmed,
    };
    if !mode_differs(&std::fs::symlink_metadata(path)?, asked) {
        return Ok(());
    }
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path);
    match opened {
        Ok(dir) => give_exactly(&dir, asked),
        // Without the right to read it, by its name (Linux needs /proc for this)
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            let name = std::ffi::CString::new(path)?;
            let mode = libc::mode_t::try_from(asked).expect("12 bits");
            // SAFETY: name is a NUL-terminated string that lives through the call.
            let result = unsafe {
                libc::fchmodat(
                    libc::AT_FDCWD,
                    name.as_ptr(),
                    mode,
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            };
            if result != 0 {
                return Err(std::io::Error::last_os_error());
            }
            check_not_wider(&std::fs::symlink_metadata(path)?, asked)
        }
        Err(e) => Err(e),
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

/// The times to set as std takes them.
fn std_times(t: FileTimes) -> Result<std::fs::FileTimes, HostError> {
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
            return Err(no_creation_time());
        }
    }
    Ok(times)
}

/// The error of setting the times of what is neither a file nor a directory.
fn no_times() -> HostError {
    HostError::unsupported("setting the times is supported only for files and directories")
}

fn set_times(path: &str, t: FileTimes) -> Result<(), HostError> {
    let times = std_times(t)?;
    // Opening a pipe would wait for its other end, and opening a device may act on it
    let meta = std::fs::metadata(path).map_err(|e| HostError::from_io(&e))?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(no_times());
    }
    let f = open_for_times(path).map_err(|e| HostError::from_io(&e))?;
    f.set_times(times).map_err(|e| HostError::from_io(&e))
}

fn set_readonly(path: &str, readonly: bool) -> std::io::Result<()> {
    let mut perm = std::fs::metadata(path)?.permissions();
    // WASI has no such attribute: nothing to take away, and std refuses to give it
    if cfg!(target_os = "wasi") && !readonly {
        return Ok(());
    }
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

/// Removes a file or a symbolic link itself.
#[cfg(not(windows))]
fn remove_file(path: &str) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

/// Removes a file or a symbolic link itself. Windows removes a link to a directory (and a
/// junction) as a directory, which leaves what it points to.
#[cfg(windows)]
fn remove_file(path: &str) -> std::io::Result<()> {
    use std::os::windows::fs::FileTypeExt;
    match std::fs::remove_file(path) {
        Err(_) if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink_dir()) => {
            std::fs::remove_dir(path)
        }
        result => result,
    }
}

/// Creates the link `path` to `target`. Windows has two kinds of links and does not follow a
/// relative one with `/` in it.
#[cfg(windows)]
fn create_symlink(path: &str, target: &str) -> std::io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let target = target.replace('/', "\\");
    // A relative target starts at the directory of the link
    let parent = std::path::Path::new(path).parent();
    let full = parent.map_or_else(|| target.clone().into(), |p| p.join(&target));
    if std::fs::metadata(full).is_ok_and(|m| m.is_dir()) {
        symlink_dir(target, path)
    } else {
        symlink_file(target, path)
    }
    .map_err(|e| {
        // The OS denies access when a directory has the name of the link
        let denied = e.kind() == std::io::ErrorKind::PermissionDenied;
        if denied && std::fs::symlink_metadata(path).is_ok() {
            const ERROR_ALREADY_EXISTS: i32 = 183;
            return std::io::Error::from_raw_os_error(ERROR_ALREADY_EXISTS);
        }
        e
    })
}

/// Creates `path` as another name of the file `target`, a link itself.
fn create_hard_link(path: &str, target: &str) -> Result<(), HostError> {
    std::fs::hard_link(target, path).map_err(|e| {
        // The systems have different errors for a directory
        let is_there = e.kind() == std::io::ErrorKind::AlreadyExists;
        if !is_there && std::fs::symlink_metadata(target).is_ok_and(|m| m.is_dir()) {
            return is_directory();
        }
        HostError::from_io(&e)
    })
}

/// The target of the link `path`; for something else there, an error that says so (the OS's
/// text is only about an invalid argument).
fn read_link(path: &str) -> Result<String, HostError> {
    let target = std::fs::read_link(path).map(|p| ordinary_path(path_text(p)));
    target.map_err(|e| {
        if std::fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink()) {
            return not_a_link(&e);
        }
        HostError::from_io(&e)
    })
}

/// The error `e` of reading as a link what is not one.
fn not_a_link(e: &std::io::Error) -> HostError {
    HostError {
        kind: HostErrorKind::Other,
        message: "not a symbolic link".to_string(),
        ..HostError::from_io(e)
    }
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

/// The lock of a file of the OS.
#[cfg(not(target_os = "wasi"))]
struct StdFileLock(std::fs::File);

#[cfg(not(target_os = "wasi"))]
impl puy_host::FileLock for StdFileLock {}

#[cfg(not(target_os = "wasi"))]
impl Drop for StdFileLock {
    fn drop(&mut self) {
        // Closing the file is not enough: a child process being started has the file too until it
        // runs its program. A failure leaves the rest to closing it.
        let _ = self.0.unlock();
    }
}

/// Takes the lock of the file `path` if nobody has it (`Fs::try_lock`).
#[cfg(not(target_os = "wasi"))]
fn try_lock(path: &str, shared: bool) -> Result<Option<StdFileLock>, HostError> {
    let create = OpenOptions {
        read: true,
        write: true,
        create: true,
        ..OpenOptions::default()
    };
    let file = if shared {
        // A file that exists need not be writable
        match open(path, OpenOptions::read()) {
            Err(e) if e.kind == HostErrorKind::NotFound => open(path, create),
            opened => opened,
        }
    } else {
        open(path, create)
    }?;
    let taken = if shared {
        file.try_lock_shared()
    } else {
        file.try_lock()
    };
    match taken {
        Ok(()) => Ok(Some(StdFileLock(file))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(HostError::from_io(&e)),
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
            move |f| Box::new(StdFile::new(f, inline)) as Box<dyn File>,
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

    #[cfg(unix)]
    fn create_dir_with_permissions(&mut self, path: &str, permissions: u32) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || create_dir_with_permissions(&path, permissions & 0o7777))
    }

    fn remove_dir(&mut self, path: &str) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || std::fs::remove_dir(path))
    }

    fn remove_file(&mut self, path: &str) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || remove_file(&path))
    }

    fn rename(&mut self, from: &str, to: &str) -> HostFuture<()> {
        let (from, to) = (from.to_string(), to.to_string());
        self.run(move || std::fs::rename(from, to))
    }

    fn copy(&mut self, from: &str, to: &str) -> HostFuture<u64> {
        let (from, to) = (from.to_string(), to.to_string());
        run(&self.inline, move || {
            // Unix and WASI empty `to` before they read `from`. Windows refuses to open one file for
            // both, and its numbers are not unique on every file system, so they only tell why a
            // copy failed there
            if !cfg!(windows) && name_one_file(&from, &to) {
                return Err(puy_host::same_file());
            }
            std::fs::copy(&from, &to).map_err(|e| {
                if cfg!(windows) && name_one_file(&from, &to) {
                    puy_host::same_file()
                } else {
                    HostError::from_io(&e)
                }
            })
        })
    }

    fn set_times(&mut self, path: &str, times: FileTimes) -> HostFuture<()> {
        let path = path.to_string();
        run(&self.inline, move || set_times(&path, times))
    }

    fn set_readonly(&mut self, path: &str, readonly: bool) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || set_readonly(&path, readonly))
    }

    #[cfg(unix)]
    fn set_permissions(&mut self, path: &str, permissions: u32) -> HostFuture<()> {
        use std::os::unix::fs::PermissionsExt;
        let path = path.to_string();
        self.run(move || {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(permissions))
        })
    }

    #[cfg(unix)]
    fn set_owner(
        &mut self,
        path: &str,
        user: Option<u32>,
        group: Option<u32>,
        follow_links: bool,
    ) -> HostFuture<()> {
        let path = path.to_string();
        self.run(move || {
            if follow_links {
                std::os::unix::fs::chown(path, user, group)
            } else {
                std::os::unix::fs::lchown(path, user, group)
            }
        })
    }

    fn canonicalize(&mut self, path: &str) -> HostFuture<String> {
        let path = path.to_string();
        self.run(move || std::fs::canonicalize(path).map(|p| ordinary_path(path_text(p))))
    }

    #[cfg(unix)]
    fn create_symlink(&mut self, path: &str, target: &str) -> HostFuture<()> {
        let (path, target) = (path.to_string(), target.to_string());
        self.run(move || std::os::unix::fs::symlink(target, path))
    }

    // std has no stable way there; a host refuses an absolute target
    #[cfg(target_os = "wasi")]
    fn create_symlink(&mut self, path: &str, target: &str) -> HostFuture<()> {
        let (path, target) = (path.to_string(), target.to_string());
        self.run(move || scope::create_symlink(&path, &target))
    }

    #[cfg(windows)]
    fn create_symlink(&mut self, path: &str, target: &str) -> HostFuture<()> {
        let (path, target) = (path.to_string(), target.to_string());
        self.run(move || create_symlink(&path, &target))
    }

    fn create_hard_link(&mut self, path: &str, target: &str) -> HostFuture<()> {
        let (path, target) = (path.to_string(), target.to_string());
        run(&self.inline, move || create_hard_link(&path, &target))
    }

    fn read_link(&mut self, path: &str) -> HostFuture<String> {
        let path = path.to_string();
        run(&self.inline, move || read_link(&path))
    }

    // WASI has no locks
    #[cfg(not(target_os = "wasi"))]
    fn try_lock(
        &mut self,
        path: &str,
        shared: bool,
    ) -> HostFuture<Option<Box<dyn puy_host::FileLock>>> {
        let path = path.to_string();
        run_map(
            &self.inline,
            move || try_lock(&path, shared),
            |taken| taken.map(|l| Box::new(l) as Box<dyn puy_host::FileLock>),
        )
    }

    #[cfg(unix)]
    fn open_scope(
        &mut self,
        path: &str,
        links: puy_host::ScopeLinks,
    ) -> HostFuture<Box<dyn puy_host::DirScope>> {
        scope::open_scope(&self.inline, path, links, self.walk_scopes)
    }

    #[cfg(any(windows, target_os = "wasi"))]
    fn open_scope(
        &mut self,
        path: &str,
        links: puy_host::ScopeLinks,
    ) -> HostFuture<Box<dyn puy_host::DirScope>> {
        scope::open_scope(&self.inline, path, links)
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
    fn new(file: std::fs::File, inline: InlineHint) -> StdFile {
        StdFile {
            file: Arc::new(Mutex::new(file)),
            inline,
        }
    }

    /// Does `f` on the file (at once, or on the pool).
    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut std::fs::File) -> std::io::Result<T> + Send + 'static,
    ) -> HostFuture<T> {
        let file = Arc::clone(&self.file);
        run(&self.inline, move || {
            on_file(&file, f).map_err(|e| HostError::from_io(&e))
        })
    }
}

/// Does `f` on the shared file, once the work on it before has ended.
fn on_file<T>(
    file: &Mutex<std::fs::File>,
    f: impl FnOnce(&mut std::fs::File) -> std::io::Result<T>,
) -> std::io::Result<T> {
    f(&mut file.lock().unwrap_or_else(|e| e.into_inner()))
}

impl File for StdFile {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        let file = Arc::clone(&self.file);
        run(&self.inline, move || {
            // The buffer grows with what is read, not with `max`; a refused allocation is an
            // error (`OutOfMemory`), not the end of the process
            // (`docs/design/host-interface.md` 3.8)
            let mut buf = Vec::new();
            let read = on_file(&file, |f| {
                puy_host::alloc::fallible(|| {
                    f.take(u64::try_from(max).unwrap_or(u64::MAX))
                        .read_to_end(&mut buf)
                })
            });
            match read {
                Ok(_) => Ok(buf),
                // The buffer's own; a shortage the OS reports has its code
                Err(e)
                    if e.kind() == std::io::ErrorKind::OutOfMemory
                        && e.raw_os_error().is_none() =>
                {
                    Err(HostError::out_of_memory())
                }
                Err(e) => Err(HostError::from_io(&e)),
            }
        })
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        // Written before this returns: no copy to keep for later
        if pool::at_once(self.inline.get()) {
            let written = on_file(&self.file, |f| f.write_all(bytes));
            return puy_host::ready(written.map_err(|e| HostError::from_io(&e)));
        }
        match copied(bytes) {
            Ok(bytes) => self.run(move |f| f.write_all(&bytes)),
            Err(e) => puy_host::ready(Err(e)),
        }
    }

    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        if pool::at_once(self.inline.get()) {
            return self.write(&bytes);
        }
        // `bytes` is dropped with the closure, before the result is there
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
