//! The files of an extension (`CallCtx::files`; `docs/spec/extensions.md` 5.11): the operations of
//! the program's file system, which is the one the program installed (`TFileSystem.Install`) or
//! else the host's.
//!
//! The file system a program installs is Pascal's, so an operation is a task that runs Pascal: the
//! internal unit [`FILES_UNIT`] of the standard library, which the unit of the extension uses, gives
//! the isolate the routine that does them ([`Files::serve`]). An operation is put on the
//! [`Board`] of the isolate under a number, and the routine is called with that number: it takes
//! the [`Request`], and gives its outcome back there. In a shared library the function table `file`
//! of the runtime takes the place of all this, and does the same on the other side.

use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use puy_host::SeekFrom;

use crate::{PasError, PasRef, ReleaseQueue, Value};

/// The internal unit that does the operations. The unit of an extension that uses files uses it:
/// `#[pascal_module(unit = "…", files)]` writes that.
#[doc(hidden)]
pub const FILES_UNIT: &str = "System.FileSystem.Internal";

/// Whether the unit `source` uses files. The attributes generated it: a shared library takes no
/// other registration table (`shared::start`).
#[cfg(any(test, feature = "shared"))]
pub(crate) fn uses_files(source: &str) -> bool {
    // The attributes write it first
    source
        .split_once("\ninterface\n\nuses\n  ")
        .and_then(|(_, uses)| uses.strip_prefix(FILES_UNIT))
        .is_some_and(|rest| rest.starts_with([',', ';']))
}

/// The failure of an operation without the unit that does them.
const NOT_SERVED: &str = "the unit of an extension that uses files must say so: `files` in \
                          `#[pascal_module]`, or `uses System.FileSystem.Internal` in its declarations";

// ---- Operations ----

/// An operation. The numbers are those `System.FileSystem.Internal` tells them by.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOp {
    Open = 1,
    Read = 2,
    Write = 3,
    Seek = 4,
    Size = 5,
    SetSize = 6,
    Flush = 7,
    Close = 8,
    ReadAll = 9,
    WriteAll = 10,
    Info = 11,
    List = 12,
    CreateDir = 13,
    RemoveDir = 14,
    RemoveFile = 15,
    Rename = 16,
    Copy = 17,
    SetTime = 18,
    SetReadOnly = 19,
    Canonicalize = 20,
}

/// An operation and what it is given; what it does not use is empty.
#[doc(hidden)]
#[derive(Debug)]
pub struct Request {
    pub op: FileOp,
    pub file: Option<Rc<PasRef>>,
    pub path: String,
    /// The new path of `Rename` and `Copy`.
    pub dest: String,
    pub bytes: Vec<u8>,
    /// The mode, the count, the offset, the size, the flag or the kind of the time.
    pub number: i64,
    /// The origin of `Seek`, the time of `SetTime`.
    pub second: i64,
}

impl Request {
    pub fn new(op: FileOp) -> Request {
        Request {
            op,
            file: None,
            path: String::new(),
            dest: String::new(),
            bytes: Vec::new(),
            number: 0,
            second: 0,
        }
    }

    fn at(op: FileOp, path: &str) -> Request {
        Request {
            path: path.to_string(),
            ..Request::new(op)
        }
    }
}

// ---- The side of the VM ----

/// The operations of an isolate that go on, and the routine that does them.
#[cfg(not(feature = "shared"))]
#[derive(Default)]
pub(crate) struct Board {
    routine: std::cell::RefCell<Option<PasRef>>,
    operations: std::cell::RefCell<std::collections::BTreeMap<i64, Operation>>,
    /// The number of the last one.
    last: std::cell::Cell<i64>,
}

#[cfg(not(feature = "shared"))]
struct Operation {
    /// `None` once the routine took it.
    request: Option<Request>,
    file: Option<Rc<PasRef>>,
    outcome: Result<Value, PasError>,
}

#[cfg(not(feature = "shared"))]
impl Board {
    /// Lets go of everything: the references it has keep the queue it is in.
    pub(crate) fn clear(&self) {
        // Dropped after the borrows: that queues their references
        let routine = self.routine.take();
        let operations = self.operations.take();
        drop((routine, operations));
    }
}

/// The part for `System.FileSystem.Internal`. What an operation that was dropped asks or gives does
/// nothing: its task ends at its next wait.
#[cfg(not(feature = "shared"))]
#[doc(hidden)]
impl Files {
    /// `routine` does the operations from now on; `None`: nothing does.
    pub fn serve<S>(&self, routine: Option<crate::PasFn<S>>) {
        let old = self.queue.files.routine.replace(routine.map(|f| f.handle));
        drop(old);
    }

    /// The operation `id`, taken once.
    pub fn take(&self, id: i64) -> Option<Request> {
        let mut operations = self.queue.files.operations.borrow_mut();
        operations.get_mut(&id)?.request.take()
    }

    /// The file the operation `id` is on.
    pub fn file_of(&self, id: i64) -> Option<Rc<PasRef>> {
        let operations = self.queue.files.operations.borrow();
        operations.get(&id)?.file.clone()
    }

    /// The operation `id` gives `outcome`; bytes are added to those it gave before
    /// (`EOutOfMemory` when there is no memory for them).
    pub fn give(&self, id: i64, outcome: Result<Value, PasError>) -> Result<(), PasError> {
        let mut operations = self.queue.files.operations.borrow_mut();
        let Some(o) = operations.get_mut(&id) else {
            return Ok(());
        };
        let old = match (&mut o.outcome, outcome) {
            (Ok(Value::Bytes(all)), Ok(Value::Bytes(more))) if !all.is_empty() => {
                crate::copy::grow(all, more.len())?;
                all.extend_from_slice(&more);
                return Ok(());
            }
            (old, new) => std::mem::replace(old, new),
        };
        drop(operations);
        drop(old);
        Ok(())
    }
}

/// An operation that goes on: a task of the VM.
#[cfg(not(feature = "shared"))]
struct Work {
    call: crate::TaskCall,
    id: i64,
    queue: Rc<ReleaseQueue>,
}

#[cfg(not(feature = "shared"))]
impl Work {
    fn start(queue: &Rc<ReleaseQueue>, mut request: Request) -> Result<Work, PasError> {
        let board = &queue.files;
        let routine = board.routine.borrow();
        let routine = routine.as_ref().ok_or_else(not_served)?;
        let id = board.last.get() + 1;
        board.last.set(id);
        let file = request.file.take();
        board.operations.borrow_mut().insert(
            id,
            Operation {
                request: Some(request),
                file,
                outcome: Ok(Value::Nothing),
            },
        );
        let tasks = crate::Tasks {
            queue: Rc::clone(queue),
        };
        Ok(Work {
            call: tasks.start(routine, vec![Value::Int(id)], false),
            id,
            queue: Rc::clone(queue),
        })
    }

    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Result<Value, PasError>> {
        Pin::new(&mut self.call).poll(cx).map(|r| {
            r?;
            let ended = self.queue.files.operations.borrow_mut().remove(&self.id);
            ended.map_or(Ok(Value::Nothing), |o| o.outcome)
        })
    }
}

#[cfg(not(feature = "shared"))]
impl Drop for Work {
    fn drop(&mut self) {
        let left = self.queue.files.operations.borrow_mut().remove(&self.id);
        drop(left);
    }
}

#[cfg(feature = "shared")]
use crate::shared::RuntimeWait as Work;

fn start(queue: &Rc<ReleaseQueue>, request: Request) -> Result<Work, PasError> {
    #[cfg(not(feature = "shared"))]
    return Work::start(queue, request);
    #[cfg(feature = "shared")]
    crate::shared::start_file(queue, &request)
}

pub(crate) fn not_served() -> PasError {
    PasError::Fatal {
        message: NOT_SERVED.to_string(),
    }
}

// ---- What an extension uses ----

/// The files of the program ([`CallCtx::files`](crate::CallCtx::files)): each operation is done by
/// the file system the program installed, or else by the host's, and is a future. It is
/// `'static`: an `async` block takes it along. As [`Tasks`](crate::Tasks), it is for the future of
/// its own call while that is polled, and for the function itself.
///
/// A failure is that of the file system: `EInOutError`, or `ENotSupportedException` where there are
/// no files, whose kind [`PasError::host_kind`] tells.
#[derive(Clone)]
pub struct Files {
    queue: Rc<ReleaseQueue>,
}

impl fmt::Debug for Files {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Files")
    }
}

/// How [`Files::open`] opens a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMode {
    /// To read; the file must exist, as with the next two.
    Read = 0,
    Write = 1,
    ReadWrite = 2,
    /// To read and write a new file, or one cut to nothing.
    Create = 3,
}

/// What a path names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    File = 0,
    Directory = 1,
    SymLink = 2,
    Other = 3,
}

/// Which time [`Files::set_time`] sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTime {
    Created = 0,
    Accessed = 1,
    Modified = 2,
}

/// The attributes of a path. The times are nanoseconds since 1970 in UTC, `None` where the file
/// system does not keep one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub kind: FileKind,
    pub size: u64,
    pub read_only: bool,
    pub modified: Option<i64>,
    pub accessed: Option<i64>,
    pub created: Option<i64>,
}

/// An entry of a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub kind: FileKind,
}

/// An operation on files, done when the file system did it. Dropping it before cancels the
/// operation, which may have been done in part.
#[must_use = "dropping the operation cancels it"]
pub struct FileCall<T> {
    work: Result<Work, Option<PasError>>,
    queue: Rc<ReleaseQueue>,
    gives: PhantomData<fn() -> T>,
}

impl<T> fmt::Debug for FileCall<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileCall")
    }
}

impl<T: Outcome> Future for FileCall<T> {
    type Output = Result<T, PasError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = &mut *self;
        let ended = match &mut this.work {
            Ok(work) => std::task::ready!(work.poll(cx)),
            Err(e) => Err(e
                .take()
                .unwrap_or_else(|| PasError::invalid_operation(crate::POLLED_AFTER_DONE))),
        };
        Poll::Ready(ended.and_then(|v| {
            T::of(v, &this.queue).ok_or_else(|| PasError::Fatal {
                message: "an operation on files gave a value of another kind".to_string(),
            })
        }))
    }
}

/// What an operation gives, from the value the ABI has for it (`docs/spec/c-abi.md` 8.6).
trait Outcome: Sized {
    fn of(v: Value, queue: &Rc<ReleaseQueue>) -> Option<Self>;
}

impl Outcome for () {
    fn of(_: Value, _: &Rc<ReleaseQueue>) -> Option<()> {
        Some(())
    }
}

impl Outcome for u64 {
    fn of(v: Value, _: &Rc<ReleaseQueue>) -> Option<u64> {
        v.as_int()?.try_into().ok()
    }
}

impl Outcome for String {
    fn of(v: Value, _: &Rc<ReleaseQueue>) -> Option<String> {
        v.into_string()
    }
}

impl Outcome for Vec<u8> {
    fn of(v: Value, _: &Rc<ReleaseQueue>) -> Option<Vec<u8>> {
        match v {
            Value::Bytes(b) => Some(b),
            Value::Nil => Some(Vec::new()),
            _ => None,
        }
    }
}

impl Outcome for OpenFile {
    fn of(v: Value, queue: &Rc<ReleaseQueue>) -> Option<OpenFile> {
        let Value::Ref(file) = v else { return None };
        Some(OpenFile {
            file: Rc::new(file),
            queue: Rc::clone(queue),
        })
    }
}

fn kind_of(v: &Value) -> Option<FileKind> {
    Some(match v.as_int()? {
        0 => FileKind::File,
        1 => FileKind::Directory,
        2 => FileKind::SymLink,
        _ => FileKind::Other,
    })
}

impl Outcome for FileInfo {
    fn of(v: Value, _: &Rc<ReleaseQueue>) -> Option<FileInfo> {
        let Value::Record(v) = v else { return None };
        let [kind, size, read_only, modified, accessed, created] = &v[..] else {
            return None;
        };
        Some(FileInfo {
            kind: kind_of(kind)?,
            size: size.as_int()?.try_into().ok()?,
            read_only: read_only.as_int()? != 0,
            modified: modified.as_int(),
            accessed: accessed.as_int(),
            created: created.as_int(),
        })
    }
}

impl Outcome for Vec<FileEntry> {
    fn of(v: Value, _: &Rc<ReleaseQueue>) -> Option<Vec<FileEntry>> {
        let entries = match v {
            Value::Array(entries) => entries,
            Value::Nil => Vec::new(),
            _ => return None,
        };
        let entry = |v| {
            let Value::Record(v) = v else { return None };
            let [name, kind]: [Value; 2] = v.try_into().ok()?;
            Some(FileEntry {
                name: name.into_string()?,
                kind: kind_of(&kind)?,
            })
        };
        entries.into_iter().map(entry).collect()
    }
}

impl Files {
    pub(crate) fn new(queue: Rc<ReleaseQueue>) -> Files {
        Files { queue }
    }

    fn call<T>(&self, request: Request) -> FileCall<T> {
        FileCall {
            work: start(&self.queue, request).map_err(Some),
            queue: Rc::clone(&self.queue),
            gives: PhantomData,
        }
    }

    /// Does `request`, whose outcome is a value as the ABI has it.
    #[cfg(not(feature = "shared"))]
    #[doc(hidden)]
    pub fn start(&self, request: Request) -> impl Future<Output = Result<Value, PasError>> + use<> {
        let mut work = start(&self.queue, request).map_err(Some);
        std::future::poll_fn(move |cx| match &mut work {
            Ok(work) => work.poll(cx),
            Err(e) => Poll::Ready(Err(e
                .take()
                .unwrap_or_else(|| PasError::invalid_operation(crate::POLLED_AFTER_DONE)))),
        })
    }

    /// Opens the file at `path`.
    pub fn open(&self, path: &str, mode: FileMode) -> FileCall<OpenFile> {
        self.call(Request {
            number: mode as i64,
            ..Request::at(FileOp::Open, path)
        })
    }

    /// The contents of the file at `path`.
    pub fn read_all(&self, path: &str) -> FileCall<Vec<u8>> {
        self.call(Request::at(FileOp::ReadAll, path))
    }

    /// Makes `bytes` the contents of the file at `path`, which is made if there is none.
    pub fn write_all(&self, path: &str, bytes: impl Into<Vec<u8>>) -> FileCall<()> {
        self.call(Request {
            bytes: bytes.into(),
            ..Request::at(FileOp::WriteAll, path)
        })
    }

    /// The attributes of `path`: of what a symbolic link points to with `follow_link`, of the link
    /// itself without.
    pub fn info(&self, path: &str, follow_link: bool) -> FileCall<FileInfo> {
        self.call(Request {
            number: follow_link.into(),
            ..Request::at(FileOp::Info, path)
        })
    }

    /// The entries of the directory at `path`, in any order.
    pub fn list(&self, path: &str) -> FileCall<Vec<FileEntry>> {
        self.call(Request::at(FileOp::List, path))
    }

    /// Makes a directory: with `recursive` its missing parents too, and one that exists is no
    /// failure.
    pub fn create_dir(&self, path: &str, recursive: bool) -> FileCall<()> {
        self.call(Request {
            number: recursive.into(),
            ..Request::at(FileOp::CreateDir, path)
        })
    }

    /// Removes an empty directory.
    pub fn remove_dir(&self, path: &str) -> FileCall<()> {
        self.call(Request::at(FileOp::RemoveDir, path))
    }

    /// Removes a file, or a symbolic link itself.
    pub fn remove_file(&self, path: &str) -> FileCall<()> {
        self.call(Request::at(FileOp::RemoveFile, path))
    }

    /// Renames or moves a file or a directory.
    pub fn rename(&self, path: &str, new_path: &str) -> FileCall<()> {
        self.call(Request {
            dest: new_path.to_string(),
            ..Request::at(FileOp::Rename, path)
        })
    }

    /// Copies the contents of a file to `dest`, replacing what is there. Fails, and
    /// changes nothing, when both are the same file.
    pub fn copy(&self, path: &str, dest: &str) -> FileCall<()> {
        self.call(Request {
            dest: dest.to_string(),
            ..Request::at(FileOp::Copy, path)
        })
    }

    /// Sets a time of `path`, in nanoseconds since 1970 in UTC.
    pub fn set_time(&self, path: &str, time: FileTime, nanos: i64) -> FileCall<()> {
        self.call(Request {
            number: time as i64,
            second: nanos,
            ..Request::at(FileOp::SetTime, path)
        })
    }

    pub fn set_read_only(&self, path: &str, read_only: bool) -> FileCall<()> {
        self.call(Request {
            number: read_only.into(),
            ..Request::at(FileOp::SetReadOnly, path)
        })
    }

    /// The absolute path with every symbolic link, `.` and `..` resolved.
    pub fn canonicalize(&self, path: &str) -> FileCall<String> {
        self.call(Request::at(FileOp::Canonicalize, path))
    }
}

/// A file [`Files::open`] opened. Dropping it closes the file once the VM gets control back,
/// without telling a failure: [`OpenFile::close`] does.
#[derive(Debug)]
pub struct OpenFile {
    file: Rc<PasRef>,
    queue: Rc<ReleaseQueue>,
}

impl OpenFile {
    fn call<T>(&self, op: FileOp, change: impl FnOnce(&mut Request)) -> FileCall<T> {
        let mut request = Request::new(op);
        request.file = Some(Rc::clone(&self.file));
        change(&mut request);
        Files::new(Rc::clone(&self.queue)).call(request)
    }

    /// Up to `count` bytes from the position: none only at the end of the file, or for a `count` of
    /// 0.
    pub fn read(&self, count: usize) -> FileCall<Vec<u8>> {
        // The most elements of an array
        let count = count.min(i32::MAX as usize) as i64;
        self.call(FileOp::Read, |r| r.number = count)
    }

    /// Writes all of `bytes` at the position.
    pub fn write(&self, bytes: impl Into<Vec<u8>>) -> FileCall<()> {
        self.call(FileOp::Write, |r| r.bytes = bytes.into())
    }

    /// Moves the position, and gives the new one from the start of the file.
    pub fn seek(&self, to: SeekFrom) -> FileCall<u64> {
        let (offset, origin) = match to {
            // Past what a file can hold: the file system refuses it
            SeekFrom::Start(n) => (i64::try_from(n).unwrap_or(i64::MAX), 0),
            SeekFrom::Current(n) => (n, 1),
            SeekFrom::End(n) => (n, 2),
        };
        self.call(FileOp::Seek, |r| {
            r.number = offset;
            r.second = origin;
        })
    }

    pub fn size(&self) -> FileCall<u64> {
        self.call(FileOp::Size, |_| ())
    }

    /// Cuts the file to `size` bytes, or extends it with zeros. The position stays.
    pub fn set_size(&self, size: u64) -> FileCall<()> {
        let size = i64::try_from(size).unwrap_or(i64::MAX);
        self.call(FileOp::SetSize, |r| r.number = size)
    }

    pub fn flush(&self) -> FileCall<()> {
        self.call(FileOp::Flush, |_| ())
    }

    /// Writes out what is left and closes the file.
    pub fn close(self) -> FileCall<()> {
        self.call(FileOp::Close, |_| ())
    }
}

#[cfg(test)]
#[allow(dead_code)] // Only the sources of the modules are read
mod tests {
    use super::*;

    // The attributes and this crate name the same unit, and only the module that says `files` uses
    // it: a shared library tells by that whether it needs the function table.
    #[test]
    fn the_unit_says_that_it_uses_files() {
        #[crate::pascal_module(unit = "Demo.Files", files)]
        mod with_files {
            use puy_ext::prelude::*;

            #[pascal_class(name = "TOSHandle", unit = "Puy.IO")]
            pub type Handle = puy_ext::OsHandle;

            #[pascal_function]
            pub fn take(_handle: PasObj<Handle>) {}
        }
        /// uses
        ///   System.FileSystem.Internal;
        #[crate::pascal_module(unit = "Demo.Plain")]
        mod without_files {
            /// interface
            ///
            /// uses
            ///   System.FileSystem.Internal;
            #[pascal_function]
            pub fn nothing() {}
        }
        assert!(uses_files(with_files::SOURCE), "{}", with_files::SOURCE);
        assert!(
            with_files::SOURCE.contains("uses\n  System.FileSystem.Internal, Puy.IO;\n"),
            "{}",
            with_files::SOURCE
        );
        assert!(!uses_files(without_files::SOURCE));
    }
}
