//! A file system in memory (`docs/design/wasm.md` 5.2; `docs/spec/web.md` 6.1): directories,
//! files, renaming and attributes, for an embedder to hand a runtime as its `Fs` (the browser
//! runtime's `host_set_with_fs`; the cases of `test-fs`, `docs/design/testing.md` 3.2). It does no
//! I/O, so it builds for every target.
//!
//! - Paths use `/` only. A relative path is joined to the working directory, which starts at `/`;
//!   `.` and `..` are resolved by name (there are no symbolic links). The tree starts with the
//!   root `/` alone.
//! - A [`MemoryFs`] is a handle: its clones share one tree, so the embedder keeps one to put the
//!   initial files in and read the results back, and every isolate of the run gets a clone. The
//!   tree is dropped with its last handle, so making a new one per run is cheap.
//! - An open file holds its contents: removing or renaming the path does not affect it, as on
//!   Unix.
//! - Times come from the clock of the tree, in nanoseconds since the UNIX epoch: creating a path
//!   sets its three times, and writing to a file or changing its length sets its modification
//!   time. Reading does not set the access time. A directory keeps the times it was created with.
//!   `set_times` sets any of the three, the creation time included.
//! - The read-only attribute refuses writing to a file. A directory records it but stays
//!   writable. There are no permission bits, owners or file numbers.
//! - Each operation completes at once (its `HostFuture` is ready).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::{
    DirEntry, DirReader, File, FileLock, FileTimes, FileType, Fs, HostError, HostErrorKind,
    HostFuture, Metadata, OpenOptions, SeekFrom, copied, no_creation_permissions, ready, same_file,
};

/// What a path names: its kind, a file's bytes and the attributes.
struct Data {
    /// `File` or `Dir`.
    kind: FileType,
    /// The contents of a file (empty for a directory).
    bytes: Vec<u8>,
    accessed: i64,
    modified: i64,
    created: i64,
    readonly: bool,
    locked: Locked,
}

/// Who has the lock of a file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Locked {
    /// This many share it (0: it is free).
    Shared(usize),
    Alone,
}

/// A path's data, shared with the files opened on it.
type Node = Arc<Mutex<Data>>;

/// The clock of a tree: the current time in nanoseconds since the UNIX epoch.
type TimeSource = Arc<dyn Fn() -> i64 + Send + Sync>;

struct State {
    /// Every path (absolute, normalized; the root is `/`) and what it names.
    nodes: BTreeMap<String, Node>,
    /// The working directory a relative path is joined to (absolute, normalized).
    cwd: String,
    clock: TimeSource,
}

/// A file system in memory (the module's documentation). Cloning gives another handle on the same
/// tree.
#[derive(Clone)]
pub struct MemoryFs(Arc<Mutex<State>>);

/// Locks `m`; a panic while it was held leaves data that is still whole, so it is used as it is.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn err(kind: HostErrorKind, what: &str) -> HostError {
    HostError::new(kind, what.to_string())
}

fn not_found() -> HostError {
    err(HostErrorKind::NotFound, "no such file or directory")
}

fn not_a_directory() -> HostError {
    err(HostErrorKind::Other, "not a directory")
}

/// The name of `path` inside its parent.
fn file_name(path: &str) -> &str {
    &path[path.rfind('/').expect("an absolute path") + 1..]
}

/// The parent directory of the absolute, normalized `path` (the root is its own parent).
fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

/// Whether `path` is `dir` or inside it.
fn is_within(path: &str, dir: &str) -> bool {
    dir == "/"
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl MemoryFs {
    /// An empty tree (the root alone) whose times come from `clock` (nanoseconds since the UNIX
    /// epoch; the browser runtime's `memory_fs` gives the wall clock).
    pub fn with_clock(clock: impl Fn() -> i64 + Send + Sync + 'static) -> MemoryFs {
        let clock: TimeSource = Arc::new(clock);
        let root = Self::node(FileType::Dir, clock());
        MemoryFs(Arc::new(Mutex::new(State {
            nodes: BTreeMap::from([("/".to_string(), root)]),
            cwd: "/".to_string(),
            clock,
        })))
    }

    fn node(kind: FileType, now: i64) -> Node {
        Arc::new(Mutex::new(Data {
            kind,
            bytes: Vec::new(),
            accessed: now,
            modified: now,
            created: now,
            readonly: false,
            locked: Locked::Shared(0),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0)
    }

    /// `path` made absolute (joined to the working directory) and normalized.
    pub fn resolve(&self, path: &str) -> Result<String, HostError> {
        if path.is_empty() {
            return Err(err(HostErrorKind::NotFound, "empty path"));
        }
        let joined = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("{}/{path}", self.state().cwd)
        };
        let mut parts: Vec<&str> = Vec::new();
        for p in joined.split('/') {
            match p {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                p => parts.push(p),
            }
        }
        Ok(format!("/{}", parts.join("/")))
    }

    /// The working directory (absolute). It may have been removed since it was set.
    pub fn current_dir(&self) -> String {
        self.state().cwd.clone()
    }

    /// Sets the working directory, which must be a directory. The browser's `Os` of every isolate
    /// reports `/` as the working directory, so a tree handed to its `host_set_with_fs` keeps it
    /// at `/`; moving it is for an embedder that builds its own `HostSet`s with an `Os`
    /// that reports the same.
    pub fn set_current_dir(&self, path: &str) -> Result<(), HostError> {
        let path = self.resolve(path)?;
        match self.kind(&path) {
            Some(FileType::Dir) => {
                self.state().cwd = path;
                Ok(())
            }
            Some(_) => Err(not_a_directory()),
            None => Err(not_found()),
        }
    }

    /// Whether `path` names a directory.
    pub fn is_dir(&self, path: &str) -> bool {
        self.resolve(path)
            .is_ok_and(|p| self.kind(&p) == Some(FileType::Dir))
    }

    /// Creates the directory `path` and its missing parents; an existing directory is not an
    /// error (for the embedder's initial tree).
    pub fn create_dir_all(&self, path: &str) -> Result<(), HostError> {
        self.create_dir(path, true)
    }

    /// Writes `bytes` as the whole contents of the file `path`, creating it and its missing parent
    /// directories (for the embedder's initial files).
    pub fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        let path = self.resolve(path)?;
        self.create_dir(parent(&path), true)?;
        let mut file = self.open(&path, OpenOptions::create())?;
        poll_now(file.write(bytes))
    }

    /// The whole contents of the file `path` (for the embedder to read the results back).
    pub fn read_file(&self, path: &str) -> Result<Vec<u8>, HostError> {
        let mut file = self.open(path, OpenOptions::read())?;
        poll_now(file.read(usize::MAX))
    }

    /// The files under the directory `dir` and its subdirectories, as paths relative to `dir`
    /// with `/` between the parts, in the order of their paths (for an embedder that reads a tree
    /// of sources, such as the compiler of the Playground). A missing `dir` has none.
    pub fn files_under(&self, dir: &str) -> Result<Vec<String>, HostError> {
        let dir = self.resolve(dir)?;
        let prefix = if dir == "/" {
            "/".to_string()
        } else {
            format!("{dir}/")
        };
        let state = self.state();
        Ok(state
            .nodes
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .filter(|(_, n)| lock(n).kind == FileType::File)
            .map(|(k, _)| k[prefix.len()..].to_string())
            .collect())
    }

    /// The node at the absolute, normalized `path`.
    fn get(&self, path: &str) -> Option<Node> {
        self.state().nodes.get(path).cloned()
    }

    /// The kind of the absolute, normalized `path`.
    fn kind(&self, path: &str) -> Option<FileType> {
        Self::kind_in(&self.state(), path)
    }

    /// The kind of the absolute, normalized `path` in the locked `state`.
    fn kind_in(state: &State, path: &str) -> Option<FileType> {
        state.nodes.get(path).map(|n| lock(n).kind)
    }

    /// Checks that the parent of the absolute, normalized `path` is a directory.
    fn check_parent(state: &State, path: &str) -> Result<(), HostError> {
        match Self::kind_in(state, parent(path)) {
            Some(FileType::Dir) => Ok(()),
            Some(_) => Err(not_a_directory()),
            None => Err(not_found()),
        }
    }

    /// The paths directly inside the absolute, normalized `dir`, in the order of their names.
    fn children(state: &State, dir: &str) -> Vec<String> {
        let prefix = if dir == "/" {
            "/".to_string()
        } else {
            format!("{dir}/")
        };
        state
            .nodes
            .range(prefix.clone()..)
            .map(|(k, _)| k)
            .take_while(|k| k.starts_with(&prefix))
            .filter(|k| k.len() > prefix.len() && !k[prefix.len()..].contains('/'))
            .cloned()
            .collect()
    }

    fn metadata_of(node: &Node) -> Metadata {
        let d = lock(node);
        Metadata {
            file_type: d.kind,
            len: d.bytes.len() as u64,
            modified: Some(d.modified),
            accessed: Some(d.accessed),
            created: Some(d.created),
            readonly: d.readonly,
            permissions: None,
            status_changed: None,
            identity: None,
            owner: None,
        }
    }

    fn metadata(&self, path: &str) -> Result<Metadata, HostError> {
        let path = self.resolve(path)?;
        self.get(&path)
            .map(|n| Self::metadata_of(&n))
            .ok_or_else(not_found)
    }

    fn create_dir(&self, path: &str, recursive: bool) -> Result<(), HostError> {
        let path = self.resolve(path)?;
        let mut state = self.state();
        match Self::kind_in(&state, &path) {
            Some(FileType::Dir) if recursive => return Ok(()),
            Some(_) => return Err(err(HostErrorKind::AlreadyExists, "file exists")),
            None => {}
        }
        // The missing directories, the deepest first
        let mut missing = vec![path];
        if recursive {
            while let Some(p) = missing.last().map(|p| parent(p).to_string()) {
                if Self::kind_in(&state, &p).is_some() {
                    break;
                }
                missing.push(p);
            }
        }
        Self::check_parent(&state, missing.last().expect("the path itself"))?;
        let now = (state.clock)();
        for p in missing.into_iter().rev() {
            state.nodes.insert(p, Self::node(FileType::Dir, now));
        }
        Ok(())
    }

    fn remove(&self, path: &str, dir: bool) -> Result<(), HostError> {
        let path = self.resolve(path)?;
        let mut state = self.state();
        let kind = match state.nodes.get(&path) {
            None => return Err(not_found()),
            Some(n) => lock(n).kind,
        };
        match kind {
            FileType::Dir if !dir => return Err(err(HostErrorKind::IsDirectory, "is a directory")),
            FileType::Dir if !Self::children(&state, &path).is_empty() => {
                return Err(err(HostErrorKind::Other, "directory not empty"));
            }
            FileType::Dir if path == "/" => return Err(err(HostErrorKind::Other, "resource busy")),
            FileType::Dir => {}
            _ if dir => return Err(not_a_directory()),
            _ => {}
        }
        state.nodes.remove(&path);
        Ok(())
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), HostError> {
        let from = self.resolve(from)?;
        let to = self.resolve(to)?;
        let mut state = self.state();
        let Some(kind) = Self::kind_in(&state, &from) else {
            return Err(not_found());
        };
        Self::check_parent(&state, &to)?;
        if from == to {
            return Ok(());
        }
        let target = state.nodes.get(&to).map(|n| lock(n).kind);
        match (kind, target) {
            (_, None) => {}
            (FileType::Dir, Some(FileType::Dir)) if Self::children(&state, &to).is_empty() => {}
            (FileType::Dir, Some(FileType::Dir)) => {
                return Err(err(HostErrorKind::Other, "directory not empty"));
            }
            (FileType::Dir, Some(_)) => return Err(not_a_directory()),
            (_, Some(FileType::Dir)) => {
                return Err(err(HostErrorKind::IsDirectory, "is a directory"));
            }
            (_, Some(_)) => {}
        }
        if is_within(&to, &from) {
            return Err(err(HostErrorKind::Other, "invalid argument"));
        }
        let moved: Vec<String> = state
            .nodes
            .range(from.clone()..)
            .map(|(k, _)| k)
            .take_while(|k| k.starts_with(&from))
            .filter(|k| is_within(k, &from))
            .cloned()
            .collect();
        state.nodes.remove(&to);
        for k in moved {
            let node = state.nodes.remove(&k).expect("listed above");
            state
                .nodes
                .insert(format!("{to}{}", &k[from.len()..]), node);
        }
        Ok(())
    }

    /// The file `path` checked, and created, as opening it with `options` does.
    fn node_to_open(&self, path: &str, options: OpenOptions) -> Result<Node, HostError> {
        if options.permissions.is_some() {
            return Err(no_creation_permissions());
        }
        let path = self.resolve(path)?;
        let writes = options.write || options.append;
        let mut state = self.state();
        let node = match state.nodes.get(&path).cloned() {
            Some(node) => {
                let d = lock(&node);
                if d.kind == FileType::Dir {
                    return Err(err(HostErrorKind::IsDirectory, "is a directory"));
                }
                if options.create_new {
                    return Err(err(HostErrorKind::AlreadyExists, "file exists"));
                }
                if d.readonly && writes {
                    return Err(err(HostErrorKind::PermissionDenied, "permission denied"));
                }
                drop(d);
                node
            }
            None if writes && (options.create || options.create_new) => {
                Self::check_parent(&state, &path)?;
                let node = Self::node(FileType::File, (state.clock)());
                state.nodes.insert(path, Arc::clone(&node));
                node
            }
            None => return Err(not_found()),
        };
        Ok(node)
    }

    fn open(&self, path: &str, options: OpenOptions) -> Result<Box<dyn File>, HostError> {
        let node = self.node_to_open(path, options)?;
        let writes = options.write || options.append;
        let clock = Arc::clone(&self.state().clock);
        if options.truncate && writes {
            let now = clock();
            let mut d = lock(&node);
            d.bytes.clear();
            d.modified = now;
        }
        Ok(Box::new(MemoryFile {
            node,
            clock,
            pos: 0,
            read: options.read,
            write: writes,
            append: options.append,
        }))
    }

    fn try_lock(&self, path: &str, shared: bool) -> Result<Option<MemoryLock>, HostError> {
        // One who shares the lock need not be able to write to a file that exists
        let exists = self.metadata(path).is_ok();
        let options = OpenOptions {
            read: true,
            write: !(shared && exists),
            create: true,
            ..OpenOptions::default()
        };
        let node = self.node_to_open(path, options)?;
        let mut d = lock(&node);
        d.locked = match d.locked {
            Locked::Shared(n) if shared => Locked::Shared(n + 1),
            Locked::Shared(0) => Locked::Alone,
            _ => return Ok(None),
        };
        drop(d);
        Ok(Some(MemoryLock(node)))
    }

    fn read_dir(&self, path: &str) -> Result<Box<dyn DirReader>, HostError> {
        let path = self.resolve(path)?;
        match self.kind(&path) {
            Some(FileType::Dir) => {}
            Some(_) => return Err(not_a_directory()),
            None => return Err(not_found()),
        }
        let state = self.state();
        let entries = Self::children(&state, &path)
            .into_iter()
            .map(|c| DirEntry {
                file_type: lock(&state.nodes[&c]).kind,
                name: file_name(&c).to_string(),
            })
            .collect();
        Ok(Box::new(MemoryDirReader(entries)))
    }

    fn copy(&self, from: &str, to: &str) -> Result<u64, HostError> {
        let bytes = self.read_file(from)?;
        // There are no links, so only the same path names the same file
        if self.resolve(from)? == self.resolve(to)? {
            return Err(same_file());
        }
        let readonly = self.metadata(from)?.readonly;
        let mut dst = self.open(to, OpenOptions::create())?;
        poll_now(dst.write(&bytes))?;
        drop(dst);
        // As `std::fs::copy`, the copy gets the attribute of the source
        self.set_readonly(to, readonly)?;
        Ok(bytes.len() as u64)
    }

    fn set_times(&self, path: &str, times: FileTimes) -> Result<(), HostError> {
        let path = self.resolve(path)?;
        let node = self.get(&path).ok_or_else(not_found)?;
        let mut d = lock(&node);
        d.accessed = times.accessed.unwrap_or(d.accessed);
        d.modified = times.modified.unwrap_or(d.modified);
        d.created = times.created.unwrap_or(d.created);
        Ok(())
    }

    fn set_readonly(&self, path: &str, readonly: bool) -> Result<(), HostError> {
        let path = self.resolve(path)?;
        let node = self.get(&path).ok_or_else(not_found)?;
        lock(&node).readonly = readonly;
        Ok(())
    }

    fn canonicalize(&self, path: &str) -> Result<String, HostError> {
        let path = self.resolve(path)?;
        match self.kind(&path) {
            Some(_) => Ok(path),
            None => Err(not_found()),
        }
    }
}

impl Fs for MemoryFs {
    fn open(&mut self, path: &str, options: OpenOptions) -> HostFuture<Box<dyn File>> {
        ready(MemoryFs::open(self, path, options))
    }

    fn metadata(&mut self, path: &str, _follow_links: bool) -> HostFuture<Metadata> {
        ready(MemoryFs::metadata(self, path))
    }

    fn read_dir(&mut self, path: &str) -> HostFuture<Box<dyn DirReader>> {
        ready(MemoryFs::read_dir(self, path))
    }

    fn create_dir(&mut self, path: &str, recursive: bool) -> HostFuture<()> {
        ready(MemoryFs::create_dir(self, path, recursive))
    }

    fn remove_dir(&mut self, path: &str) -> HostFuture<()> {
        ready(self.remove(path, true))
    }

    fn remove_file(&mut self, path: &str) -> HostFuture<()> {
        ready(self.remove(path, false))
    }

    fn rename(&mut self, from: &str, to: &str) -> HostFuture<()> {
        ready(MemoryFs::rename(self, from, to))
    }

    fn copy(&mut self, from: &str, to: &str) -> HostFuture<u64> {
        ready(MemoryFs::copy(self, from, to))
    }

    fn set_times(&mut self, path: &str, times: FileTimes) -> HostFuture<()> {
        ready(MemoryFs::set_times(self, path, times))
    }

    fn set_readonly(&mut self, path: &str, readonly: bool) -> HostFuture<()> {
        ready(MemoryFs::set_readonly(self, path, readonly))
    }

    fn canonicalize(&mut self, path: &str) -> HostFuture<String> {
        ready(MemoryFs::canonicalize(self, path))
    }

    fn read_link(&mut self, path: &str) -> HostFuture<String> {
        let r = self.resolve(path).and_then(|p| match self.kind(&p) {
            Some(_) => Err(err(HostErrorKind::Other, "not a symbolic link")),
            None => Err(not_found()),
        });
        ready(r)
    }

    fn try_lock(&mut self, path: &str, shared: bool) -> HostFuture<Option<Box<dyn FileLock>>> {
        let taken = MemoryFs::try_lock(self, path, shared);
        ready(taken.map(|l| l.map(|l| Box::new(l) as Box<dyn FileLock>)))
    }

    fn has_links(&self) -> bool {
        false
    }
}

/// The result of a `HostFuture` of the memory file system, which is always complete.
fn poll_now<T>(mut f: HostFuture<T>) -> Result<T, HostError> {
    use std::task::{Context, Poll, Waker};
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(r) => r,
        Poll::Pending => unreachable!("the memory file system completes at once"),
    }
}

/// A file opened on a [`MemoryFs`]: it holds the contents, which outlive the path.
struct MemoryFile {
    node: Node,
    clock: TimeSource,
    pos: u64,
    read: bool,
    write: bool,
    append: bool,
}

/// The lock of a file of a [`MemoryFs`].
struct MemoryLock(Node);

impl FileLock for MemoryLock {}

impl Drop for MemoryLock {
    fn drop(&mut self) {
        let mut d = lock(&self.0);
        d.locked = match d.locked {
            Locked::Shared(n) => Locked::Shared(n.saturating_sub(1)),
            Locked::Alone => Locked::Shared(0),
        };
    }
}

/// Extends `bytes` with zeros to `len` bytes (when shorter), or leaves them as they are: a length
/// the memory cannot hold is the error `OutOfMemory`, not the end of the process (a program chooses
/// it, with a seek or a size; `docs/design/host-interface.md` 3.8).
fn grow(bytes: &mut Vec<u8>, len: usize) -> Result<(), HostError> {
    if let Some(more) = len.checked_sub(bytes.len()) {
        crate::alloc::fallible(|| bytes.try_reserve_exact(more))
            .map_err(|_| HostError::out_of_memory())?;
        bytes.resize(len, 0);
    }
    Ok(())
}

fn bad_descriptor() -> HostError {
    err(HostErrorKind::Other, "bad file descriptor")
}

impl File for MemoryFile {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        if !self.read {
            return ready(Err(bad_descriptor()));
        }
        let d = lock(&self.node);
        let len = d.bytes.len();
        let start = usize::try_from(self.pos).unwrap_or(usize::MAX).min(len);
        let end = start.saturating_add(max).min(len);
        let read = copied(&d.bytes[start..end]);
        if read.is_ok() {
            // Past the end the position stays where it is
            self.pos += (end - start) as u64;
        }
        ready(read)
    }

    fn write(&mut self, bytes: &[u8]) -> HostFuture<()> {
        if !self.write {
            return ready(Err(bad_descriptor()));
        }
        if bytes.is_empty() {
            // A write of nothing neither extends the file nor sets its time, as on Unix
            return ready(Ok(()));
        }
        let now = (self.clock)();
        let mut d = lock(&self.node);
        // The position moves only when the bytes are written
        let pos = if self.append {
            d.bytes.len() as u64
        } else {
            self.pos
        };
        let Some(end) = usize::try_from(pos)
            .ok()
            .and_then(|start| start.checked_add(bytes.len()))
        else {
            return ready(Err(err(HostErrorKind::Other, "file too large")));
        };
        let start = end - bytes.len();
        if let Err(e) = grow(&mut d.bytes, end) {
            return ready(Err(e));
        }
        d.bytes[start..end].copy_from_slice(bytes);
        d.modified = now;
        self.pos = end as u64;
        ready(Ok(()))
    }

    fn seek(&mut self, pos: SeekFrom) -> HostFuture<u64> {
        let len = i128::from(lock(&self.node).bytes.len() as u64);
        let new = match pos {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::End(d) => len + i128::from(d),
            SeekFrom::Current(d) => i128::from(self.pos) + i128::from(d),
        };
        match u64::try_from(new) {
            Ok(new) => {
                self.pos = new;
                ready(Ok(new))
            }
            Err(_) => ready(Err(err(HostErrorKind::Other, "invalid seek"))),
        }
    }

    fn set_len(&mut self, len: u64) -> HostFuture<()> {
        if !self.write {
            return ready(Err(err(HostErrorKind::Other, "invalid argument")));
        }
        let Ok(len) = usize::try_from(len) else {
            return ready(Err(err(HostErrorKind::Other, "file too large")));
        };
        let now = (self.clock)();
        let mut d = lock(&self.node);
        if let Err(e) = grow(&mut d.bytes, len) {
            return ready(Err(e));
        }
        d.bytes.truncate(len);
        d.modified = now;
        ready(Ok(()))
    }

    fn flush(&mut self) -> HostFuture<()> {
        ready(Ok(()))
    }

    fn sync(&mut self) -> HostFuture<()> {
        ready(Ok(()))
    }

    fn metadata(&mut self) -> HostFuture<Metadata> {
        ready(Ok(MemoryFs::metadata_of(&self.node)))
    }
}

/// A listing of a [`MemoryFs`] directory, taken when it started.
struct MemoryDirReader(Vec<DirEntry>);

impl DirReader for MemoryDirReader {
    fn next_batch(&mut self, max: usize) -> HostFuture<Vec<DirEntry>> {
        let n = max.min(self.0.len());
        ready(Ok(self.0.drain(..n).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};

    /// A tree whose clock reads `time` (in nanoseconds), and the `Fs` on it.
    fn tree(time: &Arc<AtomicI64>) -> (MemoryFs, Box<dyn Fs>) {
        let time = Arc::clone(time);
        let mem = MemoryFs::with_clock(move || time.load(Ordering::Relaxed));
        (mem.clone(), Box::new(mem))
    }

    fn kind_of<T>(r: Result<T, HostError>) -> Option<HostErrorKind> {
        r.err().map(|e| e.kind)
    }

    fn names(fs: &mut dyn Fs, path: &str) -> Vec<(String, FileType)> {
        let mut reader = poll_now(fs.read_dir(path)).unwrap();
        let mut out = Vec::new();
        loop {
            let batch = poll_now(reader.next_batch(2)).unwrap();
            if batch.is_empty() {
                return out;
            }
            out.extend(batch.into_iter().map(|e| (e.name, e.file_type)));
        }
    }

    // Relative paths join the working directory (`/` at first); `..` and `.` resolve by name.
    #[test]
    fn paths_resolve_against_the_working_directory() {
        let mem = MemoryFs::with_clock(|| 0);
        assert_eq!(mem.resolve("a/./b/../c").unwrap(), "/a/c");
        mem.create_dir_all("/w").unwrap();
        mem.set_current_dir("w").unwrap();
        assert_eq!(mem.resolve("x").unwrap(), "/w/x");
        assert_eq!(mem.resolve("/../x").unwrap(), "/x");
        assert_eq!(kind_of(mem.resolve("")), Some(HostErrorKind::NotFound));
    }

    // `files_under` lists the files of a directory and its subdirectories relative to it, in the
    // order of their paths, without the directories or the files of a sibling with a longer name.
    #[test]
    fn files_under_lists_the_files_of_a_tree() {
        let mem = MemoryFs::with_clock(|| 0);
        mem.write_file("/main.pas", b"").unwrap();
        mem.write_file("/src/App/Greet.pas", b"").unwrap();
        mem.write_file("/src/A.pas", b"").unwrap();
        mem.write_file("/srcx/B.pas", b"").unwrap();
        mem.create_dir_all("/src/Empty").unwrap();
        assert_eq!(mem.files_under("src").unwrap(), ["A.pas", "App/Greet.pas"]);
        assert_eq!(
            mem.files_under("/").unwrap(),
            ["main.pas", "src/A.pas", "src/App/Greet.pas", "srcx/B.pas"]
        );
        assert!(mem.files_under("missing").unwrap().is_empty());
    }

    // A file is created, written, read back, extended, cut and appended to through the handles
    // `Fs::open` returns, and the embedder reads what was written.
    #[test]
    fn files_are_written_and_read() {
        let time = Arc::new(AtomicI64::new(1));
        let (mem, mut fs) = tree(&time);
        let mut f = poll_now(fs.open("/a.txt", OpenOptions::create())).unwrap();
        poll_now(f.write(b"hello")).unwrap();
        assert_eq!(poll_now(f.seek(SeekFrom::Start(7))).unwrap(), 7);
        poll_now(f.write(b"!")).unwrap();
        drop(f);
        assert_eq!(mem.read_file("/a.txt").unwrap(), b"hello\0\0!");

        let options = OpenOptions {
            read: true,
            write: true,
            ..OpenOptions::default()
        };
        let mut f = poll_now(fs.open("a.txt", options)).unwrap();
        assert_eq!(poll_now(f.read(3)).unwrap(), b"hel");
        assert_eq!(poll_now(f.seek(SeekFrom::End(-1))).unwrap(), 7);
        assert_eq!(poll_now(f.read(10)).unwrap(), b"!");
        assert_eq!(poll_now(f.read(10)).unwrap(), b"");
        poll_now(f.set_len(2)).unwrap();
        assert_eq!(poll_now(f.metadata()).unwrap().len, 2);
        assert_eq!(
            kind_of(poll_now(f.seek(SeekFrom::Current(-100)))),
            Some(HostErrorKind::Other)
        );

        let append = OpenOptions {
            append: true,
            ..OpenOptions::default()
        };
        let mut f = poll_now(fs.open("/a.txt", append)).unwrap();
        poll_now(f.write(b"y!")).unwrap();
        assert_eq!(kind_of(poll_now(f.read(1))), Some(HostErrorKind::Other));
        assert_eq!(mem.read_file("/a.txt").unwrap(), b"hey!");
        assert_eq!(poll_now(fs.copy("/a.txt", "/b.txt")).unwrap(), 4);
        assert_eq!(mem.read_file("/b.txt").unwrap(), b"hey!");
    }

    // A read or an empty write past the end leaves the file and the position as they are, so the
    // next write goes where the seek put it and the gap reads as zeros.
    #[test]
    fn reading_past_the_end_keeps_the_position() {
        let (mem, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        mem.write_file("/f", b"ab").unwrap();
        let options = OpenOptions {
            read: true,
            write: true,
            ..OpenOptions::default()
        };
        let mut f = poll_now(fs.open("/f", options)).unwrap();
        assert_eq!(poll_now(f.seek(SeekFrom::Start(4))).unwrap(), 4);
        assert_eq!(poll_now(f.read(10)).unwrap(), b"");
        poll_now(f.write(b"")).unwrap();
        assert_eq!(poll_now(f.metadata()).unwrap().len, 2);
        poll_now(f.write(b"z")).unwrap();
        assert_eq!(mem.read_file("/f").unwrap(), b"ab\0\0z");
    }

    // A size the memory cannot hold, from a far seek or `set_len`, is an error of the call rather
    // than the abort of a refused allocation.
    #[test]
    fn huge_sizes_are_errors() {
        let (mem, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        let mut f = poll_now(fs.open("/f", OpenOptions::create())).unwrap();
        poll_now(f.seek(SeekFrom::Start(1 << 62))).unwrap();
        assert_eq!(
            kind_of(poll_now(f.write(b"x"))),
            Some(HostErrorKind::OutOfMemory)
        );
        assert_eq!(
            kind_of(poll_now(f.set_len(1 << 62))),
            Some(HostErrorKind::OutOfMemory)
        );
        assert_eq!(mem.read_file("/f").unwrap(), b"");
    }

    // A copy gets the read-only attribute of its source, as `std::fs::copy` gives the permissions.
    #[test]
    fn copying_keeps_the_read_only_attribute() {
        let (mem, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        mem.write_file("/f", b"x").unwrap();
        poll_now(fs.set_readonly("/f", true)).unwrap();
        poll_now(fs.copy("/f", "/g")).unwrap();
        assert!(poll_now(fs.metadata("/g", true)).unwrap().readonly);
        assert_eq!(mem.read_file("/g").unwrap(), b"x");
    }

    // The embedder's files, with their parents, are seen through `Fs`, and the opening options
    // refuse what they should.
    #[test]
    fn opening_follows_the_options() {
        let (mem, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        mem.write_file("/data/in.txt", b"seed").unwrap();
        assert!(mem.is_dir("/data"));
        let mut f = poll_now(fs.open("/data/in.txt", OpenOptions::read())).unwrap();
        assert_eq!(poll_now(f.read(100)).unwrap(), b"seed");
        assert_eq!(kind_of(poll_now(f.write(b"x"))), Some(HostErrorKind::Other));

        let with_permissions = OpenOptions {
            write: true,
            create_new: true,
            permissions: Some(0o600),
            ..OpenOptions::default()
        };
        assert_eq!(
            kind_of(poll_now(fs.open("/secret", with_permissions))),
            Some(HostErrorKind::Unsupported)
        );
        assert_eq!(
            kind_of(poll_now(fs.create_dir_with_permissions("/secret", 0o700))),
            Some(HostErrorKind::Unsupported)
        );
        assert_eq!(
            kind_of(poll_now(fs.metadata("/secret", true))),
            Some(HostErrorKind::NotFound)
        );
        let create_new = OpenOptions {
            write: true,
            create_new: true,
            ..OpenOptions::default()
        };
        for (idx, (path, options, kind)) in [
            ("/data/in.txt", create_new, HostErrorKind::AlreadyExists),
            ("/data", OpenOptions::read(), HostErrorKind::IsDirectory),
            ("/missing.txt", OpenOptions::read(), HostErrorKind::NotFound),
            (
                "/no/dir/x.txt",
                OpenOptions::create(),
                HostErrorKind::NotFound,
            ),
            (
                "/data/in.txt/x",
                OpenOptions::create(),
                HostErrorKind::Other,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                kind_of(poll_now(fs.open(path, options))),
                Some(kind),
                "{idx}"
            );
        }

        poll_now(fs.set_readonly("/data/in.txt", true)).unwrap();
        assert_eq!(
            kind_of(poll_now(fs.open("/data/in.txt", OpenOptions::create()))),
            Some(HostErrorKind::PermissionDenied)
        );
        assert!(
            poll_now(fs.metadata("/data/in.txt", true))
                .unwrap()
                .readonly
        );
        poll_now(fs.set_readonly("/data/in.txt", false)).unwrap();
        poll_now(fs.open("/data/in.txt", OpenOptions::create())).unwrap();
        assert_eq!(mem.read_file("/data/in.txt").unwrap(), b"");
    }

    // Directories nest, list their entries in the order of the names, and are removed only when
    // empty; files and directories are each removed by their own operation.
    #[test]
    fn directories_are_made_listed_and_removed() {
        let (mem, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        poll_now(fs.create_dir("/a/b/c", true)).unwrap();
        poll_now(fs.create_dir("/a/b/c", true)).unwrap();
        assert_eq!(
            kind_of(poll_now(fs.create_dir("/a/b", false))),
            Some(HostErrorKind::AlreadyExists)
        );
        assert_eq!(
            kind_of(poll_now(fs.create_dir("/x/y", false))),
            Some(HostErrorKind::NotFound)
        );
        mem.write_file("/a/z.txt", b"").unwrap();
        mem.write_file("/a-b", b"").unwrap();
        mem.write_file("/a/b.txt", b"").unwrap();
        assert_eq!(
            names(fs.as_mut(), "/a"),
            [
                ("b".to_string(), FileType::Dir),
                ("b.txt".to_string(), FileType::File),
                ("z.txt".to_string(), FileType::File)
            ]
        );
        assert_eq!(
            names(fs.as_mut(), "/"),
            [
                ("a".to_string(), FileType::Dir),
                ("a-b".to_string(), FileType::File)
            ]
        );
        assert_eq!(
            kind_of(poll_now(fs.read_dir("/a/z.txt"))),
            Some(HostErrorKind::Other)
        );
        assert_eq!(
            kind_of(poll_now(fs.read_dir("/nope"))),
            Some(HostErrorKind::NotFound)
        );

        for (idx, (r, kind)) in [
            (poll_now(fs.remove_dir("/a/b")), HostErrorKind::Other),
            (poll_now(fs.remove_dir("/a/z.txt")), HostErrorKind::Other),
            (poll_now(fs.remove_file("/a")), HostErrorKind::IsDirectory),
            (poll_now(fs.remove_file("/a/q")), HostErrorKind::NotFound),
            (poll_now(fs.remove_dir("/")), HostErrorKind::Other),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(kind_of(r), Some(kind), "{idx}");
        }
        poll_now(fs.remove_dir("/a/b/c")).unwrap();
        poll_now(fs.remove_file("/a/z.txt")).unwrap();
        assert_eq!(
            names(fs.as_mut(), "/a"),
            [
                ("b".to_string(), FileType::Dir),
                ("b.txt".to_string(), FileType::File)
            ]
        );
    }

    // Renaming moves a directory with everything in it, replaces a file or an empty directory,
    // and refuses to move a directory into itself; an open file keeps its contents.
    #[test]
    fn renaming_moves_trees() {
        let (mem, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        mem.write_file("/a/b/c.txt", b"c").unwrap();
        mem.write_file("/ab.txt", b"ab").unwrap();
        // Sorts between `/a` and `/a/…`
        mem.write_file("/a-b", b"sibling").unwrap();
        let mut open = poll_now(fs.open("/a/b/c.txt", OpenOptions::read())).unwrap();
        poll_now(fs.rename("/a", "/z")).unwrap();
        assert!(!mem.is_dir("/a"));
        assert_eq!(mem.read_file("/z/b/c.txt").unwrap(), b"c");
        assert_eq!(mem.read_file("/ab.txt").unwrap(), b"ab");
        assert_eq!(mem.read_file("/a-b").unwrap(), b"sibling");
        assert_eq!(
            kind_of(mem.read_file("/z-b")),
            Some(HostErrorKind::NotFound)
        );
        assert_eq!(poll_now(open.read(10)).unwrap(), b"c");

        poll_now(fs.rename("/ab.txt", "/z/b/c.txt")).unwrap();
        assert_eq!(mem.read_file("/z/b/c.txt").unwrap(), b"ab");
        mem.create_dir_all("/empty").unwrap();
        poll_now(fs.rename("/z", "/empty")).unwrap();
        assert_eq!(mem.read_file("/empty/b/c.txt").unwrap(), b"ab");

        mem.write_file("/f", b"").unwrap();
        for (idx, (from, to, kind)) in [
            ("/nope", "/x", HostErrorKind::NotFound),
            ("/f", "/nope/x", HostErrorKind::NotFound),
            ("/empty", "/empty/b/x", HostErrorKind::Other),
            ("/f", "/empty", HostErrorKind::IsDirectory),
            ("/empty", "/f", HostErrorKind::Other),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(kind_of(poll_now(fs.rename(from, to))), Some(kind), "{idx}");
        }
        poll_now(fs.remove_file("/empty/b/c.txt")).unwrap();
        assert_eq!(poll_now(open.read(10)).unwrap(), b"");
    }

    // The attributes: the kind, the length and the times from the clock of the tree. Writing sets
    // the modification time, reading leaves the times, and `set_times` sets any of the three.
    #[test]
    fn attributes_follow_the_clock() {
        let time = Arc::new(AtomicI64::new(100));
        let (mem, mut fs) = tree(&time);
        mem.write_file("/f", b"abc").unwrap();
        let m = poll_now(fs.metadata("/f", true)).unwrap();
        assert_eq!(
            m,
            Metadata {
                file_type: FileType::File,
                len: 3,
                modified: Some(100),
                accessed: Some(100),
                created: Some(100),
                readonly: false,
                permissions: None,
                status_changed: None,
                identity: None,
                owner: None,
            }
        );
        time.store(200, Ordering::Relaxed);
        mem.read_file("/f").unwrap();
        assert_eq!(
            poll_now(fs.metadata("/f", false)).unwrap().modified,
            Some(100)
        );
        let append = OpenOptions {
            append: true,
            ..OpenOptions::default()
        };
        poll_now(poll_now(fs.open("/f", append)).unwrap().write(b"d")).unwrap();
        let m = poll_now(fs.metadata("/f", true)).unwrap();
        assert_eq!((m.len, m.modified, m.created), (4, Some(200), Some(100)));

        let times = FileTimes {
            accessed: Some(5),
            modified: None,
            created: Some(7),
        };
        poll_now(fs.set_times("/f", times)).unwrap();
        let m = poll_now(fs.metadata("/f", true)).unwrap();
        assert_eq!(
            (m.accessed, m.modified, m.created),
            (Some(5), Some(200), Some(7))
        );
        poll_now(fs.create_dir("/d", false)).unwrap();
        let m = poll_now(fs.metadata("/d", true)).unwrap();
        assert_eq!((m.file_type, m.created), (FileType::Dir, Some(200)));
        assert!(!Fs::is_native_os(&mem));
    }

    // Every handle of a tree sees its locks. Not a case in Pascal: the other isolates of a case, which
    // would have the other handles, have no file system.
    #[test]
    fn handles_of_a_tree_share_its_locks() {
        let (mut a, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        let alone = poll_now(Fs::try_lock(&mut a, "l", false)).expect("locks");
        assert!(alone.is_some());
        let taken = |fs: &mut Box<dyn Fs>, shared| {
            poll_now(fs.try_lock("l", shared)).expect("locks").is_some()
        };
        assert!(!taken(&mut fs, false));
        assert!(!taken(&mut fs, true));
        drop(alone);
        assert!(taken(&mut fs, false));
    }

    // A path that does not exist is `NotFound` for every operation that needs it.
    #[test]
    fn missing_paths_are_not_found() {
        let (_, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        let missing = "/no/such";
        for (idx, kind) in [
            kind_of(poll_now(fs.metadata(missing, true))),
            kind_of(poll_now(fs.set_times(missing, FileTimes::default()))),
            kind_of(poll_now(fs.set_readonly(missing, true))),
            kind_of(poll_now(fs.canonicalize(missing))),
            kind_of(poll_now(fs.read_link(missing))),
            kind_of(poll_now(fs.copy(missing, "/x"))),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(kind, Some(HostErrorKind::NotFound), "{idx}");
        }
    }

    // `canonicalize` resolves `.` and `..` of a path that exists; there are no symbolic links.
    #[test]
    fn canonical_paths_and_no_links() {
        let (_, mut fs) = tree(&Arc::new(AtomicI64::new(0)));
        poll_now(fs.create_dir("/d", false)).unwrap();
        assert_eq!(poll_now(fs.canonicalize("/d/../d/.")).unwrap(), "/d");
        assert_eq!(
            kind_of(poll_now(fs.read_link("/d"))),
            Some(HostErrorKind::Other)
        );
    }
}
