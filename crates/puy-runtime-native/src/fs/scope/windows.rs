//! A directory held open on Windows (`docs/design/directory-scope.md` 7.3): the names under it are
//! looked up from its handle, so what other programs replace meanwhile cannot lead out.
//!
//! - Every part of a name is opened by itself with `NtCreateFile`, from the handle of the directory
//!   it is in and without going through a reparse point ([`open_at`]). What was opened then says
//!   what it is ([`Tag`]), so nothing can change between the check and the use.
//! - A link whose target is relative is followed by going through the parts of the target the same
//!   way. Everything else that stands for another name (an absolute link, a junction, a mounted
//!   volume) leads out.
//! - Win32 makes other names of some (`a.`, `NUL`, `a:b`), which the calls here would not: they are
//!   refused, as programs that use paths could not reach what they name.
//! - `ScopeLinks::FollowOutside` is not here: the standard library looks those names up by path.

use std::collections::VecDeque;
use std::fs::File as OsFile;
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

use puy_host::{
    DirEntry, DirReader, DirScope, File, FileTimes, FileType, HostError, HostErrorKind, HostFuture,
    InlineHint, MAX_SCOPE_LINKS, Metadata, OpenOptions, ScopeLinks, TreeDeletion, is_a_link,
    is_absolute, leads_out,
};
use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_INFORMATION_CLASS, FILE_LINK_INFORMATION,
    FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_IF, FILE_OPEN_REPARSE_POINT,
    FILE_RENAME_INFORMATION, FILE_RENAME_INFORMATION_0, FILE_RENAME_POSIX_SEMANTICS,
    FILE_RENAME_REPLACE_IF_EXISTS, FILE_SYNCHRONOUS_IO_NONALERT, FileLinkInformation,
    FileRenameInformation, FileRenameInformationEx, NtCreateFile, NtSetInformationFile,
    SYMLINK_FLAG_RELATIVE,
};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_CANT_RESOLVE_FILENAME, ERROR_DELETE_PENDING,
    ERROR_DIRECTORY, ERROR_DIRECTORY_NOT_SUPPORTED, ERROR_FILE_NOT_FOUND,
    ERROR_FILENAME_EXCED_RANGE, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER,
    ERROR_NO_MORE_FILES, ERROR_NO_TOKEN, ERROR_NOT_A_REPARSE_POINT, ERROR_NOT_SUPPORTED,
    GENERIC_READ, GENERIC_WRITE, HANDLE, LUID, NTSTATUS, OBJ_CASE_INSENSITIVE,
    RtlNtStatusToDosError, STATUS_DELETE_PENDING, STATUS_FILE_DELETED, STATUS_FILE_IS_A_DIRECTORY,
    UNICODE_STRING,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, ImpersonateSelf, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
    RevertToSelf, SE_CREATE_SYMBOLIC_LINK_NAME, SE_PRIVILEGE_ENABLED, SecurityImpersonation,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_TAG_INFO, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FULL_DIR_INFO, FILE_GENERIC_WRITE, FILE_ID_INFO, FILE_INFO_BY_HANDLE_CLASS,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_TRAVERSE, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, FileAttributeTagInfo,
    FileDispositionInfo, FileDispositionInfoEx, FileFullDirectoryInfo, FileIdInfo,
    GetFileInformationByHandleEx, MAXIMUM_REPARSE_DATA_BUFFER_SIZE, SYNCHRONIZE,
    SetFileInformationByHandle,
};
use windows_sys::Win32::System::IO::{DeviceIoControl, IO_STATUS_BLOCK};
use windows_sys::Win32::System::Ioctl::{FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};
use windows_sys::Win32::System::SystemServices::{
    IO_REPARSE_TAG_AF_UNIX, IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK,
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

use super::{StdFile, run, run_map};

mod tree;

use tree::{Deletion, Entered, Place, Removed};

/// What opening an entry only to look at it or to go through it asks for: no right to list a
/// directory, and other programs may do all but move the directories above meanwhile.
const PASS: u32 = FILE_READ_ATTRIBUTES;

/// Other programs may do everything meanwhile, as with the files that std opens.
const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

/// What holding a directory open asks for and allows: it can be neither moved nor removed.
const HOLD: u32 = FILE_TRAVERSE | FILE_READ_ATTRIBUTES;
const SHARE_HELD: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;

/// How often a lookup starts again because another program renames or replaces what it goes
/// through.
const RETRIES: usize = 16;

/// The directories above the one reached whose handles a walk keeps for `..`. Going back further
/// opens them again.
const KEPT_OPEN: usize = 16;

/// The bit of a reparse tag that says that the entry stands for another name.
const NAME_SURROGATE: u32 = 0x2000_0000;

type Result<T> = std::result::Result<T, HostError>;

/// The error `e` of the OS. The one that a lookup finds itself has the words of the lookups
/// written in Pascal (`System.SysUtils/CheckedScope.Implementation.inc`), as has
/// [`too_many_links`].
fn os_error(e: &io::Error) -> HostError {
    if win32(e) == Some(ERROR_DELETE_PENDING) {
        return code(ERROR_ACCESS_DENIED);
    }
    let mut error = HostError::from_io(e);
    if win32(e) == Some(ERROR_DIRECTORY) {
        error.message = "not a directory".to_string();
    }
    error
}

fn too_many_links() -> HostError {
    HostError {
        message: "too many symbolic links".to_string(),
        ..code(ERROR_CANT_RESOLVE_FILENAME)
    }
}

fn win32(e: &io::Error) -> Option<u32> {
    e.raw_os_error().map(i32::cast_unsigned)
}

fn io_code(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code.cast_signed())
}

fn code(code: u32) -> HostError {
    os_error(&io_code(code))
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn check_status(status: NTSTATUS) -> io::Result<()> {
    if status >= 0 {
        return Ok(());
    }
    if status == STATUS_FILE_IS_A_DIRECTORY {
        // Win32 has only "access denied" for it
        return Err(io_code(ERROR_DIRECTORY_NOT_SUPPORTED));
    }
    if matches!(status, STATUS_DELETE_PENDING | STATUS_FILE_DELETED) {
        // Win32 has only "access denied" for it, which os_error gives again
        return Err(io_code(ERROR_DELETE_PENDING));
    }
    // SAFETY: only maps a number.
    Err(io_code(unsafe { RtlNtStatusToDosError(status) }))
}

/// The size of a structure or a buffer in the calls of the OS.
fn size(bytes: usize) -> u32 {
    u32::try_from(bytes).expect("the buffers here are small")
}

/// A name or a path in UTF-16 of a length that the OS can take.
fn wide(text: &str) -> io::Result<Vec<u16>> {
    let text: Vec<u16> = text.encode_utf16().collect();
    if text.len() > usize::from(u16::MAX) / 2 {
        return Err(io_code(ERROR_FILENAME_EXCED_RANGE));
    }
    Ok(text)
}

/// Opens or creates the entry `name`, one part without a separator, of the directory `dir`; an
/// empty name is `dir` itself. A reparse point there is opened itself unless `options` lacks
/// `FILE_OPEN_REPARSE_POINT`.
fn open_at(
    dir: &OsFile,
    name: &str,
    access: u32,
    share: u32,
    disposition: u32,
    options: u32,
) -> io::Result<OsFile> {
    open_wide_at(dir, &wide(name)?, access, share, disposition, options)
}

/// [`open_at`] of a name as the OS has it, which may be no Unicode text.
fn open_wide_at(
    dir: &OsFile,
    name: &[u16],
    access: u32,
    share: u32,
    disposition: u32,
    options: u32,
) -> io::Result<OsFile> {
    let bytes = u16::try_from(name.len() * 2).map_err(|_| io_code(ERROR_FILENAME_EXCED_RANGE))?;
    let name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: name.as_ptr().cast_mut(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size(size_of::<OBJECT_ATTRIBUTES>()),
        RootDirectory: dir.as_raw_handle(),
        ObjectName: &raw const name,
        Attributes: OBJ_CASE_INSENSITIVE,
        SecurityDescriptor: null(),
        SecurityQualityOfService: null(),
    };
    let mut handle: HANDLE = null_mut();
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: the name (which `name` points to until the end) and the attributes live through the
    // call, which waits for its end and writes the handle and the status.
    let result = unsafe {
        NtCreateFile(
            &raw mut handle,
            access | SYNCHRONIZE,
            &raw const attributes,
            &raw mut status,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            disposition,
            options | FILE_SYNCHRONOUS_IO_NONALERT,
            null(),
            0,
        )
    };
    check_status(result)?;
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { OsFile::from_raw_handle(handle) })
}

/// [`open_at`] of what is there, itself.
fn open_entry(dir: &OsFile, name: &str, access: u32, options: u32) -> io::Result<OsFile> {
    let options = options | FILE_OPEN_REPARSE_POINT;
    open_at(dir, name, access, SHARE_ALL, FILE_OPEN, options)
}

/// A value of the class `class` about an open file.
fn info<T: Default>(file: &OsFile, class: FILE_INFO_BY_HANDLE_CLASS) -> io::Result<T> {
    let mut info = T::default();
    // SAFETY: the handle is open and `info` writable for its size.
    check(unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            class,
            (&raw mut info).cast(),
            size(size_of::<T>()),
        )
    })?;
    Ok(info)
}

/// What an entry is: its attributes and, for a reparse point, the tag.
#[derive(Clone, Copy)]
struct Tag {
    attributes: u32,
    reparse: u32,
}

impl Tag {
    fn of(file: &OsFile) -> io::Result<Tag> {
        match info::<FILE_ATTRIBUTE_TAG_INFO>(file, FileAttributeTagInfo) {
            Ok(info) => Ok(Tag {
                attributes: info.FileAttributes,
                reparse: info.ReparseTag,
            }),
            // A file system without reparse points (FAT) may not know the question
            Err(e) if is_unknown_to_the_file_system(&e) => {
                let attributes = file.metadata()?.file_attributes();
                if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(e);
                }
                Ok(Tag {
                    attributes,
                    reparse: 0,
                })
            }
            Err(e) => Err(e),
        }
    }

    fn is_reparse_point(self) -> bool {
        self.attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }

    /// Whether it stands for another name: a symbolic link, a junction, a mounted volume.
    fn is_link(self) -> bool {
        self.is_reparse_point() && self.reparse & NAME_SURROGATE != 0
    }

    /// Whether it is a directory itself, not a link to one.
    fn is_dir(self) -> bool {
        !self.is_link() && self.attributes & FILE_ATTRIBUTE_DIRECTORY != 0
    }

    fn is_socket(self) -> bool {
        self.is_reparse_point() && self.reparse == IO_REPARSE_TAG_AF_UNIX
    }

    fn file_type(self) -> FileType {
        if self.is_link() {
            FileType::Symlink
        } else if self.is_socket() {
            FileType::Other
        } else if self.is_dir() {
            FileType::Dir
        } else {
            FileType::File
        }
    }
}

/// The file or directory `entry`, `name` in `dir`, opened to use what is in it. That is `entry`
/// but for a reparse point that is no link (a file kept in a cloud, for example): what is in it
/// may be there only when the OS handles the point, so it is opened again. `None` if there is
/// something else by then.
fn through(
    dir: &OsFile,
    name: &[u16],
    entry: OsFile,
    access: u32,
    share: u32,
    options: u32,
) -> io::Result<Option<OsFile>> {
    if !Tag::of(&entry)?.is_reparse_point() {
        return Ok(Some(entry));
    }
    // Only opened: if a link has replaced it since, the OS follows that, but what it leads to is
    // neither used nor changed
    let opened = open_wide_at(dir, name, access, share, FILE_OPEN, options)?;
    Ok(is_same(&entry, &opened)?.then_some(opened))
}

fn is_same(a: &OsFile, b: &OsFile) -> io::Result<bool> {
    let [a, b]: [FILE_ID_INFO; 2] = [info(a, FileIdInfo)?, info(b, FileIdInfo)?];
    Ok(a.VolumeSerialNumber == b.VolumeSerialNumber && a.FileId.Identifier == b.FileId.Identifier)
}

/// Where a link points.
struct Target {
    /// As stored in the link, or the path of an absolute one as programs write it.
    text: String,
    is_relative: bool,
}

/// A buffer for reparse data, aligned for its first field.
type ReparseBuffer = [u32; MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize / 4];

/// What the link `link` points to; `None` for a kind that has no path in it.
fn link_target(link: &OsFile) -> io::Result<Option<Target>> {
    let mut buffer: Box<ReparseBuffer> = Box::new([0; _]);
    let mut len = 0;
    // SAFETY: the handle is open, the buffer writable for the size given and `len` for a number.
    check(unsafe {
        DeviceIoControl(
            link.as_raw_handle(),
            FSCTL_GET_REPARSE_POINT,
            null(),
            0,
            buffer.as_mut_ptr().cast(),
            MAXIMUM_REPARSE_DATA_BUFFER_SIZE,
            &raw mut len,
            null_mut(),
        )
    })?;
    // SAFETY: every bit pattern is a `u16`, and the length is that of the buffer.
    let data: &[u16] =
        unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast(), buffer.len() * 2) };
    // The tag (32 bits), the length, a reserved field, the offset and the length in bytes of the
    // path, those of the name to show, the flags (32 bits, only of a symbolic link), the texts
    let (texts, is_relative) = match buffer[0] {
        IO_REPARSE_TAG_SYMLINK => (10, buffer[4] & SYMLINK_FLAG_RELATIVE != 0),
        IO_REPARSE_TAG_MOUNT_POINT => (8, false),
        _ => return Ok(None),
    };
    let start = texts + usize::from(data[4]) / 2;
    let text = data
        .get(start..start + usize::from(data[5]) / 2)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let mut text = String::from_utf16_lossy(text);
    if !is_relative && let Some(path) = text.strip_prefix(r"\??\") {
        text = super::ordinary_path(format!(r"\\?\{path}"));
    }
    Ok(Some(Target { text, is_relative }))
}

fn is_separator(c: char) -> bool {
    matches!(c, '/' | '\\')
}

/// The parts of a name or of a link's target.
fn parts(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    path.split(is_separator).filter(|part| !part.is_empty())
}

/// Whether a part of a name is a device, with any extension and in any case.
fn is_device(part: &str) -> bool {
    let base = part.split('.').next().unwrap_or(part).trim_end();
    let base = base.to_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base.as_str()) {
        return true;
    }
    let number = base.strip_prefix("COM").or(base.strip_prefix("LPT"));
    number.is_some_and(|n| {
        let mut chars = n.chars();
        chars.next().is_some_and(|c| "123456789¹²³".contains(c)) && chars.next().is_none()
    })
}

/// Whether Win32 takes `part` for something else than an entry with this name: a drive or a
/// stream, a name it shortens, a device.
fn is_odd(part: &str) -> bool {
    part.contains(':') || part.ends_with(['.', ' ']) || is_device(part)
}

fn check_nul(text: &str) -> Result<()> {
    if text.contains('\0') {
        return Err(HostError::new(
            HostErrorKind::InvalidInput,
            "the name contains a NUL",
        ));
    }
    Ok(())
}

/// Checks what is wrong with a name whatever is in the directory.
fn check_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(HostError::new(
            HostErrorKind::InvalidInput,
            "the name is empty",
        ));
    }
    check_nul(name)?;
    if name.starts_with(is_separator) {
        return Err(is_absolute(name));
    }
    Ok(())
}

/// Refuses a name that ends in the directory itself or in `..`, for what takes an entry away.
fn check_entry(name: &str) -> Result<()> {
    check_name(name)?;
    match parts(name).next_back() {
        Some("." | "..") | None => Err(HostError::new(
            HostErrorKind::InvalidInput,
            "the name is not one of an entry",
        )),
        Some(_) => Ok(()),
    }
}

/// The directory held open.
struct Scope {
    dir: OsFile,
    links: ScopeLinks,
}

/// A directory a lookup reached.
enum Dir<'a> {
    Scope(&'a OsFile),
    Below(OsFile),
}

/// Where a name leads: one name in a directory held open, empty for that directory itself.
struct Found<'a> {
    dir: Dir<'a>,
    last: String,
}

impl Found<'_> {
    fn dir(&self) -> &OsFile {
        match &self.dir {
            Dir::Scope(dir) => dir,
            Dir::Below(dir) => dir,
        }
    }

    fn is_the_directory(&self) -> bool {
        self.last.is_empty()
    }

    /// Opens what is there, itself.
    fn entry(&self, access: u32, options: u32) -> io::Result<OsFile> {
        open_entry(self.dir(), &self.last, access, options)
    }

    /// Creates a file or a directory there, by `options`.
    fn create(&self, access: u32, share: u32, options: u32) -> io::Result<OsFile> {
        if self.is_the_directory() {
            return Err(io_code(ERROR_ALREADY_EXISTS));
        }
        let options = options | FILE_OPEN_REPARSE_POINT;
        let created = open_at(self.dir(), &self.last, access, share, FILE_CREATE, options);
        created.map_err(|e| match win32(&e) {
            // What the OS says when a file is to be created where a directory is
            Some(ERROR_DIRECTORY_NOT_SUPPORTED) => io_code(ERROR_ALREADY_EXISTS),
            _ => e,
        })
    }
}

/// What a lookup does with the last part of the name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    /// Gives it, link or not.
    Keep,
    /// Goes on where it points while it is a link.
    Follow,
    /// Goes into it, creating it and every directory missing on the way.
    CreateDirs,
}

/// A part still to go through.
struct Part {
    name: String,
    /// Which part of the name given it comes from (more than one when that is a link).
    origin: usize,
    from_link: bool,
}

/// What is at a part of a name.
enum Entry {
    Dir(OsFile),
    Link(OsFile),
    File,
}

/// Looks at `name` in `dir`; `None` if it was replaced meanwhile.
fn look(dir: &OsFile, name: &str) -> io::Result<Option<Entry>> {
    let entry = open_entry(dir, name, PASS, 0)?;
    let tag = Tag::of(&entry)?;
    if tag.is_link() {
        return Ok(Some(Entry::Link(entry)));
    }
    if !tag.is_dir() {
        return Ok(Some(Entry::File));
    }
    let name = wide(name)?;
    let dir = through(dir, &name, entry, PASS, SHARE_ALL, FILE_DIRECTORY_FILE)?;
    Ok(dir.map(Entry::Dir))
}

/// The directories from the scope to the one reached.
struct Chain<'a> {
    scope: &'a OsFile,
    names: Vec<String>,
    /// Those of the last of `names`: at least one unless `names` is empty.
    open: VecDeque<OsFile>,
}

impl<'a> Chain<'a> {
    fn current(&self) -> &OsFile {
        self.open.back().unwrap_or(self.scope)
    }

    fn into_current(mut self) -> Dir<'a> {
        self.open
            .pop_back()
            .map_or(Dir::Scope(self.scope), Dir::Below)
    }

    fn push(&mut self, name: String, dir: OsFile) {
        self.names.push(name);
        if self.open.len() == KEPT_OPEN {
            self.open.pop_front();
        }
        self.open.push_back(dir);
    }

    /// Opens the directory `name` again, which was gone through before.
    fn reopen(&self, name: &str) -> io::Result<OsFile> {
        for _ in 0..RETRIES {
            match look(self.current(), name)? {
                Some(Entry::Dir(dir)) => return Ok(dir),
                Some(Entry::Link(_) | Entry::File) => break,
                // Replaced meanwhile: another look at it
                None => {}
            }
        }
        Err(io_code(ERROR_DIRECTORY))
    }

    /// Goes back one directory; `false` at the scope.
    fn pop(&mut self) -> io::Result<bool> {
        if self.names.pop().is_none() {
            return Ok(false);
        }
        self.open.pop_back();
        if self.open.is_empty() {
            for name in std::mem::take(&mut self.names) {
                let dir = self.reopen(&name)?;
                self.push(name, dir);
            }
        }
        Ok(true)
    }
}

/// A lookup that opens one part after the other.
struct Walk<'a, 'n> {
    chain: Chain<'a>,
    given: Vec<&'n str>,
    /// The next one last.
    left: Vec<Part>,
    followed: usize,
    links: ScopeLinks,
}

impl<'a, 'n> Walk<'a, 'n> {
    fn new(scope: &'a Scope, name: &'n str) -> Walk<'a, 'n> {
        let given: Vec<&str> = parts(name).collect();
        let left = given.iter().enumerate().rev().map(|(origin, part)| Part {
            name: (*part).to_string(),
            origin,
            from_link: false,
        });
        Walk {
            left: left.collect(),
            chain: Chain {
                scope: &scope.dir,
                names: Vec::new(),
                open: VecDeque::new(),
            },
            given,
            followed: 0,
            links: scope.links,
        }
    }

    /// The beginning of the name given up to the part `origin`.
    fn up_to(&self, origin: usize) -> String {
        self.given[..=origin].join("/")
    }

    /// Puts the parts of what the link `part`, open as `link`, points to in its place.
    fn follow(&mut self, part: &Part, link: &OsFile) -> Result<()> {
        if self.links == ScopeLinks::NoLinks {
            return Err(is_a_link(&self.up_to(part.origin)));
        }
        // `\a`, from the root of the drive, is relative too for Windows
        let inside = link_target(link)
            .map_err(|e| os_error(&e))?
            .filter(|target| target.is_relative && !target.text.starts_with(is_separator));
        let Some(target) = inside else {
            return Err(leads_out(&self.up_to(part.origin)));
        };
        self.followed += 1;
        if self.followed > MAX_SCOPE_LINKS {
            return Err(too_many_links());
        }
        self.left.extend(parts(&target.text).rev().map(|name| Part {
            name: name.to_string(),
            origin: part.origin,
            from_link: true,
        }));
        Ok(())
    }

    fn go(mut self, last: Last) -> Result<Found<'a>> {
        while let Some(part) = self.left.pop() {
            if part.name == "." {
                continue;
            }
            if part.name == ".." {
                if !self.chain.pop().map_err(|e| os_error(&e))? {
                    return Err(leads_out(&self.up_to(part.origin)));
                }
                continue;
            }
            if is_odd(&part.name) {
                return Err(if part.from_link {
                    leads_out(&self.up_to(part.origin))
                } else {
                    HostError::new(
                        HostErrorKind::PathEscapes,
                        format!("'{}' is not a file name on Windows", part.name),
                    )
                });
            }
            let is_last = self.left.is_empty();
            if is_last && last != Last::CreateDirs {
                if last == Last::Follow {
                    match open_entry(self.chain.current(), &part.name, PASS, 0) {
                        Ok(entry) => {
                            if Tag::of(&entry).map_err(|e| os_error(&e))?.is_link() {
                                self.follow(&part, &entry)?;
                                continue;
                            }
                        }
                        // Nothing: the operation finds out
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        Err(e) => return Err(os_error(&e)),
                    }
                }
                return Ok(Found {
                    dir: self.chain.into_current(),
                    last: part.name,
                });
            }
            self.enter(part, last == Last::CreateDirs, is_last)?;
        }
        Ok(Found {
            dir: self.chain.into_current(),
            last: String::new(),
        })
    }

    /// Goes into the directory `part`, or on where it points.
    fn enter(&mut self, part: Part, create: bool, is_last: bool) -> Result<()> {
        for _ in 0..RETRIES {
            let dir = self.chain.current();
            match look(dir, &part.name) {
                Ok(Some(Entry::Dir(dir))) => {
                    self.chain.push(part.name, dir);
                    return Ok(());
                }
                Ok(Some(Entry::Link(link))) => return self.follow(&part, &link),
                Ok(Some(Entry::File)) if create && is_last => {
                    return Err(code(ERROR_ALREADY_EXISTS));
                }
                Ok(Some(Entry::File)) => break,
                // Replaced meanwhile: another look at it
                Ok(None) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound && create => {
                    // A link that points to nothing is there already
                    if part.from_link {
                        return Err(code(ERROR_ALREADY_EXISTS));
                    }
                    match make_dir(dir, &part.name) {
                        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                            return Err(os_error(&e));
                        }
                        _ => {}
                    }
                }
                Err(e) => return Err(os_error(&e)),
            }
        }
        Err(code(ERROR_DIRECTORY))
    }
}

fn make_dir(dir: &OsFile, name: &str) -> io::Result<()> {
    let options = FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT;
    open_at(dir, name, PASS, SHARE_ALL, FILE_CREATE, options).map(drop)
}

impl Scope {
    fn open(path: &str, links: ScopeLinks) -> Result<Scope> {
        let opened = std::fs::OpenOptions::new()
            .access_mode(HOLD)
            .share_mode(SHARE_HELD)
            // Without it no directory is opened
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path);
        let dir = opened.map_err(|e| os_error(&e))?;
        if !Tag::of(&dir).map_err(|e| os_error(&e))?.is_dir() {
            return Err(code(ERROR_DIRECTORY));
        }
        Ok(Scope { dir, links })
    }

    /// Where `name` leads. The operation is then to be on [`Found::last`], and not to follow it.
    fn find(&self, name: &str, last: Last) -> Result<Found<'_>> {
        check_name(name)?;
        Walk::new(self, name).go(last)
    }

    /// Does `f` on where `name` leads after its last link, until there is no link that was put
    /// there since it was found (`None`).
    fn followed<T>(
        &self,
        name: &str,
        f: impl Fn(&Found<'_>) -> io::Result<Option<T>>,
    ) -> Result<T> {
        for _ in 0..RETRIES {
            let found = self.find(name, Last::Follow)?;
            if let Some(done) = f(&found).map_err(|e| os_error(&e))? {
                return Ok(done);
            }
        }
        Err(HostError::new(
            HostErrorKind::Other,
            "what the name leads to keeps changing",
        ))
    }

    /// Opens the file `name`.
    fn open_file(&self, name: &str, o: OpenOptions) -> Result<OsFile> {
        check_name(name)?;
        if o.permissions.is_some() {
            return Err(puy_host::no_creation_permissions());
        }
        let writes = o.write || o.append;
        if !(o.read || writes)
            || ((o.truncate || o.create || o.create_new) && !writes)
            || (o.truncate && o.append && !o.create_new)
        {
            return Err(code(ERROR_INVALID_PARAMETER));
        }
        // The attributes tell what was opened
        let mut access = FILE_READ_ATTRIBUTES;
        if o.read {
            access |= GENERIC_READ;
        }
        if o.append {
            // Without the right to write elsewhere, every write is at the end
            access |= FILE_GENERIC_WRITE & !FILE_WRITE_DATA;
        } else if o.write {
            access |= GENERIC_WRITE;
        }
        if o.create_new {
            let found = self.find(name, Last::Keep)?;
            let created = found.create(access, SHARE_ALL, FILE_NON_DIRECTORY_FILE);
            return created.map_err(|e| os_error(&e));
        }
        let disposition = if o.create { FILE_OPEN_IF } else { FILE_OPEN };
        let options = FILE_NON_DIRECTORY_FILE;
        self.followed(name, |found| {
            if found.is_the_directory() {
                return Err(io_code(ERROR_DIRECTORY_NOT_SUPPORTED));
            }
            let (dir, last) = (found.dir(), &found.last);
            let own = options | FILE_OPEN_REPARSE_POINT;
            let entry = open_at(dir, last, access, SHARE_ALL, disposition, own)?;
            if Tag::of(&entry)?.is_link() {
                return Ok(None);
            }
            let last = wide(last)?;
            let Some(file) = through(dir, &last, entry, access, SHARE_ALL, options)? else {
                return Ok(None);
            };
            if o.truncate {
                // Only now that it is known to be inside
                file.set_len(0)?;
            }
            Ok(Some(file))
        })
    }

    /// Opens the directory `name`.
    fn open_dir(&self, name: &str, access: u32, share: u32) -> Result<OsFile> {
        let access = access | FILE_READ_ATTRIBUTES;
        self.followed(name, |found| {
            let (dir, last) = (found.dir(), &found.last);
            let own = FILE_OPEN_REPARSE_POINT;
            let entry = open_at(dir, last, access, share, FILE_OPEN, own)?;
            let tag = Tag::of(&entry)?;
            if tag.is_link() {
                return Ok(None);
            }
            if !tag.is_dir() {
                return Err(io_code(ERROR_DIRECTORY));
            }
            through(dir, &wide(last)?, entry, access, share, FILE_DIRECTORY_FILE)
        })
    }

    /// Opens what `name` leads to, a link itself unless `follow`, to read or set attributes.
    fn open_attributes(&self, name: &str, follow: bool, access: u32) -> Result<(OsFile, Tag)> {
        let access = access | FILE_READ_ATTRIBUTES;
        let open = |found: &Found<'_>| {
            let entry = found.entry(access, 0)?;
            let tag = Tag::of(&entry)?;
            Ok((entry, tag))
        };
        if !follow {
            let found = self.find(name, Last::Keep)?;
            return open(&found).map_err(|e| os_error(&e));
        }
        self.followed(name, |found| {
            Ok(Some(open(found)?).filter(|(_, tag)| !tag.is_link()))
        })
    }

    fn metadata(&self, name: &str, follow: bool) -> Result<Metadata> {
        let (entry, tag) = self.open_attributes(name, follow, 0)?;
        let info = entry.metadata().map_err(|e| os_error(&e))?;
        Ok(Metadata {
            file_type: tag.file_type(),
            ..super::metadata(&info)
        })
    }

    fn create_dir(&self, name: &str, recursive: bool) -> Result<()> {
        if recursive {
            return self.find(name, Last::CreateDirs).map(drop);
        }
        let found = self.find(name, Last::Keep)?;
        let created = found.create(PASS, SHARE_ALL, FILE_DIRECTORY_FILE);
        created.map(drop).map_err(|e| os_error(&e))
    }

    /// Removes the empty directory `name`.
    fn remove_dir(&self, name: &str) -> Result<()> {
        check_entry(name)?;
        let found = self.find(name, Last::Keep)?;
        let remove = || {
            let entry = found.entry(DELETE | FILE_READ_ATTRIBUTES, 0)?;
            if !Tag::of(&entry)?.is_dir() {
                return Err(io_code(ERROR_DIRECTORY));
            }
            delete(&entry, 0)
        };
        remove().map_err(|e| os_error(&e))
    }

    /// Removes the file or the link `name`, a link to a directory and a junction too.
    fn remove_file(&self, name: &str) -> Result<()> {
        check_entry(name)?;
        let found = self.find(name, Last::Keep)?;
        let remove = || {
            let entry = found.entry(DELETE | FILE_READ_ATTRIBUTES, 0)?;
            if Tag::of(&entry)?.is_dir() {
                return Err(io_code(ERROR_DIRECTORY_NOT_SUPPORTED));
            }
            // As std does
            delete(&entry, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE)
        };
        remove().map_err(|e| os_error(&e))
    }

    /// The deletion of `name` with everything in it.
    fn delete_tree(&self, name: &str, cross: bool) -> Result<Deletion<OpenDir>> {
        check_entry(name)?;
        let found = self.find(name, Last::Keep)?;
        let start = || {
            let last = wide(&found.last)?;
            let base = match found.dir {
                Dir::Scope(dir) => dir.try_clone()?,
                Dir::Below(dir) => dir,
            };
            Ok((OpenDir::new(base), last))
        };
        let (base, last) = start().map_err(|e: io::Error| os_error(&e))?;
        let shown = name.trim_end_matches(is_separator).to_string();
        Ok(Deletion::new(base, last, shown, cross))
    }

    fn rename(&self, from: &str, to: &str) -> Result<()> {
        check_entry(from)?;
        check_entry(to)?;
        let from = self.find(from, Last::Keep)?;
        let to = self.find(to, Last::Keep)?;
        let rename = || {
            let entry = from.entry(DELETE | FILE_READ_ATTRIBUTES, 0)?;
            move_to(&entry, to.dir(), &to.last)
        };
        rename().map_err(|e| os_error(&e))
    }

    fn set_times(&self, name: &str, t: FileTimes) -> Result<()> {
        let times = super::std_times(t)?;
        let (entry, tag) = self.open_attributes(name, true, FILE_WRITE_ATTRIBUTES)?;
        if tag.is_socket() {
            return Err(super::no_times());
        }
        entry.set_times(times).map_err(|e| os_error(&e))
    }

    fn create_symlink(&self, name: &str, target: &str) -> Result<()> {
        check_nul(target)?;
        let target = target.replace('/', "\\");
        let found = self.find(name, Last::Keep)?;
        let kind = if self.is_dir_inside(name, &target) {
            FILE_DIRECTORY_FILE
        } else {
            FILE_NON_DIRECTORY_FILE
        };
        let create = || {
            let data = symlink_data(&target)?;
            // On already when the handle is opened, which is when the OS looks for it
            let _privilege = LinkPrivilege::acquire();
            // Nobody else is to use it before it is a link
            let entry = found.create(DELETE | FILE_WRITE_ATTRIBUTES, 0, kind)?;
            make_link(&entry, &data).inspect_err(|_| {
                let _ = delete(&entry, 0);
            })
        };
        create().map_err(|e| os_error(&e))
    }

    /// Whether `target`, seen from where `name` is, is a directory in the scope: Windows has links
    /// of two kinds. What is outside is not looked at, as the target may come from anywhere: a
    /// look at `\\server\share` alone tells that server who the user is.
    fn is_dir_inside(&self, name: &str, target: &str) -> bool {
        if target.starts_with(is_separator) {
            return false;
        }
        let mut path: Vec<&str> = parts(name).collect();
        path.pop();
        path.extend(parts(target));
        let path = path.join("/");
        let mut walk = Walk::new(self, &path);
        walk.links = ScopeLinks::InsideOnly;
        walk.go(Last::Follow)
            .and_then(|found| found.entry(PASS, 0).map_err(|e| os_error(&e)))
            .is_ok_and(|entry| Tag::of(&entry).is_ok_and(Tag::is_dir))
    }

    fn create_hard_link(&self, name: &str, target: &str) -> Result<()> {
        check_entry(name)?;
        check_entry(target)?;
        let target = self.find(target, Last::Keep)?;
        let found = self.find(name, Last::Keep)?;
        let link = || {
            // Itself, also if it is a link by now
            let entry = target.entry(FILE_WRITE_ATTRIBUTES | FILE_READ_ATTRIBUTES, 0)?;
            if Tag::of(&entry)?.is_dir() {
                return Err(io_code(ERROR_DIRECTORY_NOT_SUPPORTED));
            }
            let how = FILE_RENAME_INFORMATION_0 {
                ReplaceIfExists: false,
            };
            give_name(&entry, found.dir(), &found.last, how, FileLinkInformation)
        };
        link().map_err(|e| os_error(&e))
    }

    fn read_link(&self, name: &str) -> Result<String> {
        let found = self.find(name, Last::Keep)?;
        let entry = found.entry(PASS, 0).map_err(|e| os_error(&e))?;
        let target = match Tag::of(&entry) {
            Ok(tag) if tag.is_link() => link_target(&entry),
            Ok(_) => Ok(None),
            Err(e) => Err(e),
        };
        match target {
            Ok(Some(target)) => Ok(target.text),
            Ok(None) => Err(super::not_a_link(&io_code(ERROR_NOT_A_REPARSE_POINT))),
            Err(e) => Err(os_error(&e)),
        }
    }
}

/// A directory in a tree being deleted.
struct OpenDir {
    dir: OsFile,
    /// The volumes that the way to it goes through. A volume can be mounted in itself, or two in
    /// each other: going into one of them again would never end, and would delete what is outside
    /// the tree.
    volumes: Arc<[u64]>,
}

/// The volume that is mounted at the entry open as `entry`, as a path to open; `None` for every
/// other reparse point, junctions included.
fn mounted_volume(entry: &OsFile, tag: Tag) -> io::Result<Option<String>> {
    if !tag.is_reparse_point() || tag.reparse != IO_REPARSE_TAG_MOUNT_POINT {
        return Ok(None);
    }
    Ok(link_target(entry)?
        .map(|target| target.text)
        .filter(|text| is_volume_root(text)))
}

/// Whether `path` is `\\?\Volume{…}\`, the root of a volume, and no directory in it.
fn is_volume_root(path: &str) -> bool {
    path.get(..11)
        .is_some_and(|start| start.eq_ignore_ascii_case(r"\\?\Volume{"))
        && path[11..]
            .split_once('}')
            .is_some_and(|(_, rest)| matches!(rest, "" | r"\"))
}

impl OpenDir {
    fn new(dir: OsFile) -> OpenDir {
        let volumes = volume_id(&dir).into_iter().collect();
        OpenDir { dir, volumes }
    }

    fn open(&self, name: &[u16], access: u32) -> io::Result<(OsFile, Tag)> {
        let access = access | FILE_READ_ATTRIBUTES;
        let own = FILE_OPEN_REPARSE_POINT;
        let entry = open_wide_at(&self.dir, name, access, SHARE_ALL, FILE_OPEN, own)?;
        let tag = Tag::of(&entry)?;
        Ok((entry, tag))
    }

    /// What an operation on `name` gave, `NotFound` if it failed because another program is
    /// deleting that: the OS then refuses the access.
    fn unless_gone<T>(&self, name: &[u16], result: io::Result<T>) -> io::Result<T> {
        let is_gone = |e: &io::Error| {
            e.kind() == io::ErrorKind::NotFound || win32(e) == Some(ERROR_DELETE_PENDING)
        };
        result.map_err(|e| {
            let is_refused = e.kind() == io::ErrorKind::PermissionDenied;
            if is_gone(&e) || (is_refused && self.open(name, 0).is_err_and(|e| is_gone(&e))) {
                io_code(ERROR_FILE_NOT_FOUND)
            } else {
                e
            }
        })
    }

    fn try_enter(&self, name: &[u16], cross: bool) -> io::Result<Entered<OpenDir>> {
        let (entry, tag) = self.open(name, 0)?;
        if let Some(volume) = mounted_volume(&entry, tag)? {
            if !cross {
                return Ok(Entered::Mount);
            }
            // By what this very entry says: opened by its name, it could lead elsewhere by now
            let root = std::fs::OpenOptions::new()
                .access_mode(LIST | FILE_READ_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(format!("{}\\", volume.trim_end_matches('\\')))
                .map_err(|e| match e.kind() {
                    io::ErrorKind::NotFound => io::Error::other("its volume is not there"),
                    _ => e,
                })?;
            let Some(id) = volume_id(&root).filter(|id| !self.volumes.contains(id)) else {
                return Ok(Entered::Mount);
            };
            return Ok(Entered::Dir {
                dir: OpenDir {
                    dir: root,
                    volumes: self.volumes.iter().copied().chain([id]).collect(),
                },
                is_mount: true,
            });
        }
        if !tag.is_dir() {
            return Ok(Entered::NotDir);
        }
        // Asked for only now: a file or a link may refuse it
        let (entry, tag) = self.open(name, LIST)?;
        if !tag.is_dir() {
            return Ok(Entered::NotDir);
        }
        let dir = through(
            &self.dir,
            name,
            entry,
            LIST | PASS,
            SHARE_ALL,
            FILE_DIRECTORY_FILE,
        )?;
        Ok(dir.map_or(Entered::NotDir, |dir| Entered::Dir {
            dir: OpenDir {
                dir,
                volumes: Arc::clone(&self.volumes),
            },
            is_mount: false,
        }))
    }

    fn try_remove(&self, name: &[u16]) -> io::Result<Removed> {
        let (entry, tag) = self.open(name, DELETE)?;
        if tag.is_dir() || mounted_volume(&entry, tag)?.is_some() {
            return Ok(Removed::IsDir);
        }
        delete(&entry, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE)?;
        Ok(Removed::Done)
    }

    fn try_remove_dir(&self, name: &[u16]) -> io::Result<()> {
        let (entry, tag) = self.open(name, DELETE)?;
        if !tag.is_dir() {
            return Err(io_code(ERROR_DIRECTORY));
        }
        // Windows marks directories so for other ends than to keep them
        delete(&entry, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE)
    }
}

/// The volume that an open file is on; `None` where the file system does not tell.
fn volume_id(file: &OsFile) -> Option<u64> {
    let id: FILE_ID_INFO = info(file, FileIdInfo).ok()?;
    Some(id.VolumeSerialNumber)
}

/// What listing a directory and opening what is in it asks for.
const LIST: u32 = FILE_LIST_DIRECTORY | FILE_TRAVERSE;

impl Place for OpenDir {
    type Name = Vec<u16>;
    /// The volume and the number of the file.
    type Id = (u64, [u8; 16]);
    type Entries = Entries;

    fn enter(&self, name: &Vec<u16>, cross: bool) -> io::Result<Entered<OpenDir>> {
        self.unless_gone(name, self.try_enter(name, cross))
    }

    fn remove(&self, name: &Vec<u16>) -> io::Result<Removed> {
        self.unless_gone(name, self.try_remove(name))
    }

    fn remove_dir(&self, name: &Vec<u16>) -> io::Result<()> {
        self.unless_gone(name, self.try_remove_dir(name))
    }

    fn entries(&self) -> io::Result<Entries> {
        // Opened anew: a copy of the handle would share how far the listing got
        let own = FILE_DIRECTORY_FILE;
        let dir = open_at(
            &self.dir,
            "",
            FILE_LIST_DIRECTORY,
            SHARE_ALL,
            FILE_OPEN,
            own,
        )?;
        Ok(Entries::new(dir))
    }

    fn next(entries: &mut Entries) -> io::Result<Option<(Vec<u16>, bool)>> {
        let entry = entries.next()?;
        Ok(entry.map(|(name, file_type)| (name, file_type == FileType::Dir)))
    }

    fn id(&self) -> Option<(u64, [u8; 16])> {
        let id: FILE_ID_INFO = info(&self.dir, FileIdInfo).ok()?;
        Some((id.VolumeSerialNumber, id.FileId.Identifier))
    }

    fn parent(&self) -> Option<OpenDir> {
        // Nothing goes back from a handle
        None
    }

    fn text(name: &Vec<u16>) -> String {
        String::from_utf16_lossy(name)
    }

    fn error(e: &io::Error) -> HostError {
        os_error(e)
    }
}

/// Removes the entry open as `entry`, at once where the file system can do it.
fn delete(entry: &OsFile, flags: u32) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS | flags,
    };
    match set_info(entry, FileDispositionInfoEx, &info) {
        Err(e) if is_unknown_to_the_file_system(&e) => {
            let info = FILE_DISPOSITION_INFO { DeleteFile: true };
            set_info(entry, FileDispositionInfo, &info)
        }
        result => result,
    }
}

fn set_info<T>(file: &OsFile, class: FILE_INFO_BY_HANDLE_CLASS, info: &T) -> io::Result<()> {
    // SAFETY: the handle is open and `info` readable for its size.
    check(unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            class,
            (&raw const *info).cast(),
            size(size_of::<T>()),
        )
    })
}

/// Whether the error says that the file system does not know the newer form of a request.
fn is_unknown_to_the_file_system(e: &io::Error) -> bool {
    matches!(
        win32(e),
        Some(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION)
    )
}

/// Moves the entry open as `entry` to `name` in the directory `dir`, replacing a file there.
/// Win32's `SetFileInformationByHandle` takes no directory.
fn move_to(entry: &OsFile, dir: &OsFile, name: &str) -> io::Result<()> {
    match move_by(entry, dir, name, FileRenameInformationEx) {
        Err(e) if is_unknown_to_the_file_system(&e) => {
            move_by(entry, dir, name, FileRenameInformation)
        }
        result => result,
    }
}

/// [`move_to`] by one of the two forms of the request.
fn move_by(
    entry: &OsFile,
    dir: &OsFile,
    name: &str,
    class: FILE_INFORMATION_CLASS,
) -> io::Result<()> {
    let how = if class == FileRenameInformationEx {
        FILE_RENAME_INFORMATION_0 {
            Flags: FILE_RENAME_REPLACE_IF_EXISTS | FILE_RENAME_POSIX_SEMANTICS,
        }
    } else {
        FILE_RENAME_INFORMATION_0 {
            ReplaceIfExists: true,
        }
    };
    give_name(entry, dir, name, how, class)
}

// The request for a new link has the form of the one for a move
const _: () = assert!(
    size_of::<FILE_LINK_INFORMATION>() == size_of::<FILE_RENAME_INFORMATION>()
        && std::mem::offset_of!(FILE_LINK_INFORMATION, RootDirectory)
            == std::mem::offset_of!(FILE_RENAME_INFORMATION, RootDirectory)
        && std::mem::offset_of!(FILE_LINK_INFORMATION, FileNameLength)
            == std::mem::offset_of!(FILE_RENAME_INFORMATION, FileNameLength)
        && std::mem::offset_of!(FILE_LINK_INFORMATION, FileName)
            == std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName)
);

/// Gives the entry open as `entry` the name `name` in the directory `dir`: in place of its own, or
/// as another one, by `class`.
fn give_name(
    entry: &OsFile,
    dir: &OsFile,
    name: &str,
    how: FILE_RENAME_INFORMATION_0,
    class: FILE_INFORMATION_CLASS,
) -> io::Result<()> {
    let name = wide(name)?;
    let info = FILE_RENAME_INFORMATION {
        Anonymous: how,
        RootDirectory: dir.as_raw_handle(),
        FileNameLength: size(name.len() * 2),
        FileName: [0],
    };
    let text = std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName);
    // Never less than the whole structure, which the OS wants even for a short name
    let len = size_of::<FILE_RENAME_INFORMATION>().max(text + name.len() * 2);
    let mut buffer = vec![0u64; len.div_ceil(size_of::<u64>())];
    let start = buffer.as_mut_ptr().cast::<u8>();
    // SAFETY: the buffer is aligned for the structure and has room for it and for the name from
    // the offset of its last field.
    unsafe {
        start.cast::<FILE_RENAME_INFORMATION>().write(info);
        let to = start.add(text).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), to, name.len());
    }
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: the handles are open and the buffer readable for the length given.
    check_status(unsafe {
        NtSetInformationFile(
            entry.as_raw_handle(),
            &raw mut status,
            start.cast(),
            size(len),
            class,
        )
    })
}

/// The reparse data of a symbolic link to `target`, which has no `/`.
fn symlink_data(target: &str) -> io::Result<Vec<u8>> {
    let has_drive = target.as_bytes().get(1) == Some(&b':');
    let is_relative = !has_drive && !target.starts_with(r"\\");
    let path = if is_relative {
        target.to_string()
    } else {
        // The kernel takes only a whole path, in its own form
        let whole = std::path::absolute(target)?;
        let whole = whole.to_string_lossy();
        if let Some(rest) = whole
            .strip_prefix(r"\\?\")
            .or_else(|| whole.strip_prefix(r"\\.\"))
        {
            format!(r"\??\{rest}")
        } else if let Some(rest) = whole.strip_prefix(r"\\") {
            format!(r"\??\UNC\{rest}")
        } else {
            format!(r"\??\{whole}")
        }
    };
    let (path, shown) = (wide(&path)?, wide(target)?);
    let (path_len, shown_len) = (path.len() * 2, shown.len() * 2);
    // The fields before the texts: see link_target
    let len = 20 + path_len + shown_len;
    if len > MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize {
        return Err(io_code(ERROR_FILENAME_EXCED_RANGE));
    }
    let short = |n: usize| u16::try_from(n).expect("checked above").to_le_bytes();
    let mut data = Vec::with_capacity(len);
    data.extend(IO_REPARSE_TAG_SYMLINK.to_le_bytes());
    // The length after this field and the reserved one
    data.extend(short(len - 8));
    data.extend(short(0));
    for n in [0, path_len, path_len, shown_len] {
        data.extend(short(n));
    }
    let flags = if is_relative {
        SYMLINK_FLAG_RELATIVE
    } else {
        0
    };
    data.extend(flags.to_le_bytes());
    data.extend(
        path.iter()
            .chain(&shown)
            .flat_map(|unit| unit.to_le_bytes()),
    );
    Ok(data)
}

/// Makes the new file or directory open as `entry` a link.
fn make_link(entry: &OsFile, data: &[u8]) -> io::Result<()> {
    let mut len = 0;
    // SAFETY: the handle is open, the data readable for its length and `len` for a number.
    check(unsafe {
        DeviceIoControl(
            entry.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            data.as_ptr().cast(),
            size(data.len()),
            null_mut(),
            0,
            &raw mut len,
            null_mut(),
        )
    })
}

/// The privilege to create symbolic links, which an account may have but which is off until it is
/// asked for, on for the thread until this is dropped. Without it the OS decides (it lets everyone
/// create them in the developer mode).
struct LinkPrivilege {
    is_acting: bool,
}

impl LinkPrivilege {
    fn acquire() -> LinkPrivilege {
        // A thread that acts for somebody already (of the embedder's) stays as it is
        let is_free = matches!(thread_token(TOKEN_QUERY),
            Err(e) if win32(&e) == Some(ERROR_NO_TOKEN));
        // SAFETY: gives the thread a copy of the token of the process.
        let is_acting = is_free && unsafe { ImpersonateSelf(SecurityImpersonation) } != 0;
        if is_acting {
            // Refused then: creating the link says so
            let _ = enable_link_privilege();
        }
        LinkPrivilege { is_acting }
    }
}

impl Drop for LinkPrivilege {
    fn drop(&mut self) {
        if self.is_acting {
            // Failing would leave the thread only this privilege of its own process
            // SAFETY: ends what `acquire` began.
            unsafe { RevertToSelf() };
        }
    }
}

fn thread_token(access: u32) -> io::Result<OwnedHandle> {
    let mut token: HANDLE = null_mut();
    // SAFETY: the handle of the thread is always valid, and `token` writable.
    check(unsafe { OpenThreadToken(GetCurrentThread(), access, 0, &raw mut token) })?;
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// Turns the privilege on in the token of the thread.
fn enable_link_privilege() -> io::Result<()> {
    let token = thread_token(TOKEN_ADJUST_PRIVILEGES)?;
    let mut luid = LUID::default();
    // SAFETY: the name is a constant C string and `luid` writable.
    check(unsafe { LookupPrivilegeValueW(null(), SE_CREATE_SYMBOLIC_LINK_NAME, &raw mut luid) })?;
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    // SAFETY: the token is open and `privileges` has the one it counts.
    check(unsafe {
        AdjustTokenPrivileges(
            token.as_raw_handle(),
            0,
            &raw const privileges,
            0,
            null_mut(),
            null_mut(),
        )
    })
}

/// A [`DirScope`] whose operations run as those of `StdFs`.
struct WindowsScope {
    scope: Arc<Scope>,
    inline: InlineHint,
}

/// Holds the directory `path` open. `Unsupported` for `FollowOutside`.
pub(super) fn open_scope(
    inline: &InlineHint,
    path: &str,
    links: ScopeLinks,
) -> HostFuture<Box<dyn DirScope>> {
    if links == ScopeLinks::FollowOutside {
        return puy_host::ready(Err(HostError::unsupported(
            "following links out of a directory held open is not supported on this system",
        )));
    }
    let path = path.to_string();
    WindowsScope::opening(inline, move || Scope::open(&path, links))
}

impl WindowsScope {
    fn opening(
        inline: &InlineHint,
        open: impl FnOnce() -> Result<Scope> + Send + 'static,
    ) -> HostFuture<Box<dyn DirScope>> {
        let kept = inline.clone();
        run_map(inline, open, move |scope| {
            Box::new(WindowsScope {
                scope: Arc::new(scope),
                inline: kept,
            }) as Box<dyn DirScope>
        })
    }

    fn run<T: Send + 'static>(
        &self,
        name: &str,
        f: impl FnOnce(&Scope, &str) -> Result<T> + Send + 'static,
    ) -> HostFuture<T> {
        let (scope, name) = (Arc::clone(&self.scope), name.to_string());
        run(&self.inline, move || f(&scope, &name))
    }
}

impl DirScope for WindowsScope {
    fn is_race_free(&self) -> bool {
        true
    }

    fn open(&mut self, name: &str, options: OpenOptions) -> HostFuture<Box<dyn File>> {
        let (scope, name) = (Arc::clone(&self.scope), name.to_string());
        let inline = self.inline.clone();
        run_map(
            &self.inline,
            move || scope.open_file(&name, options),
            move |file| Box::new(StdFile::new(file, inline)) as Box<dyn File>,
        )
    }

    fn open_scope(&mut self, name: &str) -> HostFuture<Box<dyn DirScope>> {
        let (scope, name) = (Arc::clone(&self.scope), name.to_string());
        WindowsScope::opening(&self.inline, move || {
            Ok(Scope {
                dir: scope.open_dir(&name, HOLD, SHARE_HELD)?,
                links: scope.links,
            })
        })
    }

    fn metadata(&mut self, name: &str, follow_links: bool) -> HostFuture<Metadata> {
        self.run(name, move |scope, name| scope.metadata(name, follow_links))
    }

    fn read_dir(&mut self, name: &str) -> HostFuture<Box<dyn DirReader>> {
        let (scope, name) = (Arc::clone(&self.scope), name.to_string());
        let inline = self.inline.clone();
        run_map(
            &self.inline,
            move || scope.open_dir(&name, FILE_LIST_DIRECTORY, SHARE_ALL),
            move |dir| {
                Box::new(ScopeReader {
                    entries: Arc::new(Mutex::new(Entries::new(dir))),
                    inline,
                }) as Box<dyn DirReader>
            },
        )
    }

    fn create_dir(&mut self, name: &str, recursive: bool) -> HostFuture<()> {
        self.run(name, move |scope, name| scope.create_dir(name, recursive))
    }

    fn create_dir_with_permissions(&mut self, _name: &str, _permissions: u32) -> HostFuture<()> {
        puy_host::ready(Err(puy_host::no_creation_permissions()))
    }

    fn remove_dir(&mut self, name: &str) -> HostFuture<()> {
        self.run(name, Scope::remove_dir)
    }

    fn remove_file(&mut self, name: &str) -> HostFuture<()> {
        self.run(name, Scope::remove_file)
    }

    fn delete_tree(&mut self, name: &str, cross_mounts: bool) -> HostFuture<Box<dyn TreeDeletion>> {
        let (scope, name) = (Arc::clone(&self.scope), name.to_string());
        let inline = self.inline.clone();
        run_map(
            &self.inline,
            move || scope.delete_tree(&name, cross_mounts),
            move |deletion| tree::in_steps(deletion, inline),
        )
    }

    fn rename(&mut self, from: &str, to: &str) -> HostFuture<()> {
        let to = to.to_string();
        self.run(from, move |scope, from| scope.rename(from, &to))
    }

    fn set_times(&mut self, name: &str, times: FileTimes) -> HostFuture<()> {
        self.run(name, move |scope, name| scope.set_times(name, times))
    }

    fn set_permissions(&mut self, _name: &str, _permissions: u32) -> HostFuture<()> {
        puy_host::ready(Err(HostError::unsupported(
            "setting the permissions is not supported on this system",
        )))
    }

    fn set_owner(
        &mut self,
        _name: &str,
        _user: Option<u32>,
        _group: Option<u32>,
        _follow_links: bool,
    ) -> HostFuture<()> {
        puy_host::ready(Err(HostError::unsupported(
            "setting the owner is not supported on this system",
        )))
    }

    fn create_symlink(&mut self, name: &str, target: &str) -> HostFuture<()> {
        let target = target.to_string();
        self.run(name, move |scope, name| scope.create_symlink(name, &target))
    }

    fn create_hard_link(&mut self, name: &str, target: &str) -> HostFuture<()> {
        let target = target.to_string();
        self.run(name, move |scope, name| {
            scope.create_hard_link(name, &target)
        })
    }

    fn read_link(&mut self, name: &str) -> HostFuture<String> {
        self.run(name, Scope::read_link)
    }
}

/// The entries of an open directory: std lists only by path.
struct Entries {
    dir: OsFile,
    /// What the OS gave last (`FILE_FULL_DIR_INFO`), aligned for it.
    buffer: Vec<u64>,
    /// Where the next entry starts in the buffer, in bytes; `None` when it is used up.
    next: Option<usize>,
}

impl Entries {
    /// What `GetFileInformationByHandleEx` is given at once.
    const BYTES: usize = 32 * 1024;

    fn new(dir: OsFile) -> Entries {
        Entries {
            dir,
            buffer: vec![0; Entries::BYTES / size_of::<u64>()],
            next: None,
        }
    }

    /// Asks the OS for more; `false` at the end.
    fn fill(&mut self) -> io::Result<bool> {
        // SAFETY: the handle is open and the buffer writable for its size.
        let result = check(unsafe {
            GetFileInformationByHandleEx(
                self.dir.as_raw_handle(),
                FileFullDirectoryInfo,
                self.buffer.as_mut_ptr().cast(),
                size(Entries::BYTES),
            )
        });
        match result {
            Ok(()) => {
                self.next = Some(0);
                Ok(true)
            }
            // The second for the root of an empty drive, which has not even `.`
            Err(e) if matches!(win32(&e), Some(ERROR_NO_MORE_FILES | ERROR_FILE_NOT_FOUND)) => {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// The next entry with its name as the OS has it.
    fn next(&mut self) -> io::Result<Option<(Vec<u16>, FileType)>> {
        loop {
            let Some(at) = self.next else {
                if self.fill()? {
                    continue;
                }
                return Ok(None);
            };
            // SAFETY: the OS put a whole entry at this offset, aligned, with its name after it.
            let (entry, name) = unsafe {
                let entry = self.buffer.as_ptr().cast::<u8>().add(at);
                let entry = entry.cast::<FILE_FULL_DIR_INFO>();
                let name = (&raw const (*entry).FileName).cast::<u16>();
                let len = (*entry).FileNameLength as usize / 2;
                (&*entry, std::slice::from_raw_parts(name, len))
            };
            self.next = match entry.NextEntryOffset {
                0 => None,
                offset => Some(at + offset as usize),
            };
            const DOT: u16 = b'.' as u16;
            if matches!(name, [DOT] | [DOT, DOT]) {
                continue;
            }
            let tag = Tag {
                attributes: entry.FileAttributes,
                // This field has the tag of a reparse point
                reparse: entry.EaSize,
            };
            return Ok(Some((name.to_vec(), tag.file_type())));
        }
    }
}

struct ScopeReader {
    entries: Arc<Mutex<Entries>>,
    inline: InlineHint,
}

impl DirReader for ScopeReader {
    fn next_batch(&mut self, max: usize) -> HostFuture<Vec<DirEntry>> {
        let entries = Arc::clone(&self.entries);
        run(&self.inline, move || {
            let mut entries = entries.lock().unwrap_or_else(|e| e.into_inner());
            let mut batch = Vec::new();
            while batch.len() < max {
                match entries.next() {
                    Ok(Some((name, file_type))) => batch.push(DirEntry {
                        name: String::from_utf16_lossy(&name),
                        file_type,
                    }),
                    Ok(None) => break,
                    Err(e) => return Err(os_error(&e)),
                }
            }
            Ok(batch)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The OS opens the directory that something is moved to by itself. When that has become a
    // junction since it was found, which an empty one can, nothing is moved through it.
    #[test]
    fn nothing_is_moved_through_a_directory_turned_into_a_junction() {
        let dir = std::env::temp_dir().join(format!("puy-scope-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in/sub")).expect("create the directories");
        std::fs::create_dir(dir.join("out")).expect("create the outside");
        std::fs::write(dir.join("in/f"), "").expect("write the file");
        let inside = dir.join("in");
        let scope = Scope::open(inside.to_str().expect("UTF-8"), ScopeLinks::InsideOnly);
        let scope = scope.expect("open the scope");
        let to = scope.find("sub/x", Last::Keep).expect("the directory");
        // The offsets and the lengths of the path and of an empty name to show, then the texts
        let path = format!(r"\??\{}", dir.join("out").display());
        let path = wide(&path).expect("a short path");
        let len = u16::try_from(path.len() * 2).expect("a short path");
        let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
        for n in [len + 12, 0, 0, len, len + 2, 0] {
            data.extend(n.to_le_bytes());
        }
        data.extend(path.iter().flat_map(|unit| unit.to_le_bytes()));
        data.extend([0; 4]);
        let sub = open_entry(&scope.dir, "sub", FILE_WRITE_ATTRIBUTES, 0).expect("open it");
        make_link(&sub, &data).expect("turn it into a junction");
        drop(sub);
        for class in [FileRenameInformationEx, FileRenameInformation] {
            let access = DELETE | FILE_READ_ATTRIBUTES;
            let entry = open_entry(&scope.dir, "f", access, 0).expect("open the file");
            let moved = move_by(&entry, to.dir(), &to.last, class);
            let left = std::fs::read_dir(dir.join("out")).expect("list the outside");
            assert_eq!(left.count(), 0, "{class}: {moved:?}");
            assert!(moved.is_err(), "{class}");
        }
        drop(to);
        drop(scope);
        std::fs::remove_dir_all(&dir).expect("remove the directory");
    }

    /// Removes the mount of a volume, and the directory it is in, when dropped.
    struct End<'a>(&'a std::path::Path);

    impl Drop for End<'_> {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir(self.0);
            let _ = std::fs::remove_dir(self.0.parent().expect("a directory above"));
        }
    }

    // With `CrossMounts`, the mount of a volume is entered at the root of that volume. Only
    // looked at: what is there is the machine's.
    #[test]
    fn a_volume_is_entered_at_its_root() {
        use windows_sys::Win32::Storage::FileSystem::{
            GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
        };

        let dir = std::env::temp_dir().join(format!("puy-scope-{}-volume", std::process::id()));
        let mount_dir = dir.join("mount");
        std::fs::create_dir_all(&mount_dir).expect("create the directory");
        // Also after a failure, the mount itself must not stay there
        let _end = End(&mount_dir);
        let path = dir.to_str().expect("a UTF-8 path");
        let from: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let (mut root, mut volume) = ([0u16; 260], [0u16; 64]);
        // SAFETY: the path ends in a NUL and the buffers are writable for the lengths given.
        let found = unsafe {
            GetVolumePathNameW(from.as_ptr(), root.as_mut_ptr(), 260) != 0
                && GetVolumeNameForVolumeMountPointW(root.as_ptr(), volume.as_mut_ptr(), 64) != 0
        };
        assert!(found, "{}", io::Error::last_os_error());
        let text = |t: &[u16]| {
            String::from_utf16_lossy(t)
                .trim_end_matches('\0')
                .to_string()
        };
        let target = text(&volume).replacen(r"\\?\", r"\??\", 1);
        let target = wide(&target).expect("a short path");
        let len = u16::try_from(target.len() * 2).expect("a short path");
        let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
        for n in [len + 12, 0, 0, len, len + 2, 0] {
            data.extend(n.to_le_bytes());
        }
        data.extend(target.iter().flat_map(|unit| unit.to_le_bytes()));
        data.extend([0; 4]);
        let scope = Scope::open(path, ScopeLinks::InsideOnly).expect("open the scope");
        let mount = open_entry(&scope.dir, "mount", FILE_WRITE_ATTRIBUTES, 0).expect("open it");
        make_link(&mount, &data).expect("turn it into a mount");
        drop(mount);

        let mut parent = OpenDir::new(scope.dir.try_clone().expect("a second handle"));
        let name = wide("mount").expect("a short name");
        // Not the volume that the tree is on, whatever is asked for
        for cross in [false, true] {
            let entered = parent.enter(&name, cross).expect("look at it");
            assert!(matches!(entered, Entered::Mount), "{cross}");
        }
        // As if the tree were on another one
        parent.volumes = Arc::new([]);
        let Ok(Entered::Dir { dir: at, is_mount }) = parent.enter(&name, true) else {
            panic!("the volume is not entered");
        };
        assert!(is_mount);
        let root = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(text(&root))
            .expect("open the root");
        assert!(at.id().is_some() && at.id() == OpenDir::new(root).id());
    }

    // A directory of a volume is no mount, so a junction to one goes by itself.
    #[test]
    fn only_the_root_of_a_volume_is_a_mount() {
        let volume = r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}";
        for (rest, expected) in [("", true), ("\\", true), (r"\a", false), (r"\a\", false)] {
            assert_eq!(
                is_volume_root(&format!("{volume}{rest}")),
                expected,
                "{rest}"
            );
        }
        for path in [r"C:\", r"\\?\Volume{", r"\\server\share"] {
            assert!(!is_volume_root(path), "{path}");
        }
    }
}
