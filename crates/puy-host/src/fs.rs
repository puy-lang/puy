//! The file system (`docs/design/stdlib.md` 3.4.1): `Fs`, the `File` handle it opens and the
//! `DirReader` it lists with.
//!
//! - Every operation touches the host, so every one is suspendable (`HostFuture`; requirements
//!   §7.1). None can be stopped half way, so their cancel mode is [`crate::CancelMode::Complete`].
//!   The M5a implementations do the work at once and return a completed `Future`.
//! - Paths are UTF-8 (`&str`): the VM turns a Pascal `string` into UTF-8 (a lone surrogate becomes
//!   U+FFFD). A name the OS returns that is not valid text (a listed name, a link target) has its
//!   invalid parts replaced with U+FFFD, as with environment variables; such a name cannot be
//!   opened again.
//! - Handles are trait objects owned by whoever opened them: dropping a `File` closes it. `Drop`
//!   only closes the OS handle; a caller that wants written data on disk calls `flush` / `sync`
//!   first.
//! - Times are nanoseconds since the UNIX epoch (as `Clock::wall_nanos`); a time the OS does not
//!   keep is `None`.

use std::ops::{Deref, Range};
use std::sync::Arc;

use crate::{DirScope, HostError, HostErrorKind, HostFuture, ScopeLinks};

/// How [`Fs::open`] opens a file. The fields have the meaning of `std::fs::OpenOptions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OpenOptions {
    pub read: bool,
    pub write: bool,
    /// Every write goes to the end (implies `write`).
    pub append: bool,
    /// Cuts an existing file to 0 bytes (needs `write`).
    pub truncate: bool,
    /// Creates the file if it does not exist (needs `write` or `append`).
    pub create: bool,
    /// Creates the file and fails with `AlreadyExists` if it exists (needs `write` or `append`).
    pub create_new: bool,
    /// The permission bits ([`Metadata::permissions`]) of the file created, exactly: whatever the
    /// process takes from new files (the umask) is not applied, and at no moment does the file
    /// have a bit that is not asked for. (The OS may drop the set-group-ID bit without an error.) Only with `create_new`; `Unsupported` without it and
    /// where there are no permission bits, and then nothing is created.
    pub permissions: Option<u32>,
}

impl OpenOptions {
    /// Opens an existing file for reading.
    pub fn read() -> Self {
        OpenOptions {
            read: true,
            ..Self::default()
        }
    }

    /// Creates the file, or cuts an existing one to 0 bytes, for writing.
    pub fn create() -> Self {
        OpenOptions {
            write: true,
            create: true,
            truncate: true,
            ..Self::default()
        }
    }
}

/// Where [`File::seek`] counts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SeekFrom {
    Start(u64),
    End(i64),
    Current(i64),
}

/// What a path names. A symbolic link is `Symlink` only where the link itself is asked about
/// (`Fs::metadata` with `follow_links = false`, and the entries of a listing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileType {
    File,
    Dir,
    Symlink,
    /// A device, a pipe, a socket, …
    Other,
}

/// The attributes of a file or a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub file_type: FileType,
    /// Size in bytes.
    pub len: u64,
    pub modified: Option<i64>,
    pub accessed: Option<i64>,
    pub created: Option<i64>,
    pub readonly: bool,
    /// The permission bits of Unix with the set-user-ID, set-group-ID and sticky bits (the low
    /// 12 bits of `st_mode`); `None` where there are none.
    pub permissions: Option<u32>,
    /// When the contents or the attributes last changed (`ctime` of Unix, which no program can
    /// set). Not the creation time.
    pub status_changed: Option<i64>,
    pub identity: Option<FileIdentity>,
    pub owner: Option<FileOwner>,
}

/// Which file a path names: two paths with the same `device` and `inode` name one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileIdentity {
    pub device: u64,
    pub inode: u64,
    /// How many names (hard links) the file has.
    pub links: u64,
}

/// The error of copying a file onto itself ([`Fs::copy`]).
pub fn same_file() -> HostError {
    HostError::new(
        HostErrorKind::Other,
        "the source and the destination are the same file".to_string(),
    )
}

/// The numeric owner of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileOwner {
    pub user: u32,
    pub group: u32,
}

/// One entry of a directory listing (`.` and `..` are never listed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// The name inside the directory (not the whole path).
    pub name: String,
    /// The type of the entry itself: a symbolic link is `Symlink`, not followed.
    pub file_type: FileType,
}

/// The times [`Fs::set_times`] sets; `None` leaves that time as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FileTimes {
    pub accessed: Option<i64>,
    pub modified: Option<i64>,
    /// Only some OSes (Windows) let the creation time be set; elsewhere `Some` fails with
    /// `Unsupported`.
    pub created: Option<i64>,
}

/// The error of creating something with permission bits where there are none.
pub fn no_creation_permissions() -> HostError {
    HostError::unsupported("creating with permissions is not supported on this system")
}

/// The error of setting permission bits where there are none.
pub(crate) fn no_permissions() -> HostError {
    HostError::unsupported("setting the permissions is not supported on this system")
}

/// The error of setting the owner where files have none.
pub(crate) fn no_owner() -> HostError {
    HostError::unsupported("setting the owner is not supported on this system")
}

/// The error of creating a hard link where files have only one name.
pub(crate) fn no_hard_links() -> HostError {
    HostError::unsupported("creating a hard link is not supported on this system")
}

/// The error of locking a file where there are no locks.
pub(crate) fn no_locks() -> HostError {
    HostError::unsupported("locking a file is not supported on this system")
}

/// The file system.
pub trait Fs {
    /// Opens a file. Opening a directory fails with `IsDirectory` on every OS.
    fn open(&mut self, path: &str, options: OpenOptions) -> HostFuture<Box<dyn File>>;
    /// The attributes of `path`. With `follow_links`, a symbolic link is followed to its target.
    fn metadata(&mut self, path: &str, follow_links: bool) -> HostFuture<Metadata>;
    /// Starts listing a directory.
    fn read_dir(&mut self, path: &str) -> HostFuture<Box<dyn DirReader>>;
    /// Creates a directory; with `recursive`, its missing parents too, and an existing directory
    /// is not an error.
    fn create_dir(&mut self, path: &str, recursive: bool) -> HostFuture<()>;
    /// Creates the directory `path` with the permission bits `permissions`, as
    /// [`OpenOptions::permissions`] does a file: anything already at `path` is `AlreadyExists`,
    /// and its parent must exist. `Unsupported` where there are none, and by default.
    fn create_dir_with_permissions(&mut self, path: &str, permissions: u32) -> HostFuture<()> {
        let _ = (path, permissions);
        crate::ready(Err(no_creation_permissions()))
    }
    /// Removes an empty directory.
    fn remove_dir(&mut self, path: &str) -> HostFuture<()>;
    /// Removes a file (or a symbolic link itself).
    fn remove_file(&mut self, path: &str) -> HostFuture<()>;
    /// Renames or moves a file or a directory. An existing file at `to` is replaced where the OS
    /// does so.
    fn rename(&mut self, from: &str, to: &str) -> HostFuture<()>;
    /// Copies the contents of a file (replacing `to` if it exists) and returns the bytes copied.
    /// When both name one file, through links too, fails with [`same_file`] and leaves it as it is.
    fn copy(&mut self, from: &str, to: &str) -> HostFuture<u64>;
    /// Sets the times of a file or a directory.
    fn set_times(&mut self, path: &str, times: FileTimes) -> HostFuture<()>;
    /// Sets or clears the read-only attribute (on Unix, clearing gives the owner the write
    /// permission back).
    fn set_readonly(&mut self, path: &str, readonly: bool) -> HostFuture<()>;
    /// Sets the permission bits of a file or a directory ([`Metadata::permissions`]), following
    /// a symbolic link. `Unsupported` where there are none, and by default.
    fn set_permissions(&mut self, path: &str, permissions: u32) -> HostFuture<()> {
        let _ = (path, permissions);
        crate::ready(Err(no_permissions()))
    }
    /// Sets the owner of a file or a directory; `None` leaves the user or the group as it is.
    /// Without `follow_links`, a symbolic link itself is changed. `Unsupported` where files have
    /// no numeric owner, and by default.
    fn set_owner(
        &mut self,
        path: &str,
        user: Option<u32>,
        group: Option<u32>,
        follow_links: bool,
    ) -> HostFuture<()> {
        let _ = (path, user, group, follow_links);
        crate::ready(Err(no_owner()))
    }
    /// The absolute path with every symbolic link, `.` and `..` resolved. The file must exist.
    fn canonicalize(&mut self, path: &str) -> HostFuture<String>;
    /// Creates the symbolic link `path` that points to `target`, which need not exist and is
    /// stored as given (Windows stores `/` as `\`, which its links need, and makes a link to a
    /// directory where `target` is one at the time). Anything already at `path` is
    /// `AlreadyExists`. `Unsupported` where there are no links, and by default.
    fn create_symlink(&mut self, path: &str, target: &str) -> HostFuture<()> {
        let _ = (path, target);
        crate::ready(Err(HostError::unsupported(
            "creating a symbolic link is not supported on this system",
        )))
    }
    /// Creates `path` as another name of the file `target`, which must exist: a symbolic link
    /// itself, not what it points to. Anything already at `path` is `AlreadyExists`, and a
    /// directory at `target` `IsDirectory`. `Unsupported` where files have only one name, and by
    /// default; a file system of an OS that has none may fail in another way.
    fn create_hard_link(&mut self, path: &str, target: &str) -> HostFuture<()> {
        let _ = (path, target);
        crate::ready(Err(no_hard_links()))
    }
    /// The target a symbolic link points to, as stored in the link. Anything else at `path` is
    /// an error of the kind `Other`.
    fn read_link(&mut self, path: &str) -> HostFuture<String>;
    /// Holds the directory `path` open (following links to it), so that names stay under it.
    /// `Unsupported` by default: the standard library then checks the names one part at a time
    /// itself, which other programs can race with where there are links ([`Fs::has_links`]).
    fn open_scope(&mut self, path: &str, links: ScopeLinks) -> HostFuture<Box<dyn DirScope>> {
        let _ = (path, links);
        crate::ready(Err(HostError::unsupported(
            "holding a directory open is not supported on this system",
        )))
    }
    /// Takes the lock of the file `path` without waiting for it, creating the file if it does not
    /// exist: `None` while someone else has it, in this process or another. With `shared`, any
    /// number may have it at once, but not together with one who has it alone. A file that exists
    /// must be writable, or only readable with `shared`. `Unsupported` where there are no locks,
    /// and by default; then no file is created.
    fn try_lock(&mut self, path: &str, shared: bool) -> HostFuture<Option<Box<dyn FileLock>>> {
        let _ = (path, shared);
        crate::ready(Err(no_locks()))
    }
    /// Whether a path in it may go through a symbolic link. Where none can, a name without `..`
    /// stays under its directory whatever other programs do, so the names the standard library
    /// checks for a file system without [`Fs::open_scope`] cannot lead out. `true` by default.
    fn has_links(&self) -> bool {
        true
    }
    /// Whether this is the OS's own file system, unrestricted, so that a library may open the
    /// same paths itself (SQLite's OS VFS; `docs/design/data.md` 7.1). `false` for a file system
    /// the embedder implemented or narrowed, and by default.
    fn is_native_os(&self) -> bool {
        false
    }
}

/// The lock of a file (returned by [`Fs::try_lock`]), held until this is dropped or the process
/// ends, however it ends. The file stays.
pub trait FileLock {}

/// An open file (returned by [`Fs::open`]). Dropping it closes the OS handle.
pub trait File {
    /// Reads up to `max` bytes from the current position. Fewer come back only at the end of the
    /// file; none means the position is at the end.
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>>;
    /// Writes all of `bytes` at the current position (at the end when opened with `append`).
    fn write(&mut self, bytes: &[u8]) -> HostFuture<()>;
    /// [`File::write`] of bytes the host may keep until the write ends, instead of copying them to
    /// hand them to a thread. What is kept is let go of before the future is ready, so that the
    /// owner of the bytes finds them its own again. Implementations that write before they return
    /// need nothing of their own.
    fn write_shared(&mut self, bytes: SharedBytes) -> HostFuture<()> {
        self.write(&bytes)
    }
    /// Moves the position and returns it, counted from the start.
    fn seek(&mut self, pos: SeekFrom) -> HostFuture<u64>;
    /// Cuts or extends (with zeros) the file to `len` bytes. The position does not move.
    fn set_len(&mut self, len: u64) -> HostFuture<()>;
    /// Hands what the implementation buffers to the OS.
    fn flush(&mut self) -> HostFuture<()>;
    /// Waits until the contents and the attributes are on the storage.
    fn sync(&mut self) -> HostFuture<()>;
    /// The attributes of the open file.
    fn metadata(&mut self) -> HostFuture<Metadata>;
}

/// Bytes read where they are by whoever holds this, on any thread (`docs/design/host-interface.md`
/// 3.9): a range of a buffer that does not change while it is held.
#[derive(Clone)]
pub struct SharedBytes {
    buffer: Arc<dyn AsRef<[u8]> + Send + Sync>,
    range: Range<usize>,
}

impl SharedBytes {
    /// The bytes `range` of `buffer`, `None` if they are not all in it.
    pub fn new(
        buffer: Arc<dyn AsRef<[u8]> + Send + Sync>,
        range: Range<usize>,
    ) -> Option<SharedBytes> {
        (*buffer).as_ref().get(range.clone())?;
        Some(SharedBytes { buffer, range })
    }
}

impl Deref for SharedBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &(*self.buffer).as_ref()[self.range.clone()]
    }
}

impl std::fmt::Debug for SharedBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SharedBytes({:?})", self.range)
    }
}

/// A copy of the data of a file or a stream, for the implementations of [`File`] and
/// [`crate::ByteStream`], or the error of a refused allocation (`docs/design/host-interface.md` 3.8).
pub fn copied(bytes: &[u8]) -> Result<Vec<u8>, HostError> {
    let mut copy = Vec::new();
    crate::alloc::fallible(|| copy.try_reserve_exact(bytes.len()))
        .map_err(|_| HostError::out_of_memory())?;
    copy.extend_from_slice(bytes);
    Ok(copy)
}

/// A directory being listed (returned by [`Fs::read_dir`]).
pub trait DirReader {
    /// The next entries, at most `max` of them (`max` is at least 1), so that a large directory
    /// is not read at once. An empty batch means the listing is over. The order is the OS's.
    fn next_batch(&mut self, max: usize) -> HostFuture<Vec<DirEntry>>;
}
