//! A directory held open on Unix and WASI (`docs/design/directory-scope.md` 7.1, 7.2, 7.4): the
//! names under it are looked up from its descriptor, so what other programs replace meanwhile
//! cannot lead out.
//!
//! - Every operation but opening a file finds the directory that holds the last part of the name
//!   ([`Scope::find`]) and does one call on that part, which does not follow a link.
//! - The way there is `openat2` with `RESOLVE_BENEATH` on Linux, and one `openat` for each part
//!   ([`Walk`]) on macOS, on WASI and where Linux has no `openat2`. The second also words the
//!   errors of the first, which does not say which part led out.
//! - Under [`ScopeLinks::FollowOutside`] the OS follows the whole name, whose `..` are refused. A
//!   WASI host keeps every name in the directory of its descriptor, so the standard library joins
//!   the paths there.

use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::sync::{Arc, Mutex};

use puy_host::{
    DirEntry, DirReader, DirScope, File, FileTimes, FileType, HostError, HostErrorKind, HostFuture,
    InlineHint, MAX_SCOPE_LINKS, Metadata, OpenOptions, ScopeLinks, TreeDeletion, has_dot_dot,
    is_a_link, is_absolute, leads_out,
};

#[cfg(unix)]
use puy_host::OwnedOsHandle;

#[cfg(unix)]
use super::give_exactly;
use super::{StdFile, is_directory, no_creation_time, run, run_map};

#[cfg(target_os = "linux")]
mod beneath;
mod tree;

use tree::{Deletion, Entered, Place, Removed};

/// How a directory is opened only to go through it, which wants no right to read it.
#[cfg(target_os = "linux")]
const PASS: libc::c_int = libc::O_PATH | libc::O_DIRECTORY;
#[cfg(target_os = "macos")]
const PASS: libc::c_int = libc::O_SEARCH;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
const PASS: libc::c_int = libc::O_RDONLY | libc::O_DIRECTORY;

/// How often a lookup starts again because another program renames or replaces what it goes
/// through.
const RETRIES: usize = 16;

/// The directories above the one reached whose descriptors a walk keeps for `..`. Going back
/// further opens them again.
const KEPT_OPEN: usize = 16;

type Result<T> = std::result::Result<T, HostError>;

/// The error `e` of the OS. The two that a lookup finds itself have the words of the lookups
/// written in Pascal (`System.SysUtils/CheckedScope.Implementation.inc`).
fn os_error(e: &io::Error) -> HostError {
    let mut error = HostError::from_io(e);
    match error.os_code {
        Some(libc::ENOTDIR) => error.message = "not a directory".to_string(),
        Some(libc::ELOOP) => error.message = "too many symbolic links".to_string(),
        _ => {}
    }
    error
}

fn code(code: libc::c_int) -> HostError {
    os_error(&io::Error::from_raw_os_error(code))
}

/// A mode as a number: `mode_t` has 16 bits on macOS.
#[allow(clippy::useless_conversion)]
fn bits(mode: libc::mode_t) -> u32 {
    u32::from(mode)
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

/// `openat`, the descriptor closed in children. `name` is one part, or a path that may be
/// followed.
fn open_at(
    dir: BorrowedFd<'_>,
    name: &CStr,
    flags: libc::c_int,
    mode: libc::mode_t,
) -> io::Result<OwnedFd> {
    loop {
        // SAFETY: the descriptor is open and the name a C string.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_CLOEXEC,
                bits(mode),
            )
        };
        match check(fd) {
            // SAFETY: a new descriptor that nothing else owns.
            Ok(fd) => return Ok(unsafe { OwnedFd::from_raw_fd(fd) }),
            // Opening a FIFO waits, which a signal ends
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Opens the directory `name`, one part that is not followed; what is no directory (a link too) is
/// `ENOTDIR` or `ELOOP`.
fn open_dir_at(dir: BorrowedFd<'_>, name: &CStr, flags: libc::c_int) -> io::Result<OwnedFd> {
    // Even when asked for a directory, a WASI host may open a FIFO first, which waits
    #[cfg(target_os = "wasi")]
    if type_of_mode(stat_at(dir, name, libc::AT_SYMLINK_NOFOLLOW)?.st_mode) != FileType::Dir {
        return Err(io::Error::from_raw_os_error(libc::ENOTDIR));
    }
    open_at(dir, name, flags | libc::O_NOFOLLOW, 0)
}

fn stat_at(dir: BorrowedFd<'_>, name: &CStr, flags: libc::c_int) -> io::Result<libc::stat> {
    // SAFETY: zeros are a valid `stat`.
    let mut stat = unsafe { std::mem::zeroed::<libc::stat>() };
    // SAFETY: the descriptor is open, the name a C string and `stat` writable.
    check(unsafe { libc::fstatat(dir.as_raw_fd(), name.as_ptr(), &raw mut stat, flags) })?;
    Ok(stat)
}

#[cfg(unix)]
fn stat_of(fd: &OwnedFd) -> io::Result<libc::stat> {
    // SAFETY: zeros are a valid `stat`.
    let mut stat = unsafe { std::mem::zeroed::<libc::stat>() };
    // SAFETY: the descriptor is open and `stat` writable.
    check(unsafe { libc::fstat(fd.as_raw_fd(), &raw mut stat) })?;
    Ok(stat)
}

fn type_of_mode(mode: libc::mode_t) -> FileType {
    match mode & libc::S_IFMT {
        libc::S_IFREG => FileType::File,
        libc::S_IFDIR => FileType::Dir,
        libc::S_IFLNK => FileType::Symlink,
        _ => FileType::Other,
    }
}

fn make_dir(dir: BorrowedFd<'_>, name: &CStr, mode: libc::mode_t) -> io::Result<()> {
    // SAFETY: the descriptor is open and the name a C string.
    check(unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), mode) }).map(drop)
}

fn unlink(dir: BorrowedFd<'_>, name: &CStr, flags: libc::c_int) -> io::Result<()> {
    // SAFETY: the descriptor is open and the name a C string.
    check(unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags) }).map(drop)
}

/// What the link `name` points to; `EINVAL` if it is something else.
fn link_target(dir: BorrowedFd<'_>, name: &CStr) -> io::Result<Vec<u8>> {
    let mut target = vec![0; 256];
    loop {
        // SAFETY: the descriptor is open, the name a C string and the buffer writable.
        let len = unsafe {
            libc::readlinkat(
                dir.as_raw_fd(),
                name.as_ptr(),
                target.as_mut_ptr().cast(),
                target.len(),
            )
        };
        let len = usize::try_from(len).map_err(|_| io::Error::last_os_error())?;
        if len < target.len() {
            target.truncate(len);
            return Ok(target);
        }
        // It may have been cut
        target.resize(len * 2, 0);
    }
}

/// [`link_target`] for a lookup to go on there. A WASI host may keep an absolute target to itself
/// (`EPERM`): it is refused wherever it leads, so the root stands for it.
fn target_to_follow(dir: BorrowedFd<'_>, name: &CStr) -> io::Result<Vec<u8>> {
    let target = link_target(dir, name);
    #[cfg(target_os = "wasi")]
    if let Err(e) = &target
        && e.raw_os_error() == Some(libc::EPERM)
        && let Ok(there) = stat_at(dir, name, libc::AT_SYMLINK_NOFOLLOW)
        && type_of_mode(there.st_mode) == FileType::Symlink
    {
        return Ok(b"/".to_vec());
    }
    target
}

fn c_name(bytes: impl Into<Vec<u8>>) -> Result<CString> {
    CString::new(bytes)
        .map_err(|_| HostError::new(HostErrorKind::InvalidInput, "the name contains a NUL"))
}

/// The parts of a name or of a link's target.
fn parts(path: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    path.split(|b| *b == b'/').filter(|part| !part.is_empty())
}

/// Checks what is wrong with a name whatever is in the directory.
fn check_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(HostError::new(
            HostErrorKind::InvalidInput,
            "the name is empty",
        ));
    }
    if name.starts_with('/') {
        return Err(is_absolute(name));
    }
    Ok(())
}

/// Refuses a name that ends in the directory itself or in `..`, for what takes an entry away.
fn check_entry(name: &str) -> Result<()> {
    check_name(name)?;
    match parts(name.as_bytes()).next_back() {
        Some(b"." | b"..") | None => Err(HostError::new(
            HostErrorKind::InvalidInput,
            "the name is not one of an entry",
        )),
        Some(_) => Ok(()),
    }
}

/// The directory held open.
struct Scope {
    dir: OwnedFd,
    links: ScopeLinks,
    /// Look the names up part by part even where the OS can do it at once.
    walk: bool,
}

/// A directory a lookup reached.
enum Dir<'a> {
    Scope(BorrowedFd<'a>),
    Below(OwnedFd),
}

impl AsFd for Dir<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            Dir::Scope(fd) => *fd,
            Dir::Below(fd) => fd.as_fd(),
        }
    }
}

/// Where a name leads: one name (`.` for a directory itself) in a directory held open. Under
/// `FollowOutside`, the whole name in the scope.
struct Found<'a> {
    dir: Dir<'a>,
    last: CString,
    /// Whether the OS is still to follow a link there (`FollowOutside`).
    follow: bool,
}

impl Found<'_> {
    fn fd(&self) -> BorrowedFd<'_> {
        self.dir.as_fd()
    }

    /// The flag of the `*at` calls.
    fn at(&self) -> libc::c_int {
        if self.follow {
            0
        } else {
            libc::AT_SYMLINK_NOFOLLOW
        }
    }

    fn open(&self, flags: libc::c_int, mode: libc::mode_t) -> io::Result<OwnedFd> {
        let nofollow = if self.follow { 0 } else { libc::O_NOFOLLOW };
        open_at(self.fd(), &self.last, flags | nofollow, mode)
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
    name: Vec<u8>,
    /// Which part of the name given it comes from (more than one when that is a link).
    origin: usize,
    from_link: bool,
}

/// The directories from the scope to the one reached.
struct Chain<'a> {
    scope: BorrowedFd<'a>,
    names: Vec<CString>,
    /// Those of the last of `names`: at least one unless `names` is empty.
    open: VecDeque<OwnedFd>,
}

impl<'a> Chain<'a> {
    fn current(&self) -> BorrowedFd<'_> {
        self.open.back().map_or(self.scope, AsFd::as_fd)
    }

    fn into_current(mut self) -> Dir<'a> {
        self.open
            .pop_back()
            .map_or(Dir::Scope(self.scope), Dir::Below)
    }

    fn push(&mut self, name: CString, dir: OwnedFd) {
        self.names.push(name);
        self.keep(dir);
    }

    fn keep(&mut self, dir: OwnedFd) {
        if self.open.len() == KEPT_OPEN {
            self.open.pop_front();
        }
        self.open.push_back(dir);
    }

    /// Goes back one directory; `false` at the scope.
    fn pop(&mut self) -> io::Result<bool> {
        if self.names.pop().is_none() {
            return Ok(false);
        }
        self.open.pop_back();
        if self.open.is_empty() {
            for name in std::mem::take(&mut self.names) {
                let dir = open_dir_at(self.current(), &name, PASS)?;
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
        let given: Vec<&str> = name.split('/').filter(|part| !part.is_empty()).collect();
        let left = given.iter().enumerate().rev().map(|(origin, part)| Part {
            name: part.as_bytes().to_vec(),
            origin,
            from_link: false,
        });
        Walk {
            left: left.collect(),
            chain: Chain {
                scope: scope.dir.as_fd(),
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

    /// Puts the parts of what the link `part` points to in its place.
    fn follow(&mut self, part: &Part, target: &[u8]) -> Result<()> {
        if self.links == ScopeLinks::NoLinks {
            return Err(is_a_link(&self.up_to(part.origin)));
        }
        if target.starts_with(b"/") {
            return Err(leads_out(&self.up_to(part.origin)));
        }
        self.followed += 1;
        if self.followed > MAX_SCOPE_LINKS {
            return Err(code(libc::ELOOP));
        }
        self.left.extend(parts(target).rev().map(|name| Part {
            name: name.to_vec(),
            origin: part.origin,
            from_link: true,
        }));
        Ok(())
    }

    fn go(mut self, last: Last) -> Result<Found<'a>> {
        while let Some(part) = self.left.pop() {
            if part.name == b"." {
                continue;
            }
            if part.name == b".." {
                if !self.chain.pop().map_err(|e| os_error(&e))? {
                    return Err(leads_out(&self.up_to(part.origin)));
                }
                continue;
            }
            let name = c_name(part.name.clone())?;
            let is_last = self.left.is_empty();
            if is_last && last != Last::CreateDirs {
                if last == Last::Follow {
                    match target_to_follow(self.chain.current(), &name) {
                        Ok(target) => {
                            self.follow(&part, &target)?;
                            continue;
                        }
                        // Not a link, or nothing: the operation finds out
                        Err(e) if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOENT)) => {
                        }
                        Err(e) => return Err(os_error(&e)),
                    }
                }
                return Ok(Found {
                    dir: self.chain.into_current(),
                    last: name,
                    follow: false,
                });
            }
            self.enter(&part, name, last == Last::CreateDirs, is_last)?;
        }
        Ok(Found {
            dir: self.chain.into_current(),
            last: c".".to_owned(),
            follow: false,
        })
    }

    /// Goes into the directory `name`, or on where it points.
    fn enter(&mut self, part: &Part, name: CString, create: bool, is_last: bool) -> Result<()> {
        for _ in 0..RETRIES {
            let dir = self.chain.current();
            let error = match open_dir_at(dir, &name, PASS) {
                Ok(dir) => {
                    self.chain.push(name, dir);
                    return Ok(());
                }
                Err(e) => e,
            };
            match error.raw_os_error() {
                // A link that points to nothing is there already
                Some(libc::ENOENT) if create && part.from_link => return Err(code(libc::EEXIST)),
                Some(libc::ENOENT) if create => match make_dir(dir, &name, 0o777) {
                    Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                        return Err(os_error(&e));
                    }
                    _ => continue,
                },
                // A link, or something else that is no directory: what the OS says for a link
                // differs
                Some(libc::ELOOP | libc::ENOTDIR) => {}
                _ => return Err(os_error(&error)),
            }
            if let Ok(target) = target_to_follow(dir, &name) {
                return self.follow(part, &target);
            }
            match stat_at(dir, &name, libc::AT_SYMLINK_NOFOLLOW).map(|s| type_of_mode(s.st_mode)) {
                // Replaced meanwhile: another look at it
                Ok(FileType::Dir | FileType::Symlink) | Err(_) => {}
                Ok(_) if create && is_last => return Err(code(libc::EEXIST)),
                Ok(_) => break,
            }
        }
        Err(code(libc::ENOTDIR))
    }
}

impl Scope {
    fn open(path: &str, links: ScopeLinks, walk: bool) -> io::Result<Scope> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        options.custom_flags(PASS);
        // Without the flags; before it is opened, as a FIFO would wait
        #[cfg(not(unix))]
        if !std::fs::metadata(path)?.is_dir() {
            return Err(io::Error::from_raw_os_error(libc::ENOTDIR));
        }
        let dir = options.open(path)?;
        Ok(Scope {
            dir: dir.into(),
            links,
            walk,
        })
    }

    /// The name for the OS to follow by itself, under `FollowOutside`.
    fn whole(&self, name: &str, follow: bool) -> Result<Found<'_>> {
        if parts(name.as_bytes()).any(|part| part == b"..") {
            return Err(has_dot_dot());
        }
        // Without the separators at the end, which would follow a link
        let name = name.trim_end_matches('/');
        Ok(Found {
            dir: Dir::Scope(self.dir.as_fd()),
            last: c_name(name)?,
            follow,
        })
    }

    /// Where `name` leads. The operation is then to be on [`Found::last`], and not to follow it.
    fn find(&self, name: &str, last: Last) -> Result<Found<'_>> {
        check_name(name)?;
        if self.links == ScopeLinks::FollowOutside {
            return self.whole(name, last != Last::Keep);
        }
        #[cfg(target_os = "linux")]
        if !self.walk
            && last != Last::CreateDirs
            && let Some(found) = self.find_beneath(name, last)
        {
            return found;
        }
        Walk::new(self, name).go(last)
    }

    /// Opens the file `name`.
    fn open_file(&self, name: &str, o: OpenOptions) -> Result<std::fs::File> {
        check_name(name)?;
        let permissions = o.permissions.map(|p| p & 0o7777);
        if permissions.is_some() && (!o.create_new || cfg!(not(unix))) {
            return Err(puy_host::no_creation_permissions());
        }
        let writes = o.write || o.append;
        if !(o.read || writes) || ((o.truncate || o.create || o.create_new) && !writes) {
            return Err(code(libc::EINVAL));
        }
        let mut flags = match (o.read, writes) {
            (true, false) => libc::O_RDONLY,
            (false, _) => libc::O_WRONLY,
            (true, true) => libc::O_RDWR,
        };
        for (asked, flag) in [
            (o.append, libc::O_APPEND),
            (o.truncate && !o.create_new, libc::O_TRUNC),
            (o.create || o.create_new, libc::O_CREAT),
            (o.create_new, libc::O_EXCL),
        ] {
            if asked {
                flags |= flag;
            }
        }
        let mode = permissions.unwrap_or(0o666) as libc::mode_t;
        #[cfg(target_os = "linux")]
        if !self.walk
            && !o.create_new
            && self.links != ScopeLinks::FollowOutside
            && let Some(file) = self.open_beneath(name, flags, mode)
        {
            return refuse_directory(file?);
        }
        let last = if o.create_new {
            Last::Keep
        } else {
            Last::Follow
        };
        for _ in 0..RETRIES {
            let found = self.find(name, last)?;
            match found.open(flags, mode) {
                Ok(file) => {
                    let file = refuse_directory(file)?;
                    #[cfg(unix)]
                    if let Some(permissions) = permissions
                        && let Err(e) = give_exactly(&file, permissions)
                    {
                        // What this call created must not stay with other permissions
                        let _ = unlink(found.fd(), &found.last, 0);
                        return Err(os_error(&e));
                    }
                    return Ok(file);
                }
                // Replaced by a link since it was found
                Err(e) if !found.follow && e.raw_os_error() == Some(libc::ELOOP) => {}
                Err(e) => return Err(os_error(&e)),
            }
        }
        Err(code(libc::ELOOP))
    }

    /// Opens the directory `name`: to read it, or only to go through it.
    fn open_dir(&self, name: &str, flags: libc::c_int) -> Result<OwnedFd> {
        let found = self.find(name, Last::Follow)?;
        #[cfg(target_os = "wasi")]
        let opened = open_dir_at(found.fd(), &found.last, flags);
        #[cfg(not(target_os = "wasi"))]
        let opened = found.open(flags, 0);
        opened.map_err(|e| os_error(&e))
    }

    #[cfg(target_os = "linux")]
    fn metadata(&self, name: &str, follow: bool) -> Result<Metadata> {
        let found = self.find(name, follow_last(follow))?;
        let entry = found.open(libc::O_PATH, 0).map_err(|e| os_error(&e))?;
        let info = std::fs::File::from(entry).metadata();
        info.map(|m| super::metadata(&m)).map_err(|e| os_error(&e))
    }

    // Without O_PATH, opening something wants the right to read it
    #[cfg(not(target_os = "linux"))]
    fn metadata(&self, name: &str, follow: bool) -> Result<Metadata> {
        let found = self.find(name, follow_last(follow))?;
        let stat = stat_at(found.fd(), &found.last, found.at()).map_err(|e| os_error(&e))?;
        Ok(metadata_of_stat(&stat))
    }

    fn create_dir(&self, name: &str, recursive: bool) -> Result<()> {
        if recursive && self.links == ScopeLinks::FollowOutside {
            return self.create_dirs_outside(name);
        }
        if recursive {
            return self.find(name, Last::CreateDirs).map(drop);
        }
        let found = self.find(name, Last::Keep)?;
        make_dir(found.fd(), &found.last, 0o777).map_err(|e| os_error(&e))
    }

    fn create_dirs_outside(&self, name: &str) -> Result<()> {
        check_name(name)?;
        // For the error of `..` before anything is created
        self.whole(name, true)?;
        let mut path = Vec::new();
        let mut left = parts(name.as_bytes()).count();
        for part in parts(name.as_bytes()) {
            left -= 1;
            if !path.is_empty() {
                path.push(b'/');
            }
            path.extend_from_slice(part);
            let path = c_name(path.clone())?;
            let Err(e) = make_dir(self.dir.as_fd(), &path, 0o777) else {
                continue;
            };
            let there = stat_at(self.dir.as_fd(), &path, 0);
            match there.map(|s| type_of_mode(s.st_mode)) {
                Ok(FileType::Dir) => {}
                Ok(_) if left > 0 => return Err(code(libc::ENOTDIR)),
                _ => return Err(os_error(&e)),
            }
        }
        Ok(())
    }

    #[cfg(unix)]
    fn create_dir_with_permissions(&self, name: &str, asked: u32) -> Result<()> {
        let found = self.find(name, Last::Keep)?;
        let mode = asked as libc::mode_t;
        make_dir(found.fd(), &found.last, mode).map_err(|e| os_error(&e))?;
        let given = give_dir_exactly(&found, mode);
        if given.is_err() {
            // What this call created must not stay with other permissions
            let _ = unlink(found.fd(), &found.last, libc::AT_REMOVEDIR);
        }
        given
    }

    fn remove(&self, name: &str, flags: libc::c_int) -> Result<()> {
        check_entry(name)?;
        let found = self.find(name, Last::Keep)?;
        unlink(found.fd(), &found.last, flags).map_err(|e| os_error(&e))
    }

    /// The deletion of `name` with everything in it.
    fn delete_tree(&self, name: &str, cross: bool) -> Result<Deletion<OpenDir>> {
        check_entry(name)?;
        // The links are not to be trusted here, whatever the scope says
        let inside = match self.links {
            ScopeLinks::FollowOutside => Some(Scope {
                dir: open_dir_at(self.dir.as_fd(), c".", PASS).map_err(|e| os_error(&e))?,
                links: ScopeLinks::InsideOnly,
                walk: self.walk,
            }),
            _ => None,
        };
        let found = inside.as_ref().unwrap_or(self).find(name, Last::Keep)?;
        let base = OpenDir {
            fd: open_dir_at(found.fd(), c".", PASS).map_err(|e| os_error(&e))?,
            walk: self.walk,
        };
        let shown = name.trim_end_matches('/').to_string();
        Ok(Deletion::new(base, found.last, shown, cross))
    }

    fn rename(&self, from: &str, to: &str) -> Result<()> {
        check_entry(from)?;
        check_entry(to)?;
        let from = self.find(from, Last::Keep)?;
        let to = self.find(to, Last::Keep)?;
        // SAFETY: the descriptors are open and the names C strings.
        let result = unsafe {
            libc::renameat(
                from.fd().as_raw_fd(),
                from.last.as_ptr(),
                to.fd().as_raw_fd(),
                to.last.as_ptr(),
            )
        };
        check(result).map(drop).map_err(|e| os_error(&e))
    }

    fn set_times(&self, name: &str, t: FileTimes) -> Result<()> {
        if t.created.is_some() {
            return Err(no_creation_time());
        }
        let found = self.find(name, Last::Follow)?;
        let times = [time_spec(t.accessed), time_spec(t.modified)];
        // SAFETY: the descriptor is open, the name a C string and `times` two times.
        let result = unsafe {
            libc::utimensat(
                found.fd().as_raw_fd(),
                found.last.as_ptr(),
                times.as_ptr(),
                found.at(),
            )
        };
        check(result).map(drop).map_err(|e| os_error(&e))
    }

    #[cfg(unix)]
    fn set_permissions(&self, name: &str, permissions: u32) -> Result<()> {
        let found = self.find(name, Last::Follow)?;
        let mode = (permissions & 0o7777) as libc::mode_t;
        change_mode(&found, mode).map_err(|e| os_error(&e))
    }

    #[cfg(unix)]
    fn set_owner(
        &self,
        name: &str,
        user: Option<u32>,
        group: Option<u32>,
        follow: bool,
    ) -> Result<()> {
        let found = self.find(name, follow_last(follow))?;
        // SAFETY: the descriptor is open and the name a C string.
        let result = unsafe {
            libc::fchownat(
                found.fd().as_raw_fd(),
                found.last.as_ptr(),
                user.unwrap_or(u32::MAX),
                group.unwrap_or(u32::MAX),
                found.at(),
            )
        };
        check(result).map(drop).map_err(|e| os_error(&e))
    }

    fn create_symlink(&self, name: &str, target: &str) -> Result<()> {
        let target = c_name(target)?;
        let found = self.find(name, Last::Keep)?;
        // SAFETY: the descriptor is open, the name and the target C strings.
        let result = unsafe {
            libc::symlinkat(target.as_ptr(), found.fd().as_raw_fd(), found.last.as_ptr())
        };
        check(result).map(drop).map_err(|e| os_error(&e))
    }

    fn create_hard_link(&self, name: &str, target: &str) -> Result<()> {
        check_entry(name)?;
        check_entry(target)?;
        let target = self.find(target, Last::Keep)?;
        let found = self.find(name, Last::Keep)?;
        // SAFETY: the descriptors are open and the names C strings. Without a flag, a link at the
        // target gets the name itself, also one put there since it was found.
        let result = unsafe {
            libc::linkat(
                target.fd().as_raw_fd(),
                target.last.as_ptr(),
                found.fd().as_raw_fd(),
                found.last.as_ptr(),
                0,
            )
        };
        check(result).map(drop).map_err(|e| {
            // The systems have different errors for a directory
            let is_there = e.kind() == io::ErrorKind::AlreadyExists;
            let stat = stat_at(target.fd(), &target.last, libc::AT_SYMLINK_NOFOLLOW);
            if !is_there && stat.is_ok_and(|s| type_of_mode(s.st_mode) == FileType::Dir) {
                return is_directory();
            }
            os_error(&e)
        })
    }

    fn read_link(&self, name: &str) -> Result<String> {
        let found = self.find(name, Last::Keep)?;
        match link_target(found.fd(), &found.last) {
            Ok(target) => Ok(String::from_utf8_lossy(&target).into_owned()),
            Err(e) if e.raw_os_error() == Some(libc::EINVAL) => Err(super::not_a_link(&e)),
            Err(e) => Err(os_error(&e)),
        }
    }
}

fn follow_last(follow: bool) -> Last {
    if follow { Last::Follow } else { Last::Keep }
}

fn refuse_directory(file: OwnedFd) -> Result<std::fs::File> {
    let file = std::fs::File::from(file);
    if file.metadata().is_ok_and(|m| m.is_dir()) {
        return Err(is_directory());
    }
    Ok(file)
}

/// Sets the mode of what is found.
#[cfg(target_os = "linux")]
fn change_mode(found: &Found<'_>, mode: libc::mode_t) -> io::Result<()> {
    if found.follow {
        return change_mode_at(found, mode);
    }
    // Not the C library's: `fchmodat` of glibc before 2.32 refuses not to follow a link. The
    // number is the same on every architecture (Linux 6.6)
    const SYS_FCHMODAT2: libc::c_long = 452;
    // SAFETY: the descriptor is open and the name a C string.
    let result = unsafe {
        libc::syscall(
            SYS_FCHMODAT2,
            found.fd().as_raw_fd(),
            found.last.as_ptr(),
            mode,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // An older kernel, or a filter that does not know the call
    if !matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EPERM)) {
        return Err(error);
    }
    change_mode_by_handle(found, mode)
}

/// [`change_mode`] through the descriptor of the entry itself, which wants `/proc`.
#[cfg(target_os = "linux")]
fn change_mode_by_handle(found: &Found<'_>, mode: libc::mode_t) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let entry = found.open(libc::O_PATH, 0)?;
    if type_of_mode(stat_of(&entry)?.st_mode) == FileType::Symlink {
        return Err(io::Error::from_raw_os_error(libc::ELOOP));
    }
    let path = format!("/proc/self/fd/{}", entry.as_raw_fd());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(all(unix, not(target_os = "linux")))]
fn change_mode(found: &Found<'_>, mode: libc::mode_t) -> io::Result<()> {
    change_mode_at(found, mode)
}

#[cfg(unix)]
fn change_mode_at(found: &Found<'_>, mode: libc::mode_t) -> io::Result<()> {
    // SAFETY: the descriptor is open and the name a C string.
    let result = unsafe {
        libc::fchmodat(
            found.fd().as_raw_fd(),
            found.last.as_ptr(),
            mode,
            found.at(),
        )
    };
    check(result).map(drop)
}

/// Gives the directory `found`, just created with the mode `asked`, exactly that mode
/// (`give_exactly` for a file).
#[cfg(unix)]
fn give_dir_exactly(found: &Found<'_>, asked: libc::mode_t) -> Result<()> {
    let mode = || -> io::Result<libc::mode_t> {
        Ok(stat_at(found.fd(), &found.last, libc::AT_SYMLINK_NOFOLLOW)?.st_mode & 0o7777)
    };
    let given = || -> io::Result<()> {
        if mode()? != asked {
            change_mode(found, asked)?;
            super::check_no_wider_mode(bits(mode()?), bits(asked))?;
        }
        Ok(())
    };
    given().map_err(|e| os_error(&e))
}

/// A time of `utimensat`; `None` leaves it as it is.
// The type of `tv_nsec` differs
#[allow(clippy::unnecessary_cast)]
fn time_spec(nanos: Option<i64>) -> libc::timespec {
    // SAFETY: zeros are a valid `timespec`, which has padding on some targets.
    let mut time = unsafe { std::mem::zeroed::<libc::timespec>() };
    match nanos {
        None => time.tv_nsec = libc::UTIME_OMIT,
        Some(n) => {
            time.tv_sec = n.div_euclid(1_000_000_000);
            time.tv_nsec = n.rem_euclid(1_000_000_000) as _;
        }
    }
    time
}

#[cfg(all(unix, not(target_os = "linux")))]
fn metadata_of_stat(s: &libc::stat) -> Metadata {
    let nanos = |seconds: i64, nanos: i64| seconds.checked_mul(1_000_000_000)?.checked_add(nanos);
    Metadata {
        file_type: type_of_mode(s.st_mode),
        len: u64::try_from(s.st_size).unwrap_or(0),
        modified: nanos(s.st_mtime, s.st_mtime_nsec),
        accessed: nanos(s.st_atime, s.st_atime_nsec),
        #[cfg(target_os = "macos")]
        created: nanos(s.st_birthtime, s.st_birthtime_nsec),
        #[cfg(not(target_os = "macos"))]
        created: None,
        readonly: s.st_mode & 0o222 == 0,
        permissions: Some(bits(s.st_mode) & 0o7777),
        status_changed: nanos(s.st_ctime, s.st_ctime_nsec),
        identity: Some(puy_host::FileIdentity {
            device: s.st_dev as u64,
            inode: s.st_ino,
            links: u64::from(s.st_nlink),
        }),
        owner: Some(puy_host::FileOwner {
            user: s.st_uid,
            group: s.st_gid,
        }),
    }
}

/// The attributes that [`super::metadata`] finds on WASI: std gives the time of the last change as
/// the creation time, and there is no permission bit, owner or device.
#[cfg(target_os = "wasi")]
fn metadata_of_stat(s: &libc::stat) -> Metadata {
    let nanos = |t: libc::timespec| {
        let seconds = t.tv_sec.checked_mul(1_000_000_000)?;
        seconds.checked_add(i64::from(t.tv_nsec))
    };
    Metadata {
        file_type: type_of_mode(s.st_mode),
        len: u64::try_from(s.st_size).unwrap_or(0),
        modified: nanos(s.st_mtim),
        accessed: nanos(s.st_atim),
        created: nanos(s.st_ctim),
        // The C library of WASI leaves the permission bits 0, which says nothing
        readonly: false,
        permissions: None,
        status_changed: None,
        identity: None,
        owner: None,
    }
}

/// The device and the number there of the regular file `path`, not in a scope, its links followed.
/// `None` for anything else, and where the host gives no numbers.
#[cfg(target_os = "wasi")]
pub(super) fn regular_file_id(path: &str) -> io::Result<Option<(u64, u64)>> {
    // Opening a FIFO would wait
    if !std::fs::metadata(path)?.is_file() {
        return Ok(None);
    }
    // Through a link, wasmtime gives a path other numbers than the file has: ask the open file
    let file = std::fs::File::open(path)?;
    let mut s = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: `file` is open and `s` has space for the result.
    check(unsafe { libc::fstat(file.as_raw_fd(), s.as_mut_ptr()) })?;
    // SAFETY: `fstat` succeeded, so it filled `s`.
    let s = unsafe { s.assume_init() };
    Ok((s.st_ino != 0).then_some((s.st_dev, s.st_ino)))
}

/// Creates the link `path`, not in a scope, to `target`.
#[cfg(target_os = "wasi")]
pub(super) fn create_symlink(path: &str, target: &str) -> io::Result<()> {
    let (path, target) = (CString::new(path)?, CString::new(target)?);
    // SAFETY: both are C strings.
    check(unsafe { libc::symlink(target.as_ptr(), path.as_ptr()) }).map(drop)
}

/// A directory in a tree being deleted.
struct OpenDir {
    fd: OwnedFd,
    /// As in [`Scope`].
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    walk: bool,
}

impl OpenDir {
    /// Opens the directory `name`, itself, to list it.
    fn open(&self, name: &CStr) -> io::Result<OwnedFd> {
        open_dir_at(self.fd.as_fd(), name, libc::O_RDONLY | libc::O_DIRECTORY)
    }

    /// Opens the directory `name` and tells whether another file system is mounted there; `None`
    /// for one that is, unless it is to be opened (`cross`).
    // A bind mount of the same disk has the same `st_dev`, which tells nothing here
    #[cfg(target_os = "linux")]
    fn open_and_ask(&self, name: &CStr, cross: bool) -> io::Result<Option<(OwnedFd, bool)>> {
        if !self.walk
            && let Some(opened) = beneath::open_on_the_same_mount(self.fd.as_fd(), name)
        {
            return match opened {
                Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
                    cross.then(|| Ok((self.open(name)?, true))).transpose()
                }
                opened => Ok(Some((opened?, false))),
            };
        }
        let dir = self.open(name)?;
        let is_mount = mount_id(self.fd.as_fd()).and_then(|id| Ok(id != mount_id(dir.as_fd())?));
        match is_mount {
            // Its contents are to go in either case
            Err(_) if cross => Ok(Some((dir, false))),
            is_mount => {
                let is_mount = is_mount?;
                Ok((cross || !is_mount).then_some((dir, is_mount)))
            }
        }
    }

    // Not by `st_dev`: Apple does not say which one a directory shown by its bindfs has
    #[cfg(all(unix, not(target_os = "linux")))]
    fn open_and_ask(&self, name: &CStr, cross: bool) -> io::Result<Option<(OwnedFd, bool)>> {
        let dir = self.open(name)?;
        let is_mount = mount_of(&self.fd)? != mount_of(&dir)?;
        Ok((cross || !is_mount).then_some((dir, is_mount)))
    }

    // A WASI host does not tell what is mounted
    #[cfg(target_os = "wasi")]
    fn open_and_ask(&self, name: &CStr, _cross: bool) -> io::Result<Option<(OwnedFd, bool)>> {
        Ok(Some((self.open(name)?, false)))
    }

    fn is_dir(&self, name: &CStr) -> bool {
        stat_at(self.fd.as_fd(), name, libc::AT_SYMLINK_NOFOLLOW)
            .is_ok_and(|stat| type_of_mode(stat.st_mode) == FileType::Dir)
    }
}

impl Place for OpenDir {
    type Name = CString;
    /// The device and the number of the file.
    type Id = (u64, u64);
    type Entries = Entries;

    fn enter(&self, name: &CString, cross: bool) -> io::Result<Entered<OpenDir>> {
        match self.open_and_ask(name, cross) {
            Ok(None) => Ok(Entered::Mount),
            Ok(Some((fd, is_mount))) => Ok(Entered::Dir {
                dir: OpenDir {
                    fd,
                    walk: self.walk,
                },
                is_mount,
            }),
            Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
                Ok(Entered::NotDir)
            }
            Err(e) => Err(e),
        }
    }

    fn remove(&self, name: &CString) -> io::Result<Removed> {
        match unlink(self.fd.as_fd(), name, 0) {
            Ok(()) => Ok(Removed::Done),
            // The systems have different errors for a directory
            Err(e) if e.kind() != io::ErrorKind::NotFound && self.is_dir(name) => {
                Ok(Removed::IsDir)
            }
            #[cfg(target_os = "linux")]
            Err(e)
                if e.raw_os_error() == Some(libc::EBUSY)
                    && is_mounted_file(self.fd.as_fd(), name) =>
            {
                Ok(Removed::IsMount)
            }
            Err(e) => Err(e),
        }
    }

    fn remove_dir(&self, name: &CString) -> io::Result<()> {
        unlink(self.fd.as_fd(), name, libc::AT_REMOVEDIR)
    }

    fn entries(&self) -> io::Result<Entries> {
        // Opened anew: a copy of the descriptor would share how far the listing got
        Entries::new(self.open(c".")?)
    }

    fn next(entries: &mut Entries) -> io::Result<Option<(CString, bool)>> {
        let entry = entries.next()?;
        Ok(entry.map(|(name, file_type)| (name, file_type == FileType::Dir)))
    }

    #[cfg(unix)]
    // The types differ between the systems
    #[allow(clippy::unnecessary_cast)]
    fn id(&self) -> Option<(u64, u64)> {
        let stat = stat_of(&self.fd).ok()?;
        Some((stat.st_dev as u64, stat.st_ino as u64))
    }

    #[cfg(target_os = "wasi")]
    fn id(&self) -> Option<(u64, u64)> {
        None
    }

    fn parent(&self) -> Option<OpenDir> {
        // A WASI host goes back over no descriptor
        if cfg!(target_os = "wasi") {
            return None;
        }
        Some(OpenDir {
            fd: self.open(c"..").ok()?,
            walk: self.walk,
        })
    }

    fn text(name: &CString) -> String {
        name.to_string_lossy().into_owned()
    }

    fn error(e: &io::Error) -> HostError {
        os_error(e)
    }
}

/// The mount that an open file is on (`proc_pid_fdinfo(5)`). `Unsupported` without `/proc`.
#[cfg(target_os = "linux")]
fn mount_id(file: BorrowedFd<'_>) -> io::Result<u64> {
    let unsupported = || io::Error::from(io::ErrorKind::Unsupported);
    let path = format!("/proc/self/fdinfo/{}", file.as_raw_fd());
    let text = std::fs::read_to_string(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => unsupported(),
        _ => e,
    })?;
    text.lines()
        .find_map(|line| line.strip_prefix("mnt_id:")?.trim().parse().ok())
        .ok_or_else(unsupported)
}

/// Whether another file is mounted on the file `name`.
#[cfg(target_os = "linux")]
fn is_mounted_file(dir: BorrowedFd<'_>, name: &CStr) -> bool {
    let id = |file: BorrowedFd<'_>| mount_id(file).ok();
    open_at(dir, name, libc::O_PATH | libc::O_NOFOLLOW, 0)
        .is_ok_and(|file| id(file.as_fd()) != id(dir))
}

/// The directory that the file system of an open file is mounted on.
#[cfg(target_os = "macos")]
fn mount_of(file: &OwnedFd) -> io::Result<CString> {
    // SAFETY: zeros are a valid `statfs`.
    let mut stat = unsafe { std::mem::zeroed::<libc::statfs>() };
    // SAFETY: the descriptor is open and `stat` writable.
    check(unsafe { libc::fstatfs(file.as_raw_fd(), &raw mut stat) })?;
    // SAFETY: the OS ends the name with a NUL within the field.
    Ok(unsafe { CStr::from_ptr(stat.f_mntonname.as_ptr()) }.to_owned())
}

/// The device of the file system of an open file.
#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn mount_of(file: &OwnedFd) -> io::Result<libc::dev_t> {
    Ok(stat_of(file)?.st_dev)
}

/// A [`DirScope`] whose operations run as those of `StdFs`.
pub(super) struct UnixScope {
    scope: Arc<Scope>,
    inline: InlineHint,
}

/// Holds the directory `path` open; `walk` looks names up part by part even where the OS can do it
/// at once.
#[cfg(unix)]
pub(super) fn open_scope(
    inline: &InlineHint,
    path: &str,
    links: ScopeLinks,
    walk: bool,
) -> HostFuture<Box<dyn DirScope>> {
    let path = path.to_string();
    UnixScope::opening(inline, move || {
        Scope::open(&path, links, walk).map_err(|e| os_error(&e))
    })
}

/// Holds the directory `path` open, or `Unsupported` for the standard library to check the names
/// itself: a WASI host follows no link out of the directory of a descriptor.
#[cfg(target_os = "wasi")]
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
    UnixScope::opening(inline, move || {
        Scope::open(&path, links, true).map_err(|e| os_error(&e))
    })
}

impl UnixScope {
    fn opening(
        inline: &InlineHint,
        open: impl FnOnce() -> Result<Scope> + Send + 'static,
    ) -> HostFuture<Box<dyn DirScope>> {
        let kept = inline.clone();
        run_map(inline, open, move |scope| {
            Box::new(UnixScope {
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

impl DirScope for UnixScope {
    fn is_race_free(&self) -> bool {
        self.scope.links != ScopeLinks::FollowOutside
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
        UnixScope::opening(&self.inline, move || {
            Ok(Scope {
                dir: scope.open_dir(&name, PASS)?,
                links: scope.links,
                walk: scope.walk,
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
            move || {
                let dir = scope.open_dir(&name, libc::O_RDONLY | libc::O_DIRECTORY)?;
                Entries::new(dir).map_err(|e| os_error(&e))
            },
            move |entries| {
                Box::new(ScopeReader {
                    entries: Arc::new(Mutex::new(entries)),
                    inline,
                }) as Box<dyn DirReader>
            },
        )
    }

    fn create_dir(&mut self, name: &str, recursive: bool) -> HostFuture<()> {
        self.run(name, move |scope, name| scope.create_dir(name, recursive))
    }

    #[cfg(unix)]
    fn create_dir_with_permissions(&mut self, name: &str, permissions: u32) -> HostFuture<()> {
        self.run(name, move |scope, name| {
            scope.create_dir_with_permissions(name, permissions & 0o7777)
        })
    }

    fn remove_dir(&mut self, name: &str) -> HostFuture<()> {
        self.run(name, |scope, name| scope.remove(name, libc::AT_REMOVEDIR))
    }

    fn remove_file(&mut self, name: &str) -> HostFuture<()> {
        self.run(name, |scope, name| scope.remove(name, 0))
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

    #[cfg(unix)]
    fn set_permissions(&mut self, name: &str, permissions: u32) -> HostFuture<()> {
        self.run(name, move |scope, name| {
            scope.set_permissions(name, permissions)
        })
    }

    #[cfg(unix)]
    fn set_owner(
        &mut self,
        name: &str,
        user: Option<u32>,
        group: Option<u32>,
        follow_links: bool,
    ) -> HostFuture<()> {
        self.run(name, move |scope, name| {
            scope.set_owner(name, user, group, follow_links)
        })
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

    #[cfg(unix)]
    fn os_target(&mut self, name: &str) -> HostFuture<OwnedOsHandle> {
        // Only a descriptor that opens nothing: a FIFO would wait, a device might act
        #[cfg(target_os = "linux")]
        const FLAGS: libc::c_int = libc::O_PATH;
        #[cfg(not(target_os = "linux"))]
        const FLAGS: libc::c_int = PASS;
        self.run(name, |scope, name| {
            let target = scope.open_dir(name, FLAGS)?;
            // A link put there since it was found: O_PATH holds it like anything else
            let there = stat_of(&target).map_err(|e| os_error(&e))?;
            if type_of_mode(there.st_mode) == FileType::Symlink {
                return Err(code(libc::ELOOP));
            }
            Ok(OwnedOsHandle::Fd(target))
        })
    }

    #[cfg(unix)]
    fn os_parent(&mut self, name: &str) -> HostFuture<(OwnedOsHandle, String)> {
        self.run(name, |scope, name| {
            check_entry(name)?;
            let found = scope.find(name, Last::Keep)?;
            // Under `FollowOutside`, the name still has more than one part
            let last = std::path::Path::new(std::ffi::OsStr::from_bytes(found.last.as_bytes()));
            let parent = match last.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => {
                    let parent = c_name(parent.as_os_str().as_bytes())?;
                    open_at(found.fd(), &parent, PASS, 0)
                }
                _ => found.fd().try_clone_to_owned(),
            };
            let parent = parent.map_err(|e| os_error(&e))?;
            let last = last.file_name().expect("checked above");
            Ok((
                OwnedOsHandle::Fd(parent),
                last.to_string_lossy().into_owned(),
            ))
        })
    }
}

/// The entries of an open directory: std lists only by path.
struct Entries(std::ptr::NonNull<libc::DIR>);

// SAFETY: the stream is used by one thread at a time (behind a `Mutex`) and bound to none.
unsafe impl Send for Entries {}

impl Entries {
    fn new(dir: OwnedFd) -> io::Result<Entries> {
        // SAFETY: the descriptor is open.
        let stream = unsafe { libc::fdopendir(dir.as_raw_fd()) };
        let stream = std::ptr::NonNull::new(stream).ok_or_else(io::Error::last_os_error)?;
        // It is the stream's now, which closes it
        std::mem::forget(dir);
        Ok(Entries(stream))
    }

    /// The next entry with its name as the OS has it.
    fn next(&mut self) -> io::Result<Option<(CString, FileType)>> {
        loop {
            // SAFETY: errno is the thread's own.
            unsafe { *errno() = 0 };
            // SAFETY: the stream is open; the entry is used before the next call.
            let entry = unsafe { libc::readdir(self.0.as_ptr()) };
            if entry.is_null() {
                let error = io::Error::last_os_error();
                return match error.raw_os_error() {
                    Some(0) => Ok(None),
                    _ => Err(error),
                };
            }
            // SAFETY: the name is a C string in the entry, read through a pointer to it as the
            // entry may be shorter than its type.
            let name = unsafe { CStr::from_ptr((&raw const (*entry).d_name).cast()) };
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            // SAFETY: the entry is valid (above).
            let file_type = match unsafe { (*entry).d_type } {
                libc::DT_REG => FileType::File,
                libc::DT_DIR => FileType::Dir,
                libc::DT_LNK => FileType::Symlink,
                // Some file systems do not say
                libc::DT_UNKNOWN => {
                    // SAFETY: the descriptor is the stream's, open as long as it is.
                    let dir = unsafe { BorrowedFd::borrow_raw(libc::dirfd(self.0.as_ptr())) };
                    match stat_at(dir, name, libc::AT_SYMLINK_NOFOLLOW) {
                        Ok(stat) => type_of_mode(stat.st_mode),
                        // Removed since
                        Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                        Err(e) => return Err(e),
                    }
                }
                _ => FileType::Other,
            };
            return Ok(Some((name.to_owned(), file_type)));
        }
    }
}

impl Drop for Entries {
    fn drop(&mut self) {
        // SAFETY: the stream is open, and nothing uses it any more.
        unsafe { libc::closedir(self.0.as_ptr()) };
    }
}

fn errno() -> *mut libc::c_int {
    // SAFETY: always callable; the pointer is to the thread's own.
    #[cfg(any(target_os = "linux", target_os = "wasi"))]
    unsafe {
        libc::__errno_location()
    }
    // SAFETY: as above.
    #[cfg(not(any(target_os = "linux", target_os = "wasi")))]
    unsafe {
        libc::__error()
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
                        name: name.to_string_lossy().into_owned(),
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    // The way without `fchmodat2` sets the mode of the entry, and not of what a link points to.
    #[test]
    fn a_mode_is_changed_through_the_descriptor() {
        let dir = std::env::temp_dir().join(format!("puy-scope-mode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the directory");
        std::fs::write(dir.join("f"), "").expect("write the file");
        let _ = std::os::unix::fs::symlink("f", dir.join("link"));
        let path = dir.to_str().expect("a UTF-8 path");
        let scope = Scope::open(path, ScopeLinks::InsideOnly, false).expect("open the scope");
        let mode = || {
            let file = scope.find("f", Last::Keep).expect("the file");
            let stat = stat_at(file.fd(), &file.last, libc::AT_SYMLINK_NOFOLLOW);
            stat.expect("the attributes").st_mode & 0o7777
        };
        let file = scope.find("f", Last::Keep).expect("the file");
        change_mode_by_handle(&file, 0o604).expect("set the mode");
        assert_eq!(mode(), 0o604);
        let link = scope.find("link", Last::Keep).expect("the link");
        let refused = change_mode_by_handle(&link, 0o600).expect_err("a link");
        assert_eq!(refused.raw_os_error(), Some(libc::ELOOP));
        assert_eq!(mode(), 0o604);
        std::fs::remove_dir_all(&dir).expect("remove the directory");
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    // Another file system is told apart from a directory. Only looked at: `/dev` is mounted on
    // every machine.
    #[test]
    fn a_mount_is_not_entered() {
        let open = |path: &str| OpenDir {
            fd: std::fs::File::open(path).expect("open it").into(),
            walk: true,
        };
        let entered = |path: &str, name: &CStr, cross: bool| {
            let entered = open(path).enter(&name.to_owned(), cross);
            match entered.expect("enter it") {
                Entered::Dir { is_mount, .. } => Some(is_mount),
                Entered::Mount => None,
                Entered::NotDir => panic!("{name:?} is a directory"),
            }
        };
        assert_eq!(entered("/", c"dev", false), None);
        assert_eq!(entered("/", c"dev", true), Some(true));
        assert_eq!(entered("/usr", c"bin", false), Some(false));
    }
}
